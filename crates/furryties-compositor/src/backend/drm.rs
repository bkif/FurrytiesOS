//! DRM/KMS + VT `KD_GRAPHICS` hardware & VM legacy scanout backend.
//!
//! Supports:
//! - Hardware DRM/KMS atomic GPUs (`i915`, `xe`, `amdgpu`, `virtio_gpu`, `nouveau`, `nvidia`)
//! - Legacy DRM / VM software-GL GPUs (`vmwgfx`, `vboxvideo`, `bochs-drm`, `qxl`, `cirrus`,
//!   `simpledrm`, `vesadrm`)
//! - Automatic VT `KD_GRAPHICS` takeover via [`VtGuard`] (restoring `KD_TEXT` on drop/panic)
//! - Double-buffered DRM dumb-buffer scanout (`DRM_IOCTL_MODE_CREATE_DUMB`, `ADDFB2`/`ADDFB`,
//!   `MAP_DUMB`, `SETCRTC`, `PAGE_FLIP`) with mandatory `DRM_IOCTL_MODE_DIRTYFB` damage flushing
//!   for VirtualBox `vmwgfx`, QEMU `qxl`/`bochs`, and DisplayLink drivers.

use crate::backend::vt::VtGuard;
use crate::backend::OutputInfo;
use crate::drm_blitter::{
    composite_desktop_overlay, DamageClipRect, DesktopOverlaySnapshot, DirtyRectCoalescer,
    Xrgb8888Canvas,
};
use crate::render::wallpaper_pass::WallpaperRenderPass;
use furryties_ipc::types::ThemeTokens;
use furryties_ui::math::Rect;
use furryties_ui::renderer::batch::GpuDrawBatch;
use std::path::{Path, PathBuf};
use tracing::{debug, info, warn};

/// Active DRM modesetting / rendering strategy chosen during hardware probe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrmModesetMode {
    /// Full DRM atomic KMS + hardware GBM/EGL acceleration.
    Atomic,
    /// Legacy DRM KMS modesetting (used when atomic is unavailable in VMs).
    Legacy,
    /// Software framebuffer / `llvmpipe` fallback when no hardware render node or KMS is available.
    SoftwareFallback,
}

/// Frame presentation strategy selected for the active DRM scanout session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrmPresentStrategy {
    /// Swap active scanout FB via `drmModeSetCrtc` and explicitly flush `drmModeDirtyFB`
    /// on every frame (required by `vmwgfx`, `vboxvideo`, `qxl`, `bochs-drm`, `simpledrm`).
    LegacySetCrtcAndDirtyFb,
    /// Prefer `drmModePageFlip` with automatic fallback to `drmModeSetCrtc` + `drmModeDirtyFB`.
    PageFlipWithFallback,
}

/// Hardware DRM/KMS session configuration discovered during probe.
#[derive(Debug, Clone)]
pub struct DrmBackend {
    pub primary_node: PathBuf,
    pub outputs: Vec<OutputInfo>,
    pub atomic_modesetting: bool,
    pub vrr_enabled: bool,
    pub software_renderer: bool,
    pub modeset_mode: DrmModesetMode,
    pub driver_name: String,
}

impl DrmBackend {
    /// Probes `/dev/dri/card*` for an available DRM KMS device and gracefully falls
    /// back to legacy modesetting or software GL (`llvmpipe`) inside VirtualBox/QEMU VMs.
    pub fn probe() -> Self {
        let sw_env = env_truthy("LIBGL_ALWAYS_SOFTWARE")
            || env_truthy("WLR_RENDERER_ALLOW_SOFTWARE")
            || std::env::var("GALLIUM_DRIVER")
                .map(|v| v.eq_ignore_ascii_case("llvmpipe"))
                .unwrap_or(false);
        let nomodeset = std::fs::read_to_string("/proc/cmdline")
            .map(|c| c.split_whitespace().any(|tok| tok == "nomodeset"))
            .unwrap_or(false);

        let mut discovered_node: Option<PathBuf> = None;
        if let Ok(entries) = std::fs::read_dir("/dev/dri") {
            let mut cards: Vec<PathBuf> = entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .map(|n| n.starts_with("card"))
                        .unwrap_or(false)
                })
                .collect();
            cards.sort();
            discovered_node = cards.into_iter().next();
        }

        let has_render_node = Path::new("/dev/dri/renderD128").exists();

        let (primary_node, driver_name) = match discovered_node {
            Some(ref card) => {
                let card_name = card
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("card0");
                let driver = detect_drm_driver(card_name);
                (card.clone(), driver)
            }
            None => (PathBuf::from("/dev/dri/card0"), "none".to_string()),
        };

        let is_vm_legacy_driver = is_legacy_dirtyfb_driver(&driver_name);

        let (modeset_mode, atomic_modesetting, vrr_enabled, software_renderer) =
            if nomodeset || discovered_node.is_none() {
                warn!(
                    device = %primary_node.display(),
                    driver = %driver_name,
                    nomodeset,
                    "DRM/KMS unavailable or nomodeset active; falling back to software framebuffer renderer (llvmpipe)"
                );
                (DrmModesetMode::SoftwareFallback, false, false, true)
            } else if sw_env || !has_render_node || is_vm_legacy_driver {
                warn!(
                    device = %primary_node.display(),
                    driver = %driver_name,
                    has_render_node,
                    sw_env,
                    "DRM atomic modesetting unsupported or VM GPU detected; falling back to legacy DRM modeset + software GL"
                );
                (
                    DrmModesetMode::Legacy,
                    false,
                    false,
                    sw_env || !has_render_node || is_vm_legacy_driver,
                )
            } else {
                info!(
                    device = %primary_node.display(),
                    driver = %driver_name,
                    "initialized hardware DRM/KMS atomic backend"
                );
                (DrmModesetMode::Atomic, true, true, false)
            };

        Self {
            primary_node,
            outputs: vec![OutputInfo::default()],
            atomic_modesetting,
            vrr_enabled,
            software_renderer,
            modeset_mode,
            driver_name,
        }
    }

    /// Selects the frame presentation strategy matching the probed driver and modeset mode.
    pub fn present_strategy(&self) -> DrmPresentStrategy {
        select_present_strategy(self.modeset_mode, self.software_renderer, &self.driver_name)
    }
}

/// Returns true for virtual / USB / simple DRM drivers that require Legacy modesetting
/// and explicit `drmModeDirtyFB` damage flushes to update the host display.
pub fn is_legacy_dirtyfb_driver(driver_name: &str) -> bool {
    matches!(
        driver_name,
        "vboxvideo"
            | "vmwgfx"
            | "bochs-drm"
            | "bochs"
            | "qxl"
            | "cirrus"
            | "simpledrm"
            | "vesadrm"
            | "udl"
            | "none"
    )
}

/// Determines whether each frame should flush via `drmModeSetCrtc` + `drmModeDirtyFB` or
/// attempt `drmModePageFlip` with fallback.
pub fn select_present_strategy(
    modeset_mode: DrmModesetMode,
    software_renderer: bool,
    driver_name: &str,
) -> DrmPresentStrategy {
    if modeset_mode == DrmModesetMode::Legacy
        || software_renderer
        || is_legacy_dirtyfb_driver(driver_name)
    {
        DrmPresentStrategy::LegacySetCrtcAndDirtyFb
    } else {
        DrmPresentStrategy::PageFlipWithFallback
    }
}

/// Returns true when an errno returned by `DRM_IOCTL_MODE_DIRTYFB` indicates the driver
/// does not require or implement manual dirty-rect flushing and may be safely ignored.
pub fn should_ignore_dirtyfb_errno(errno: i32) -> bool {
    errno == libc::ENOSYS || errno == libc::EOPNOTSUPP || errno == libc::ENOTSUP
}

/// Returns true when an errno returned by `DRM_IOCTL_MODE_PAGE_FLIP` should cleanly
/// fall back to `drmModeSetCrtc`.
pub fn should_fallback_page_flip_errno(errno: i32) -> bool {
    errno == libc::ENOSYS
        || errno == libc::EOPNOTSUPP
        || errno == libc::ENOTSUP
        || errno == libc::EINVAL
        || errno == libc::EBUSY
}

/// Maps a Linux DRM connector type + type ID to a human-readable Wayland output name.
pub fn connector_type_name(connector_type: u32, type_id: u32) -> String {
    let prefix = match connector_type {
        1 => "VGA",
        2 => "DVI-I",
        3 => "DVI-D",
        4 => "DVI-A",
        5 => "Composite",
        6 => "SVIDEO",
        7 => "LVDS",
        8 => "Component",
        9 => "DIN",
        10 => "DP",
        11 => "HDMI-A",
        12 => "HDMI-B",
        13 => "TV",
        14 => "eDP",
        15 => "Virtual",
        16 => "DSI",
        17 => "DPI",
        18 => "Writeback",
        19 => "SPI",
        20 => "USB",
        _ => "Unknown",
    };
    format!("{prefix}-{type_id}")
}

// ---------------------------------------------------------------------------
// Linux DRM/KMS UAPI structs (`include/uapi/drm/drm.h` & `drm_mode.h`)
// ---------------------------------------------------------------------------

const DRM_MODE_CONNECTED: u32 = 1;
const DRM_MODE_TYPE_PREFERRED: u32 = 1 << 3;
/// FourCC `XR24` (`DRM_FORMAT_XRGB8888`), little-endian `[B, G, R, X]`.
pub const DRM_FORMAT_XRGB8888: u32 =
    (b'X' as u32) | ((b'R' as u32) << 8) | ((b'2' as u32) << 16) | ((b'4' as u32) << 24);

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct DrmModeModeInfo {
    pub clock: u32,
    pub hdisplay: u16,
    pub hsync_start: u16,
    pub hsync_end: u16,
    pub htotal: u16,
    pub hskew: u16,
    pub vdisplay: u16,
    pub vsync_start: u16,
    pub vsync_end: u16,
    pub vtotal: u16,
    pub vscan: u16,
    pub vrefresh: u32,
    pub flags: u32,
    pub r#type: u32,
    pub name: [u8; 32],
}

impl Default for DrmModeModeInfo {
    fn default() -> Self {
        Self {
            clock: 0,
            hdisplay: 0,
            hsync_start: 0,
            hsync_end: 0,
            htotal: 0,
            hskew: 0,
            vdisplay: 0,
            vsync_start: 0,
            vsync_end: 0,
            vtotal: 0,
            vscan: 0,
            vrefresh: 0,
            flags: 0,
            r#type: 0,
            name: [0u8; 32],
        }
    }
}

impl DrmModeModeInfo {
    /// Computes refresh rate in millihertz (falling back to 60,000 mHz when unspecified).
    pub fn refresh_mhz(&self) -> u32 {
        if self.vrefresh > 0 {
            return self.vrefresh.saturating_mul(1000);
        }
        let denom = (self.htotal as u64).saturating_mul(self.vtotal as u64);
        if denom > 0 && self.clock > 0 {
            let mhz = (self.clock as u64).saturating_mul(1_000_000) / denom;
            return (mhz as u32).clamp(24_000, 360_000);
        }
        60_000
    }
}

/// Chooses the preferred display mode from a connector's mode list (preferring
/// `DRM_MODE_TYPE_PREFERRED`, else the largest valid resolution, else the first entry).
pub fn choose_connector_mode(modes: &[DrmModeModeInfo]) -> Option<DrmModeModeInfo> {
    if let Some(pref) = modes
        .iter()
        .find(|m| (m.r#type & DRM_MODE_TYPE_PREFERRED) != 0 && m.hdisplay > 0 && m.vdisplay > 0)
    {
        return Some(*pref);
    }
    modes
        .iter()
        .filter(|m| m.hdisplay > 0 && m.vdisplay > 0)
        .max_by_key(|m| (m.hdisplay as u64) * (m.vdisplay as u64))
        .copied()
        .or_else(|| modes.first().copied())
}

#[repr(C)]
#[allow(dead_code)]
#[derive(Debug, Default, Clone, Copy)]
struct DrmModeCardRes {
    fb_id_ptr: u64,
    crtc_id_ptr: u64,
    connector_id_ptr: u64,
    encoder_id_ptr: u64,
    count_fbs: u32,
    count_crtcs: u32,
    count_connectors: u32,
    count_encoders: u32,
    min_width: u32,
    max_width: u32,
    min_height: u32,
    max_height: u32,
}

#[repr(C)]
#[allow(dead_code)]
#[derive(Debug, Default, Clone, Copy)]
struct DrmModeCrtc {
    set_connectors_ptr: u64,
    count_connectors: u32,
    crtc_id: u32,
    fb_id: u32,
    x: u32,
    y: u32,
    gamma_size: u32,
    mode_valid: u32,
    mode: DrmModeModeInfo,
}

#[repr(C)]
#[allow(dead_code)]
#[derive(Debug, Default, Clone, Copy)]
struct DrmModeGetEncoder {
    encoder_id: u32,
    encoder_type: u32,
    crtc_id: u32,
    possible_crtcs: u32,
    possible_clones: u32,
}

#[repr(C)]
#[allow(dead_code)]
#[derive(Debug, Default, Clone, Copy)]
struct DrmModeGetConnector {
    encoders_ptr: u64,
    modes_ptr: u64,
    props_ptr: u64,
    prop_values_ptr: u64,
    count_modes: u32,
    count_props: u32,
    count_encoders: u32,
    encoder_id: u32,
    connector_id: u32,
    connector_type: u32,
    connector_type_id: u32,
    connection: u32,
    mm_width: u32,
    mm_height: u32,
    subpixel: u32,
    pad: u32,
}

#[repr(C)]
#[allow(dead_code)]
#[derive(Debug, Default, Clone, Copy)]
struct DrmModeFbCmd {
    fb_id: u32,
    width: u32,
    height: u32,
    pitch: u32,
    bpp: u32,
    depth: u32,
    handle: u32,
}

#[repr(C)]
#[allow(dead_code)]
#[derive(Debug, Default, Clone, Copy)]
struct DrmModeFbCmd2 {
    fb_id: u32,
    width: u32,
    height: u32,
    pixel_format: u32,
    flags: u32,
    handles: [u32; 4],
    pitches: [u32; 4],
    offsets: [u32; 4],
    modifier: [u64; 4],
}

#[repr(C)]
#[allow(dead_code)]
#[derive(Debug, Default, Clone, Copy)]
struct DrmClipRect {
    x1: u16,
    y1: u16,
    x2: u16,
    y2: u16,
}

#[repr(C)]
#[allow(dead_code)]
#[derive(Debug, Default, Clone, Copy)]
struct DrmModeFbDirtyCmd {
    fb_id: u32,
    flags: u32,
    color: u32,
    num_clips: u32,
    clips_ptr: u64,
}

#[repr(C)]
#[allow(dead_code)]
#[derive(Debug, Default, Clone, Copy)]
struct DrmModeCrtcPageFlip {
    crtc_id: u32,
    fb_id: u32,
    flags: u32,
    reserved: u32,
    user_data: u64,
}

#[repr(C)]
#[allow(dead_code)]
#[derive(Debug, Default, Clone, Copy)]
struct DrmModeCreateDumb {
    height: u32,
    width: u32,
    bpp: u32,
    flags: u32,
    handle: u32,
    pitch: u32,
    size: u64,
}

#[repr(C)]
#[allow(dead_code)]
#[derive(Debug, Default, Clone, Copy)]
struct DrmModeMapDumb {
    handle: u32,
    pad: u32,
    offset: u64,
}

#[repr(C)]
#[allow(dead_code)]
#[derive(Debug, Default, Clone, Copy)]
struct DrmModeDestroyDumb {
    handle: u32,
}

// Compile-time Linux 64-bit UAPI struct layout assertions.
#[cfg(target_pointer_width = "64")]
const _: () = {
    assert!(std::mem::size_of::<DrmModeModeInfo>() == 68);
    assert!(std::mem::size_of::<DrmModeCardRes>() == 64);
    assert!(std::mem::size_of::<DrmModeCrtc>() == 104);
    assert!(std::mem::size_of::<DrmModeGetEncoder>() == 20);
    assert!(std::mem::size_of::<DrmModeGetConnector>() == 80);
    assert!(std::mem::size_of::<DrmModeFbCmd>() == 28);
    assert!(std::mem::size_of::<DrmModeFbCmd2>() == 104);
    assert!(std::mem::size_of::<DrmClipRect>() == 8);
    assert!(std::mem::size_of::<DrmModeFbDirtyCmd>() == 24);
    assert!(std::mem::size_of::<DrmModeCrtcPageFlip>() == 24);
    assert!(std::mem::size_of::<DrmModeCreateDumb>() == 32);
    assert!(std::mem::size_of::<DrmModeMapDumb>() == 16);
    assert!(std::mem::size_of::<DrmModeDestroyDumb>() == 4);
};

#[cfg(target_os = "linux")]
mod ioctl_abi {
    use super::*;

    #[cfg(target_env = "musl")]
    pub type IoctlRequest = libc::c_int;
    #[cfg(not(target_env = "musl"))]
    pub type IoctlRequest = libc::c_ulong;

    const IOC_NONE: u32 = 0;
    const IOC_WRITE: u32 = 1;
    const IOC_READ: u32 = 2;
    const DRM_BASE: u32 = b'd' as u32;

    const fn drm_io(nr: u32) -> u32 {
        (IOC_NONE << 30) | (DRM_BASE << 8) | nr
    }

    const fn drm_iowr<T>(nr: u32) -> u32 {
        ((IOC_READ | IOC_WRITE) << 30)
            | ((std::mem::size_of::<T>() as u32) << 16)
            | (DRM_BASE << 8)
            | nr
    }

    pub const DRM_IOCTL_SET_MASTER: u32 = drm_io(0x1E);
    pub const DRM_IOCTL_DROP_MASTER: u32 = drm_io(0x1F);
    pub const DRM_IOCTL_MODE_GETRESOURCES: u32 = drm_iowr::<DrmModeCardRes>(0xA0);
    pub const DRM_IOCTL_MODE_GETCRTC: u32 = drm_iowr::<DrmModeCrtc>(0xA1);
    pub const DRM_IOCTL_MODE_SETCRTC: u32 = drm_iowr::<DrmModeCrtc>(0xA2);
    pub const DRM_IOCTL_MODE_GETENCODER: u32 = drm_iowr::<DrmModeGetEncoder>(0xA6);
    pub const DRM_IOCTL_MODE_GETCONNECTOR: u32 = drm_iowr::<DrmModeGetConnector>(0xA7);
    pub const DRM_IOCTL_MODE_ADDFB: u32 = drm_iowr::<DrmModeFbCmd>(0xAE);
    pub const DRM_IOCTL_MODE_RMFB: u32 = drm_iowr::<u32>(0xAF);
    pub const DRM_IOCTL_MODE_PAGE_FLIP: u32 = drm_iowr::<DrmModeCrtcPageFlip>(0xB0);
    pub const DRM_IOCTL_MODE_DIRTYFB: u32 = drm_iowr::<DrmModeFbDirtyCmd>(0xB1);
    pub const DRM_IOCTL_MODE_CREATE_DUMB: u32 = drm_iowr::<DrmModeCreateDumb>(0xB2);
    pub const DRM_IOCTL_MODE_MAP_DUMB: u32 = drm_iowr::<DrmModeMapDumb>(0xB3);
    pub const DRM_IOCTL_MODE_DESTROY_DUMB: u32 = drm_iowr::<DrmModeDestroyDumb>(0xB4);
    pub const DRM_IOCTL_MODE_ADDFB2: u32 = drm_iowr::<DrmModeFbCmd2>(0xB8);

    pub fn drm_ioctl_noarg(fd: i32, req: u32) -> Result<(), i32> {
        for _ in 0..8 {
            // SAFETY: Valid DRM fd and `_IO` request with no pointer payload.
            let rc = unsafe { libc::ioctl(fd, req as IoctlRequest, 0 as libc::c_ulong) };
            if rc == 0 {
                return Ok(());
            }
            let err = last_errno();
            if err != libc::EINTR && err != libc::EAGAIN {
                return Err(err);
            }
        }
        Err(libc::EAGAIN)
    }

    pub fn drm_ioctl<T>(fd: i32, req: u32, arg: &mut T) -> Result<(), i32> {
        let mut eagain_retries = 0u8;
        loop {
            // SAFETY: `arg` matches the exact UAPI struct encoded in `req`.
            let rc = unsafe { libc::ioctl(fd, req as IoctlRequest, arg as *mut T) };
            if rc == 0 {
                return Ok(());
            }
            let err = last_errno();
            if err == libc::EINTR {
                continue;
            }
            if err == libc::EAGAIN && eagain_retries < 4 {
                eagain_retries += 1;
                continue;
            }
            return Err(err);
        }
    }

    pub fn last_errno() -> i32 {
        std::io::Error::last_os_error()
            .raw_os_error()
            .unwrap_or(libc::EIO)
    }
}

// ---------------------------------------------------------------------------
// Pixel Conversion & Software Framebuffer Compositing (Pure Rust, Unit-Tested)
// ---------------------------------------------------------------------------

/// Blits an RGBA8 wallpaper buffer into an `XRGB8888` (`[B, G, R, 0xFF]`) DRM dumb
/// framebuffer using centered aspect-fill (`cover`) UV coordinates while honoring
/// arbitrary row `dst_pitch` alignment.
#[allow(clippy::too_many_arguments)]
pub fn blit_rgba_cover_to_xrgb8888(
    src_rgba: &[u8],
    src_w: u32,
    src_h: u32,
    uv_rect: [f32; 4],
    dim_factor: f32,
    dst: &mut [u8],
    dst_w: u32,
    dst_h: u32,
    dst_pitch: usize,
) {
    let dw = dst_w as usize;
    let dh = dst_h as usize;
    if dw == 0 || dh == 0 || dst_pitch < dw.saturating_mul(4) {
        return;
    }
    let required_dst = (dh.saturating_sub(1))
        .saturating_mul(dst_pitch)
        .saturating_add(dw.saturating_mul(4));
    if dst.len() < required_dst {
        return;
    }

    let dim = if dim_factor > 0.001 {
        dim_factor.clamp(0.05, 1.0)
    } else {
        1.0
    };
    let dim_u16 = (dim * 256.0).round() as u32;

    let sw = src_w as usize;
    let sh = src_h as usize;
    let expected_src = sw.saturating_mul(sh).saturating_mul(4);
    if sw == 0 || sh == 0 || src_rgba.len() < expected_src {
        // Safe twilight-obsidian procedural gradient fallback if source is empty/malformed.
        for y in 0..dh {
            let ty = y as f32 / dh.saturating_sub(1).max(1) as f32;
            let row = &mut dst[y * dst_pitch..y * dst_pitch + dw * 4];
            for x in 0..dw {
                let tx = x as f32 / dw.saturating_sub(1).max(1) as f32;
                let t = (ty * 0.8 + tx * 0.2).clamp(0.0, 1.0);
                let r = (((18.0 + t * 24.0) as u32 * dim_u16) >> 8).min(255) as u8;
                let g = (((24.0 + t * 34.0) as u32 * dim_u16) >> 8).min(255) as u8;
                let b = (((42.0 + t * 48.0) as u32 * dim_u16) >> 8).min(255) as u8;
                let off = x * 4;
                row[off] = b;
                row[off + 1] = g;
                row[off + 2] = r;
                row[off + 3] = 0xFF;
            }
        }
        return;
    }

    let u0 = uv_rect[0].clamp(0.0, 1.0);
    let v0 = uv_rect[1].clamp(0.0, 1.0);
    let u1 = uv_rect[2].clamp(u0, 1.0);
    let v1 = uv_rect[3].clamp(v0, 1.0);
    let du = u1 - u0;
    let dv = v1 - v0;

    // Precompute source X byte offsets once per frame for fast cache-friendly scanlines.
    let mut src_x_offsets = Vec::with_capacity(dw);
    let dw_f = dw as f32;
    let sw_f = sw as f32;
    let max_sx = sw - 1;
    for x in 0..dw {
        let u = u0 + ((x as f32 + 0.5) / dw_f) * du;
        let sx = ((u * sw_f) as usize).min(max_sx);
        src_x_offsets.push(sx * 4);
    }

    let dh_f = dh as f32;
    let sh_f = sh as f32;
    let max_sy = sh - 1;
    let src_stride = sw * 4;

    if dim_u16 >= 256 {
        for y in 0..dh {
            let v = v0 + ((y as f32 + 0.5) / dh_f) * dv;
            let sy = ((v * sh_f) as usize).min(max_sy);
            let src_row = &src_rgba[sy * src_stride..(sy + 1) * src_stride];
            let dst_row = &mut dst[y * dst_pitch..y * dst_pitch + dw * 4];
            for (x, &sx_off) in src_x_offsets.iter().enumerate() {
                let d_off = x * 4;
                dst_row[d_off] = src_row[sx_off + 2]; // B
                dst_row[d_off + 1] = src_row[sx_off + 1]; // G
                dst_row[d_off + 2] = src_row[sx_off]; // R
                dst_row[d_off + 3] = 0xFF; // X
            }
        }
    } else {
        for y in 0..dh {
            let v = v0 + ((y as f32 + 0.5) / dh_f) * dv;
            let sy = ((v * sh_f) as usize).min(max_sy);
            let src_row = &src_rgba[sy * src_stride..(sy + 1) * src_stride];
            let dst_row = &mut dst[y * dst_pitch..y * dst_pitch + dw * 4];
            for (x, &sx_off) in src_x_offsets.iter().enumerate() {
                let d_off = x * 4;
                dst_row[d_off] = ((src_row[sx_off + 2] as u32 * dim_u16) >> 8) as u8;
                dst_row[d_off + 1] = ((src_row[sx_off + 1] as u32 * dim_u16) >> 8) as u8;
                dst_row[d_off + 2] = ((src_row[sx_off] as u32 * dim_u16) >> 8) as u8;
                dst_row[d_off + 3] = 0xFF;
            }
        }
    }
}

/// Alpha-blends Liquid Glass panels and window/border quads from [`GpuDrawBatch`]
/// onto an `XRGB8888` scanout framebuffer while honoring `dst_pitch`.
pub fn composite_batch_onto_xrgb8888(
    batch: &GpuDrawBatch,
    dst: &mut [u8],
    dst_w: u32,
    dst_h: u32,
    dst_pitch: usize,
) {
    if dst_w == 0 || dst_h == 0 || dst_pitch < (dst_w as usize).saturating_mul(4) {
        return;
    }

    for quad in &batch.quad_instances {
        blend_rect_xrgb8888(
            dst,
            dst_w,
            dst_h,
            dst_pitch,
            quad.rect,
            quad.color,
            quad.border_width,
        );
    }

    if !batch.glass_instances.is_empty() {
        let mut composited_with_canvas = false;
        if let Ok(mut canvas) = Xrgb8888Canvas::new(dst_w, dst_h, dst_pitch, dst) {
            for glass in &batch.glass_instances {
                let corner_radius =
                    (glass.radii[0] + glass.radii[1] + glass.radii[2] + glass.radii[3]) * 0.25;
                canvas.blend_rounded_glass_rect(
                    Rect::new(glass.rect[0], glass.rect[1], glass.rect[2], glass.rect[3]),
                    corner_radius,
                    glass.tint_rgba,
                    glass.rim_rgba,
                );
            }
            composited_with_canvas = true;
        }
        if !composited_with_canvas {
            for glass in &batch.glass_instances {
                blend_rect_xrgb8888(dst, dst_w, dst_h, dst_pitch, glass.rect, glass.tint_rgba, 0.0);
                blend_rect_xrgb8888(
                    dst,
                    dst_w,
                    dst_h,
                    dst_pitch,
                    glass.rect,
                    glass.rim_rgba,
                    1.5,
                );
            }
        }
    }
}

fn blend_rect_xrgb8888(
    dst: &mut [u8],
    dst_w: u32,
    dst_h: u32,
    dst_pitch: usize,
    rect: [f32; 4],
    rgba: [f32; 4],
    border_width: f32,
) {
    let alpha = rgba[3].clamp(0.0, 1.0);
    if alpha <= 0.004 || rect[2] <= 0.0 || rect[3] <= 0.0 {
        return;
    }

    let x0 = (rect[0].floor().max(0.0) as u32).min(dst_w) as usize;
    let y0 = (rect[1].floor().max(0.0) as u32).min(dst_h) as usize;
    let x1 = ((rect[0] + rect[2]).ceil().max(0.0) as u32).min(dst_w) as usize;
    let y1 = ((rect[1] + rect[3]).ceil().max(0.0) as u32).min(dst_h) as usize;
    if x0 >= x1 || y0 >= y1 {
        return;
    }

    let sr = (rgba[0].clamp(0.0, 1.0) * 255.0).round() as u32;
    let sg = (rgba[1].clamp(0.0, 1.0) * 255.0).round() as u32;
    let sb = (rgba[2].clamp(0.0, 1.0) * 255.0).round() as u32;
    let sa = (alpha * 256.0).round().min(256.0) as u32;
    let inv_a = 256 - sa;
    let bw = border_width.ceil().max(0.0) as usize;

    for y in y0..y1 {
        let row_base = y * dst_pitch;
        if row_base + x1 * 4 > dst.len() {
            break;
        }
        let is_y_border = bw > 0 && (y < y0 + bw || y + bw >= y1);
        for x in x0..x1 {
            if bw > 0 && !is_y_border && x >= x0 + bw && x + bw < x1 {
                continue;
            }
            let off = row_base + x * 4;
            let db = dst[off] as u32;
            let dg = dst[off + 1] as u32;
            let dr = dst[off + 2] as u32;
            dst[off] = ((sb * sa + db * inv_a) >> 8) as u8;
            dst[off + 1] = ((sg * sa + dg * inv_a) >> 8) as u8;
            dst[off + 2] = ((sr * sa + dr * inv_a) >> 8) as u8;
            dst[off + 3] = 0xFF;
        }
    }
}

// ---------------------------------------------------------------------------
// Live Linux DRM/KMS Dumb-Buffer Scanout Session
// ---------------------------------------------------------------------------

#[cfg(target_os = "linux")]
struct DrmDumbBuffer {
    width: u32,
    height: u32,
    pitch: u32,
    size: usize,
    handle: u32,
    fb_id: u32,
    map_ptr: *mut u8,
}

#[cfg(target_os = "linux")]
// SAFETY: `DrmDumbBuffer` exclusively owns its mmap'd scanout memory and is only mutated
// while holding `&mut self` (behind the session's Mutex).
unsafe impl Send for DrmDumbBuffer {}

#[cfg(target_os = "linux")]
impl DrmDumbBuffer {
    fn create(fd: i32, width: u32, height: u32) -> Result<Self, String> {
        let mut create = DrmModeCreateDumb {
            width,
            height,
            bpp: 32,
            ..Default::default()
        };
        ioctl_abi::drm_ioctl(fd, ioctl_abi::DRM_IOCTL_MODE_CREATE_DUMB, &mut create)
            .map_err(|e| format!("DRM_IOCTL_MODE_CREATE_DUMB failed (errno={e})"))?;

        let handle = create.handle;
        let pitch = create.pitch;
        let size = create.size as usize;

        // Try modern ADDFB2 (XRGB8888), falling back cleanly to legacy ADDFB (depth 24 / bpp 32).
        let mut fb2 = DrmModeFbCmd2 {
            width,
            height,
            pixel_format: DRM_FORMAT_XRGB8888,
            handles: [handle, 0, 0, 0],
            pitches: [pitch, 0, 0, 0],
            offsets: [0; 4],
            ..Default::default()
        };
        let fb_id = match ioctl_abi::drm_ioctl(fd, ioctl_abi::DRM_IOCTL_MODE_ADDFB2, &mut fb2) {
            Ok(()) => fb2.fb_id,
            Err(err2) => {
                debug!(errno = err2, "ADDFB2 unsupported; falling back to legacy ADDFB");
                let mut fb1 = DrmModeFbCmd {
                    width,
                    height,
                    pitch,
                    bpp: 32,
                    depth: 24,
                    handle,
                    ..Default::default()
                };
                if let Err(err1) =
                    ioctl_abi::drm_ioctl(fd, ioctl_abi::DRM_IOCTL_MODE_ADDFB, &mut fb1)
                {
                    let mut destroy = DrmModeDestroyDumb { handle };
                    let _ = ioctl_abi::drm_ioctl(
                        fd,
                        ioctl_abi::DRM_IOCTL_MODE_DESTROY_DUMB,
                        &mut destroy,
                    );
                    return Err(format!(
                        "DRM_IOCTL_MODE_ADDFB2 (errno={err2}) and ADDFB (errno={err1}) both failed"
                    ));
                }
                fb1.fb_id
            }
        };

        let mut map = DrmModeMapDumb {
            handle,
            ..Default::default()
        };
        if let Err(e) = ioctl_abi::drm_ioctl(fd, ioctl_abi::DRM_IOCTL_MODE_MAP_DUMB, &mut map) {
            let mut rm = fb_id;
            let _ = ioctl_abi::drm_ioctl(fd, ioctl_abi::DRM_IOCTL_MODE_RMFB, &mut rm);
            let mut destroy = DrmModeDestroyDumb { handle };
            let _ = ioctl_abi::drm_ioctl(fd, ioctl_abi::DRM_IOCTL_MODE_DESTROY_DUMB, &mut destroy);
            return Err(format!("DRM_IOCTL_MODE_MAP_DUMB failed (errno={e})"));
        }

        // SAFETY: `map.offset` and `size` were returned by the kernel for `fd`.
        let ptr = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                size,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                fd,
                map.offset as libc::off_t,
            )
        };
        if ptr == libc::MAP_FAILED || ptr.is_null() {
            let err = ioctl_abi::last_errno();
            let mut rm = fb_id;
            let _ = ioctl_abi::drm_ioctl(fd, ioctl_abi::DRM_IOCTL_MODE_RMFB, &mut rm);
            let mut destroy = DrmModeDestroyDumb { handle };
            let _ = ioctl_abi::drm_ioctl(fd, ioctl_abi::DRM_IOCTL_MODE_DESTROY_DUMB, &mut destroy);
            return Err(format!("mmap of DRM dumb buffer failed (errno={err})"));
        }

        // Zero-initialize scanout memory before first CRTC bind.
        // SAFETY: `ptr` is valid for `size` writable bytes.
        unsafe {
            std::ptr::write_bytes(ptr as *mut u8, 0, size);
        }

        Ok(Self {
            width,
            height,
            pitch,
            size,
            handle,
            fb_id,
            map_ptr: ptr as *mut u8,
        })
    }

    fn pixels_mut(&mut self) -> &mut [u8] {
        // SAFETY: Exclusive `&mut self` borrow over valid mmap'd buffer of `self.size` bytes.
        unsafe { std::slice::from_raw_parts_mut(self.map_ptr, self.size) }
    }

    fn destroy(self, fd: i32) {
        if !self.map_ptr.is_null() && self.size > 0 {
            // SAFETY: Matches `mmap` in `Self::create`.
            unsafe {
                libc::munmap(self.map_ptr as *mut libc::c_void, self.size);
            }
        }
        let mut rm = self.fb_id;
        let _ = ioctl_abi::drm_ioctl(fd, ioctl_abi::DRM_IOCTL_MODE_RMFB, &mut rm);
        let mut destroy = DrmModeDestroyDumb {
            handle: self.handle,
        };
        let _ = ioctl_abi::drm_ioctl(fd, ioctl_abi::DRM_IOCTL_MODE_DESTROY_DUMB, &mut destroy);
    }
}

/// Active DRM/KMS scanout controller holding the DRM device fd, RAII [`VtGuard`],
/// double-buffered dumb framebuffers, CRTC/connector bindings, and original CRTC state
/// restored cleanly on [`Drop`].
pub struct DrmScanoutSession {
    #[cfg(target_os = "linux")]
    fd: i32,
    #[cfg(target_os = "linux")]
    connector_id: u32,
    #[cfg(target_os = "linux")]
    crtc_id: u32,
    #[cfg(target_os = "linux")]
    mode: DrmModeModeInfo,
    #[cfg(target_os = "linux")]
    saved_crtc: Option<DrmModeCrtc>,
    #[cfg(target_os = "linux")]
    buffers: Vec<DrmDumbBuffer>,
    #[cfg(target_os = "linux")]
    front_idx: usize,
    #[cfg(target_os = "linux")]
    strategy: DrmPresentStrategy,
    #[cfg(target_os = "linux")]
    vt_guard: Option<VtGuard>,
    #[cfg(target_os = "linux")]
    dirtyfb_supported: bool,
    #[cfg(target_os = "linux")]
    presented_frames: u64,
    dirty_coalescer: DirtyRectCoalescer,
    output: OutputInfo,
}

impl DrmScanoutSession {
    /// Opens the primary DRM node, acquires DRM master, discovers the connected connector,
    /// preferred mode, and CRTC, switches the active VT to `KD_GRAPHICS` (with RAII restore),
    /// allocates double-buffered dumb scanout buffers, and activates the CRTC immediately.
    pub fn open(backend: &DrmBackend) -> Result<Self, String> {
        #[cfg(target_os = "linux")]
        {
            use std::ffi::CString;
            use std::os::unix::ffi::OsStrExt;

            let c_node = CString::new(backend.primary_node.as_os_str().as_bytes())
                .map_err(|_| "invalid DRM device path".to_string())?;
            // SAFETY: Valid NUL-terminated device path.
            let fd = unsafe { libc::open(c_node.as_ptr(), libc::O_RDWR | libc::O_CLOEXEC) };
            if fd < 0 {
                return Err(format!(
                    "failed to open DRM device {} (errno={})",
                    backend.primary_node.display(),
                    ioctl_abi::last_errno()
                ));
            }

            // Acquire DRM master; non-root users who are the first opener of `/dev/dri/card0`
            // are already granted master by the kernel on `open()`, so EACCES/EPERM is non-fatal.
            match ioctl_abi::drm_ioctl_noarg(fd, ioctl_abi::DRM_IOCTL_SET_MASTER) {
                Ok(()) => info!(device = %backend.primary_node.display(), "acquired DRM master"),
                Err(err) if err == libc::EACCES || err == libc::EPERM => {
                    debug!(
                        device = %backend.primary_node.display(),
                        errno = err,
                        "DRM_IOCTL_SET_MASTER returned EACCES/EPERM; continuing with kernel open()-granted master"
                    );
                }
                Err(err) => {
                    warn!(
                        device = %backend.primary_node.display(),
                        errno = err,
                        "DRM_IOCTL_SET_MASTER returned error; attempting modeset anyway"
                    );
                }
            }

            let (connector_id, crtc_id, mode, output) = match discover_active_output(fd) {
                Ok(found) => found,
                Err(err) => {
                    let _ = ioctl_abi::drm_ioctl_noarg(fd, ioctl_abi::DRM_IOCTL_DROP_MASTER);
                    unsafe {
                        libc::close(fd);
                    }
                    return Err(err);
                }
            };

            // Save original CRTC state so `fbcon` can be restored cleanly on exit.
            let mut saved_crtc_raw = DrmModeCrtc {
                crtc_id,
                ..Default::default()
            };
            let saved_crtc =
                if ioctl_abi::drm_ioctl(fd, ioctl_abi::DRM_IOCTL_MODE_GETCRTC, &mut saved_crtc_raw)
                    .is_ok()
                {
                    Some(saved_crtc_raw)
                } else {
                    None
                };

            let w = mode.hdisplay as u32;
            let h = mode.vdisplay as u32;
            let first_buf = match DrmDumbBuffer::create(fd, w, h) {
                Ok(b) => b,
                Err(err) => {
                    let _ = ioctl_abi::drm_ioctl_noarg(fd, ioctl_abi::DRM_IOCTL_DROP_MASTER);
                    unsafe {
                        libc::close(fd);
                    }
                    return Err(err);
                }
            };
            let mut buffers = vec![first_buf];
            // Allocate a second dumb buffer for tear-free double-buffered swaps when VRAM allows.
            match DrmDumbBuffer::create(fd, w, h) {
                Ok(second_buf) => buffers.push(second_buf),
                Err(err) => {
                    warn!(error = %err, "second DRM dumb buffer unavailable; using single-buffered scanout");
                }
            }

            // Switch the active VT to `KD_GRAPHICS` BEFORE binding CRTC so `fbcon` stops
            // drawing text console glyphs over our framebuffer.
            let vt_guard = match VtGuard::acquire() {
                Ok(guard) => Some(guard),
                Err(err) => {
                    warn!(error = %err, "unable to switch active VT to KD_GRAPHICS; continuing DRM modeset");
                    None
                }
            };

            let initial_fb_id = buffers[0].fb_id;
            if let Err(err) = drm_set_crtc(fd, crtc_id, initial_fb_id, connector_id, &mode) {
                for buf in buffers {
                    buf.destroy(fd);
                }
                drop(vt_guard);
                let _ = ioctl_abi::drm_ioctl_noarg(fd, ioctl_abi::DRM_IOCTL_DROP_MASTER);
                unsafe {
                    libc::close(fd);
                }
                return Err(format!("initial drmModeSetCrtc failed (errno={err})"));
            }

            let dirtyfb_supported = match drm_dirty_fb(fd, initial_fb_id, w, h) {
                Ok(()) => true,
                Err(errno) if should_ignore_dirtyfb_errno(errno) => false,
                Err(errno) => {
                    debug!(errno, "initial drmModeDirtyFB returned non-fatal error");
                    true
                }
            };

            let strategy = backend.present_strategy();
            info!(
                device = %backend.primary_node.display(),
                driver = %backend.driver_name,
                output = %output.name,
                width = output.width,
                height = output.height,
                refresh_mhz = output.refresh_mhz,
                connector_id,
                crtc_id,
                buffers = buffers.len(),
                ?strategy,
                dirtyfb_supported,
                vt_graphics = vt_guard.as_ref().map(|v| v.is_graphics_active()).unwrap_or(false),
                "DRM/KMS scanout session activated"
            );

            Ok(Self {
                fd,
                connector_id,
                crtc_id,
                mode,
                saved_crtc,
                buffers,
                front_idx: 0,
                strategy,
                vt_guard,
                dirtyfb_supported,
                presented_frames: 0,
                dirty_coalescer: DirtyRectCoalescer::new(w, h, 32),
                output,
            })
        }

        #[cfg(not(target_os = "linux"))]
        {
            let _ = backend;
            Err("DRM/KMS scanout is only supported on Linux".into())
        }
    }

    /// Returns the discovered active display output metadata (connector name, resolution, refresh).
    pub fn output_info(&self) -> OutputInfo {
        self.output.clone()
    }

    /// Coalesces logical damage rectangles into integer `drmModeDirtyFB` clips bounded by
    /// the active scanout resolution.
    pub fn coalesce_damage_clips(
        &mut self,
        damage_rects: &[Rect],
        force_full: bool,
    ) -> Vec<DamageClipRect> {
        self.dirty_coalescer.clear();
        if force_full || damage_rects.is_empty() {
            self.dirty_coalescer.mark_full();
        } else {
            for &rect in damage_rects {
                self.dirty_coalescer.push(rect);
            }
            if self.dirty_coalescer.clips().is_empty() {
                self.dirty_coalescer.mark_full();
            }
        }
        self.dirty_coalescer.take_clips()
    }

    /// Renders the latest wallpaper frame and Liquid Glass/window [`GpuDrawBatch`] into the
    /// back dumb framebuffer and flushes scanout updates to the DRM CRTC (`drmModeSetCrtc` /
    /// `drmModePageFlip` + `drmModeDirtyFB`) with full-screen damage.
    pub fn present_frame(
        &mut self,
        wallpaper: &WallpaperRenderPass,
        batch: &GpuDrawBatch,
        theme: &ThemeTokens,
    ) {
        self.present_frame_with_damage(wallpaper, batch, theme, &[]);
    }

    /// Renders the latest wallpaper frame and Liquid Glass/window [`GpuDrawBatch`] into the
    /// back dumb framebuffer and flushes coalesced `damage_rects` via `drmModeDirtyFB`.
    pub fn present_frame_with_damage(
        &mut self,
        wallpaper: &WallpaperRenderPass,
        batch: &GpuDrawBatch,
        theme: &ThemeTokens,
        damage_rects: &[Rect],
    ) {
        self.present_frame_with_overlay(wallpaper, batch, theme, damage_rects, None);
    }

    /// Renders the latest wallpaper frame, [`GpuDrawBatch`], and optional
    /// [`DesktopOverlaySnapshot`] (mapped layer-shell surfaces, application windows,
    /// Liquid Glass TopBar/Dock/Overlays, and software cursor) into the back dumb
    /// framebuffer and flushes coalesced `damage_rects` via `drmModeSetCrtc`/`drmModeDirtyFB`.
    pub fn present_frame_with_overlay(
        &mut self,
        wallpaper: &WallpaperRenderPass,
        batch: &GpuDrawBatch,
        _theme: &ThemeTokens,
        damage_rects: &[Rect],
        overlay: Option<&DesktopOverlaySnapshot>,
    ) {
        #[cfg(target_os = "linux")]
        {
            if self.buffers.is_empty() {
                return;
            }
            let force_full = self.presented_frames == 0 || damage_rects.is_empty();
            let clips = self.coalesce_damage_clips(damage_rects, force_full);
            let back_idx = (self.front_idx + 1) % self.buffers.len();
            let (fb_id, width, height) = {
                let buf = &mut self.buffers[back_idx];
                let bw = buf.width;
                let bh = buf.height;
                let pitch = buf.pitch as usize;
                let pixels = buf.pixels_mut();
                blit_rgba_cover_to_xrgb8888(
                    &wallpaper.texture.rgba,
                    wallpaper.texture.width,
                    wallpaper.texture.height,
                    wallpaper.uv_rect,
                    wallpaper.dim_factor,
                    pixels,
                    bw,
                    bh,
                    pitch,
                );
                composite_batch_onto_xrgb8888(batch, pixels, bw, bh, pitch);
                if let Some(ov) = overlay {
                    if let Ok(mut canvas) = Xrgb8888Canvas::new(bw, bh, pitch, pixels) {
                        composite_desktop_overlay(&mut canvas, ov);
                    }
                }
                (buf.fb_id, bw, bh)
            };

            match self.strategy {
                DrmPresentStrategy::LegacySetCrtcAndDirtyFb => {
                    if let Err(errno) =
                        drm_set_crtc(self.fd, self.crtc_id, fb_id, self.connector_id, &self.mode)
                    {
                        debug!(
                            errno,
                            fb_id,
                            frame = self.presented_frames,
                            "drmModeSetCrtc failed during legacy frame present"
                        );
                    }
                    if self.dirtyfb_supported {
                        if let Err(errno) =
                            drm_dirty_fb_clips(self.fd, fb_id, &clips, width, height)
                        {
                            if should_ignore_dirtyfb_errno(errno) {
                                self.dirtyfb_supported = false;
                            } else {
                                debug!(
                                    errno,
                                    fb_id,
                                    clips = clips.len(),
                                    "drmModeDirtyFB returned error"
                                );
                            }
                        }
                    }
                }
                DrmPresentStrategy::PageFlipWithFallback => {
                    let mut flip = DrmModeCrtcPageFlip {
                        crtc_id: self.crtc_id,
                        fb_id,
                        flags: 0,
                        reserved: 0,
                        user_data: self.presented_frames,
                    };
                    if let Err(errno) = ioctl_abi::drm_ioctl(
                        self.fd,
                        ioctl_abi::DRM_IOCTL_MODE_PAGE_FLIP,
                        &mut flip,
                    ) {
                        if should_fallback_page_flip_errno(errno) {
                            let _ = drm_set_crtc(
                                self.fd,
                                self.crtc_id,
                                fb_id,
                                self.connector_id,
                                &self.mode,
                            );
                        } else {
                            debug!(errno, fb_id, "drmModePageFlip failed");
                        }
                    }
                    if self.dirtyfb_supported {
                        if let Err(errno) =
                            drm_dirty_fb_clips(self.fd, fb_id, &clips, width, height)
                        {
                            if should_ignore_dirtyfb_errno(errno) {
                                self.dirtyfb_supported = false;
                            }
                        }
                    }
                }
            }

            self.front_idx = back_idx;
            self.presented_frames = self.presented_frames.saturating_add(1);
            if self.presented_frames == 1 {
                info!(
                    output = %self.output.name,
                    width,
                    height,
                    fb_id,
                    clips = clips.len(),
                    "presented initial graphical frame to DRM/KMS scanout"
                );
            }
        }

        #[cfg(not(target_os = "linux"))]
        {
            let _ = self.coalesce_damage_clips(damage_rects, true);
            let _ = (wallpaper, batch, _theme, overlay);
        }
    }
}

#[cfg(target_os = "linux")]
impl Drop for DrmScanoutSession {
    fn drop(&mut self) {
        if let Some(saved) = self.saved_crtc.take() {
            if saved.fb_id != 0 && saved.mode_valid != 0 {
                let _ = drm_set_crtc(
                    self.fd,
                    saved.crtc_id,
                    saved.fb_id,
                    self.connector_id,
                    &saved.mode,
                );
            }
        }
        let buffers = std::mem::take(&mut self.buffers);
        for buf in buffers {
            buf.destroy(self.fd);
        }
        if let Some(mut vt) = self.vt_guard.take() {
            vt.restore();
        }
        let _ = ioctl_abi::drm_ioctl_noarg(self.fd, ioctl_abi::DRM_IOCTL_DROP_MASTER);
        if self.fd >= 0 {
            // SAFETY: Closing owned DRM device descriptor.
            unsafe {
                libc::close(self.fd);
            }
            self.fd = -1;
        }
        info!("closed DRM/KMS scanout session cleanly");
    }
}

#[cfg(target_os = "linux")]
fn discover_active_output(fd: i32) -> Result<(u32, u32, DrmModeModeInfo, OutputInfo), String> {
    let mut res = DrmModeCardRes::default();
    ioctl_abi::drm_ioctl(fd, ioctl_abi::DRM_IOCTL_MODE_GETRESOURCES, &mut res)
        .map_err(|e| format!("DRM_IOCTL_MODE_GETRESOURCES (pass 1) failed (errno={e})"))?;

    let mut fbs = vec![0u32; res.count_fbs as usize];
    let mut crtcs = vec![0u32; res.count_crtcs as usize];
    let mut connectors = vec![0u32; res.count_connectors as usize];
    let mut encoders = vec![0u32; res.count_encoders as usize];

    if !fbs.is_empty() {
        res.fb_id_ptr = fbs.as_mut_ptr() as u64;
    }
    if !crtcs.is_empty() {
        res.crtc_id_ptr = crtcs.as_mut_ptr() as u64;
    }
    if !connectors.is_empty() {
        res.connector_id_ptr = connectors.as_mut_ptr() as u64;
    }
    if !encoders.is_empty() {
        res.encoder_id_ptr = encoders.as_mut_ptr() as u64;
    }

    ioctl_abi::drm_ioctl(fd, ioctl_abi::DRM_IOCTL_MODE_GETRESOURCES, &mut res)
        .map_err(|e| format!("DRM_IOCTL_MODE_GETRESOURCES (pass 2) failed (errno={e})"))?;

    if crtcs.is_empty() || connectors.is_empty() {
        return Err("DRM card reports zero CRTCs or connectors".into());
    }

    // Prefer explicitly CONNECTED connectors, falling back to UNKNOWNCONNECTION with modes
    // (seen on some virtual GPUs like bochs/cirrus).
    const DRM_MODE_UNKNOWNCONNECTION: u32 = 3;
    for want_status in [DRM_MODE_CONNECTED, DRM_MODE_UNKNOWNCONNECTION] {
        for &conn_id in &connectors {
            let mut conn = DrmModeGetConnector {
                connector_id: conn_id,
                ..Default::default()
            };
            if ioctl_abi::drm_ioctl(fd, ioctl_abi::DRM_IOCTL_MODE_GETCONNECTOR, &mut conn).is_err()
            {
                continue;
            }
            if conn.connection != want_status || conn.count_modes == 0 {
                continue;
            }

            let mut modes = vec![DrmModeModeInfo::default(); conn.count_modes as usize];
            let mut conn_encoders = vec![0u32; conn.count_encoders as usize];
            let mut props = vec![0u32; conn.count_props as usize];
            let mut prop_values = vec![0u64; conn.count_props as usize];

            if !modes.is_empty() {
                conn.modes_ptr = modes.as_mut_ptr() as u64;
            }
            if !conn_encoders.is_empty() {
                conn.encoders_ptr = conn_encoders.as_mut_ptr() as u64;
            }
            if !props.is_empty() {
                conn.props_ptr = props.as_mut_ptr() as u64;
                conn.prop_values_ptr = prop_values.as_mut_ptr() as u64;
            }

            if ioctl_abi::drm_ioctl(fd, ioctl_abi::DRM_IOCTL_MODE_GETCONNECTOR, &mut conn).is_err()
            {
                continue;
            }

            let actual_modes = (conn.count_modes as usize).min(modes.len());
            let Some(mode) = choose_connector_mode(&modes[..actual_modes]) else {
                continue;
            };

            // Resolve an active or compatible CRTC via the connector's encoder(s).
            let mut chosen_crtc: Option<u32> = None;
            if conn.encoder_id != 0 {
                let mut enc = DrmModeGetEncoder {
                    encoder_id: conn.encoder_id,
                    ..Default::default()
                };
                if ioctl_abi::drm_ioctl(fd, ioctl_abi::DRM_IOCTL_MODE_GETENCODER, &mut enc).is_ok()
                    && enc.crtc_id != 0
                {
                    chosen_crtc = Some(enc.crtc_id);
                }
            }
            if chosen_crtc.is_none() {
                let actual_encoders = (conn.count_encoders as usize).min(conn_encoders.len());
                'enc_search: for &enc_id in &conn_encoders[..actual_encoders] {
                    let mut enc = DrmModeGetEncoder {
                        encoder_id: enc_id,
                        ..Default::default()
                    };
                    if ioctl_abi::drm_ioctl(fd, ioctl_abi::DRM_IOCTL_MODE_GETENCODER, &mut enc)
                        .is_ok()
                    {
                        if enc.crtc_id != 0 {
                            chosen_crtc = Some(enc.crtc_id);
                            break 'enc_search;
                        }
                        for (idx, &cid) in crtcs.iter().enumerate() {
                            if idx < 32 && (enc.possible_crtcs & (1u32 << idx)) != 0 {
                                chosen_crtc = Some(cid);
                                break 'enc_search;
                            }
                        }
                    }
                }
            }
            let crtc_id = chosen_crtc.unwrap_or(crtcs[0]);
            let name = connector_type_name(conn.connector_type, conn.connector_type_id);
            let output = OutputInfo {
                name,
                width: mode.hdisplay as u32,
                height: mode.vdisplay as u32,
                refresh_mhz: mode.refresh_mhz(),
                scale: 1.0,
            };
            return Ok((conn_id, crtc_id, mode, output));
        }
    }

    Err("no connected DRM connector with valid display modes found".into())
}

#[cfg(target_os = "linux")]
fn drm_set_crtc(
    fd: i32,
    crtc_id: u32,
    fb_id: u32,
    connector_id: u32,
    mode: &DrmModeModeInfo,
) -> Result<(), i32> {
    let connectors = [connector_id];
    let mut crtc = DrmModeCrtc {
        set_connectors_ptr: connectors.as_ptr() as u64,
        count_connectors: 1,
        crtc_id,
        fb_id,
        x: 0,
        y: 0,
        gamma_size: 0,
        mode_valid: 1,
        mode: *mode,
    };
    ioctl_abi::drm_ioctl(fd, ioctl_abi::DRM_IOCTL_MODE_SETCRTC, &mut crtc)
}

fn damage_clips_to_drm_rects(
    clips: &[DamageClipRect],
    width: u32,
    height: u32,
) -> Vec<DrmClipRect> {
    let mut out: Vec<DrmClipRect> = clips
        .iter()
        .filter_map(|c| {
            let x1 = c.x1.min(width).min(u16::MAX as u32) as u16;
            let y1 = c.y1.min(height).min(u16::MAX as u32) as u16;
            let x2 = c.x2.min(width).min(u16::MAX as u32) as u16;
            let y2 = c.y2.min(height).min(u16::MAX as u32) as u16;
            if x2 > x1 && y2 > y1 {
                Some(DrmClipRect { x1, y1, x2, y2 })
            } else {
                None
            }
        })
        .collect();
    if out.is_empty() && width > 0 && height > 0 {
        out.push(DrmClipRect {
            x1: 0,
            y1: 0,
            x2: width.min(u16::MAX as u32) as u16,
            y2: height.min(u16::MAX as u32) as u16,
        });
    }
    out
}

#[cfg(target_os = "linux")]
fn drm_dirty_fb_clips(
    fd: i32,
    fb_id: u32,
    clips: &[DamageClipRect],
    width: u32,
    height: u32,
) -> Result<(), i32> {
    let drm_clips = damage_clips_to_drm_rects(clips, width, height);
    let mut dirty = DrmModeFbDirtyCmd {
        fb_id,
        flags: 0,
        color: 0,
        num_clips: drm_clips.len() as u32,
        clips_ptr: if drm_clips.is_empty() {
            0
        } else {
            drm_clips.as_ptr() as u64
        },
    };
    match ioctl_abi::drm_ioctl(fd, ioctl_abi::DRM_IOCTL_MODE_DIRTYFB, &mut dirty) {
        Ok(()) => Ok(()),
        Err(errno) if errno == libc::EINVAL => {
            // Some legacy drivers accept `num_clips = 0` to mark the entire FB dirty.
            let mut whole = DrmModeFbDirtyCmd {
                fb_id,
                flags: 0,
                color: 0,
                num_clips: 0,
                clips_ptr: 0,
            };
            ioctl_abi::drm_ioctl(fd, ioctl_abi::DRM_IOCTL_MODE_DIRTYFB, &mut whole)
        }
        Err(errno) => Err(errno),
    }
}

#[cfg(target_os = "linux")]
fn drm_dirty_fb(fd: i32, fb_id: u32, width: u32, height: u32) -> Result<(), i32> {
    drm_dirty_fb_clips(fd, fb_id, &[], width, height)
}

fn env_truthy(key: &str) -> bool {
    std::env::var(key)
        .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
        .unwrap_or(false)
}

fn detect_drm_driver(card_name: &str) -> String {
    let uevent = PathBuf::from("/sys/class/drm")
        .join(card_name)
        .join("device/uevent");
    if let Ok(raw) = std::fs::read_to_string(uevent) {
        for line in raw.lines() {
            if let Some(drv) = line.strip_prefix("DRIVER=") {
                return drv.trim().to_string();
            }
        }
    }
    "unknown".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use furryties_ipc::types::LiquidGlassUniforms;
    use furryties_ui::math::{ColorRGBA, CornerRadii};

    #[test]
    fn blit_rgba_to_xrgb8888_respects_pitch_stride_and_channel_swizzle() {
        // 2x2 RGBA source: top-left red, top-right green, bottom-left blue, bottom-right white
        let src = vec![
            255, 0, 0, 255, // (0,0) R
            0, 255, 0, 255, // (1,0) G
            0, 0, 255, 255, // (0,1) B
            200, 150, 100, 255, // (1,1) warm
        ];
        // Padded pitch = 16 bytes for a 2px-wide row (8 bytes pixel data + 8 bytes stride padding)
        let pitch = 16usize;
        let mut dst = vec![0xAAu8; pitch * 2];

        blit_rgba_cover_to_xrgb8888(&src, 2, 2, [0.0, 0.0, 1.0, 1.0], 1.0, &mut dst, 2, 2, pitch);

        // Row 0: (0,0) RGBA(255,0,0) -> XRGB8888 [B=0, G=0, R=255, X=255]
        assert_eq!(&dst[0..4], &[0, 0, 255, 255]);
        // Row 0: (1,0) RGBA(0,255,0) -> XRGB8888 [B=0, G=255, R=0, X=255]
        assert_eq!(&dst[4..8], &[0, 255, 0, 255]);
        // Stride padding bytes untouched
        assert_eq!(&dst[8..16], &[0xAAu8; 8]);
        // Row 1 starts at byte offset `pitch` (16)
        assert_eq!(&dst[16..20], &[255, 0, 0, 255]);
        assert_eq!(&dst[20..24], &[100, 150, 200, 255]);
    }

    #[test]
    fn blit_rgba_handles_cover_uv_crop_dim_guard_and_empty_fallback() {
        // 4x1 RGBA: [black, red, red, black]; cover UV [0.25, 0.0, 0.75, 1.0] selects red center
        let src = vec![
            0, 0, 0, 255, 240, 20, 10, 255, 240, 20, 10, 255, 0, 0, 0, 255,
        ];
        let mut dst = vec![0u8; 2 * 4];
        // dim_factor = 0.0 must safely default to 1.0 (never black-screen)
        blit_rgba_cover_to_xrgb8888(&src, 4, 1, [0.25, 0.0, 0.75, 1.0], 0.0, &mut dst, 2, 1, 8);
        assert_eq!(&dst[0..4], &[10, 20, 240, 255]);
        assert_eq!(&dst[4..8], &[10, 20, 240, 255]);

        // Empty source paints non-black twilight-obsidian fallback
        let mut fallback_dst = vec![0u8; 4 * 4 * 4];
        blit_rgba_cover_to_xrgb8888(&[], 0, 0, [0.0, 0.0, 1.0, 1.0], 1.0, &mut fallback_dst, 4, 4, 16);
        assert!(fallback_dst[0] > 0 && fallback_dst[3] == 0xFF);
    }

    #[test]
    fn composite_batch_blends_quad_and_glass_onto_xrgb8888() {
        let mut dst = vec![0u8; 16 * 16 * 4];
        for px in dst.chunks_exact_mut(4) {
            px.copy_from_slice(&[20, 20, 20, 255]);
        }
        let mut batch = GpuDrawBatch::new(Rect::new(0.0, 0.0, 16.0, 16.0));
        batch.push_quad(
            Rect::new(2.0, 2.0, 4.0, 4.0),
            CornerRadii::ZERO,
            ColorRGBA::new(1.0, 0.0, 0.0, 1.0),
            0.0,
            1.0,
        );
        batch.push_glass(
            Rect::new(8.0, 8.0, 6.0, 6.0),
            CornerRadii::uniform(4.0),
            LiquidGlassUniforms::default(),
            2.0,
        );

        composite_batch_onto_xrgb8888(&batch, &mut dst, 16, 16, 16 * 4);
        // Pixel (3,3) inside opaque red quad -> [B=0, G=0, R=255, X=255]
        let off = (3 * 16 + 3) * 4;
        assert_eq!(&dst[off..off + 4], &[0, 0, 255, 255]);
        // Pixel (0,0) outside all quads remains background [20, 20, 20, 255]
        assert_eq!(&dst[0..4], &[20, 20, 20, 255]);
    }

    #[test]
    fn drm_strategy_dirtyfb_errno_and_mode_selection_logic() {
        assert_eq!(
            select_present_strategy(DrmModesetMode::Legacy, true, "vmwgfx"),
            DrmPresentStrategy::LegacySetCrtcAndDirtyFb
        );
        assert_eq!(
            select_present_strategy(DrmModesetMode::Atomic, false, "amdgpu"),
            DrmPresentStrategy::PageFlipWithFallback
        );
        assert!(is_legacy_dirtyfb_driver("vmwgfx"));
        assert!(is_legacy_dirtyfb_driver("qxl"));
        assert!(is_legacy_dirtyfb_driver("bochs-drm"));
        assert!(!is_legacy_dirtyfb_driver("amdgpu"));

        assert!(should_ignore_dirtyfb_errno(libc::ENOSYS));
        assert!(should_ignore_dirtyfb_errno(libc::EOPNOTSUPP));
        assert!(!should_ignore_dirtyfb_errno(libc::EACCES));

        assert!(should_fallback_page_flip_errno(libc::EBUSY));
        assert!(should_fallback_page_flip_errno(libc::ENOSYS));
        assert!(!should_fallback_page_flip_errno(libc::EACCES));

        assert_eq!(connector_type_name(15, 1), "Virtual-1");
        assert_eq!(connector_type_name(14, 1), "eDP-1");
        assert_eq!(connector_type_name(11, 2), "HDMI-A-2");

        let m_small = DrmModeModeInfo {
            hdisplay: 800,
            vdisplay: 600,
            vrefresh: 60,
            ..Default::default()
        };
        let m_pref = DrmModeModeInfo {
            hdisplay: 1280,
            vdisplay: 800,
            vrefresh: 60,
            r#type: DRM_MODE_TYPE_PREFERRED,
            ..Default::default()
        };
        let picked = choose_connector_mode(&[m_small, m_pref]).expect("mode");
        assert_eq!((picked.hdisplay, picked.vdisplay), (1280, 800));
        assert_eq!(picked.refresh_mhz(), 60_000);
    }

    #[test]
    fn damage_clips_convert_to_clamped_drm_clip_rects() {
        let mut coalescer = DirtyRectCoalescer::new(1280, 800, 16);
        coalescer.push(Rect::new(10.0, 20.0, 100.0, 50.0));
        coalescer.push(Rect::new(50.0, 40.0, 80.0, 60.0));
        let clips = coalescer.take_clips();
        let drm_rects = damage_clips_to_drm_rects(&clips, 1280, 800);
        assert_eq!(drm_rects.len(), 1);
        assert_eq!(
            (drm_rects[0].x1, drm_rects[0].y1, drm_rects[0].x2, drm_rects[0].y2),
            (10, 20, 130, 100)
        );

        let full = damage_clips_to_drm_rects(&[], 1280, 800);
        assert_eq!(full.len(), 1);
        assert_eq!((full[0].x1, full[0].y1, full[0].x2, full[0].y2), (0, 0, 1280, 800));
    }
}
