//! Native looping Video Live Wallpaper decoder engine for `furryties-compositor`.
//!
//! Decodes looping muted video frames asynchronously via a managed `ffmpeg` child
//! process (`-stream_loop -1 -re -an ... -f rawvideo -pix_fmt rgba pipe:1`) into a
//! double-buffered RGBA8 frame slot — avoiding fragile C-bindgen FFmpeg bindings
//! against Arch Linux rolling headers.
//!
//! Automatically caps decode resolution and framerate in VM / software GL (`llvmpipe`)
//! environments (`1280x720 @ 24fps` vs `1920x1080 @ 30fps` on hardware GPUs), supports
//! instant pause/resume on fullscreen occlusion or lockscreen, and guarantees clean
//! child process termination on switch or `Drop`.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use tokio::sync::Notify;
use tracing::{debug, info, warn};

/// Default fallback resolution when `ffprobe` is unavailable or returns no stream size.
pub const DEFAULT_FALLBACK_WIDTH: u32 = 1280;
pub const DEFAULT_FALLBACK_HEIGHT: u32 = 720;

/// Maximum consecutive spawn/stream failures before the worker stops restarting.
const MAX_CONSECUTIVE_FAILURES: u32 = 5;

/// Target decode ceiling selected based on hardware GPU vs VM / `llvmpipe` software mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VideoDecodeProfile {
    pub max_width: u32,
    pub max_height: u32,
    pub fps: u32,
    pub software_mode: bool,
}

impl VideoDecodeProfile {
    /// Selects `1280x720 @ 24fps` for VM / `llvmpipe` software rendering and
    /// `1920x1080 @ 30fps` for hardware GPU rendering.
    pub fn for_mode(software_mode: bool) -> Self {
        if software_mode {
            Self {
                max_width: 1280,
                max_height: 720,
                fps: 24,
                software_mode: true,
            }
        } else {
            Self {
                max_width: 1920,
                max_height: 1080,
                fps: 30,
                software_mode: false,
            }
        }
    }

    /// Detects the active profile from environment variables and system DMI/DRM hints.
    pub fn detect() -> Self {
        Self::for_mode(detect_software_or_vm_mode())
    }
}

/// Decoded RGBA8 video frame ready for zero-reallocation GPU texture upload (`glTexSubImage2D`
/// / `wgpu::Queue::write_texture`).
#[derive(Debug, Clone)]
pub struct VideoFrame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub sequence: u64,
}

/// Returns true if `path` has a supported live video wallpaper extension.
pub fn is_video_wallpaper(path: &Path) -> bool {
    furryties_theme::is_video_wallpaper_ext(path)
}

/// Returns the registry of built-in FurrytiesOS looping animated wallpapers (`default.mp4`
/// and `"Furryties Lulu Pastel"` / `furryties-03.mp4`).
pub fn builtin_video_wallpapers() -> &'static [furryties_theme::BuiltinLiveWallpaper] {
    furryties_theme::BUILTIN_LIVE_WALLPAPERS
}

/// Returns true if `path` matches one of FurrytiesOS's built-in looping animated wallpapers.
pub fn is_builtin_video_wallpaper(path: &Path) -> bool {
    furryties_theme::is_builtin_live_wallpaper(path)
}

/// Returns the expected `*-poster.png` fallback path for a live video wallpaper.
pub fn expected_video_poster_path(path: &Path) -> Option<PathBuf> {
    if !is_video_wallpaper(path) {
        return None;
    }
    if let Some(builtin) = furryties_theme::builtin_live_wallpaper_for_path(path) {
        if path == Path::new(builtin.path) {
            return Some(PathBuf::from(builtin.poster_path));
        }
    }
    Some(furryties_theme::sibling_poster_path(path))
}

/// Resolves an existing readable poster fallback image (`*-poster.png`) for a video wallpaper,
/// checking the sibling sidecar first and then FurrytiesOS built-in poster locations.
pub fn resolve_video_poster_fallback(path: &Path) -> Option<PathBuf> {
    furryties_theme::resolve_builtin_poster_fallback(path).or_else(|| {
        let sibling = furryties_theme::sibling_poster_path(path);
        if sibling.is_file() {
            Some(sibling)
        } else {
            None
        }
    })
}

/// Detects whether the compositor is running under software GL (`llvmpipe`) or a VM hypervisor
/// where video wallpaper resolution and framerate should be capped at `1280x720 @ 24fps`.
pub fn detect_software_or_vm_mode() -> bool {
    let env_truthy = |key: &str| {
        std::env::var(key)
            .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
            .unwrap_or(false)
    };

    if env_truthy("LIBGL_ALWAYS_SOFTWARE")
        || env_truthy("WLR_RENDERER_ALLOW_SOFTWARE")
        || std::env::var("GALLIUM_DRIVER")
            .map(|v| v.eq_ignore_ascii_case("llvmpipe"))
            .unwrap_or(false)
    {
        return true;
    }

    for dmi_path in [
        "/sys/class/dmi/id/product_name",
        "/sys/class/dmi/id/sys_vendor",
    ] {
        if let Ok(raw) = std::fs::read_to_string(dmi_path) {
            let lower = raw.to_ascii_lowercase();
            if lower.contains("virtualbox")
                || lower.contains("qemu")
                || lower.contains("kvm")
                || lower.contains("vmware")
                || lower.contains("bochs")
            {
                return true;
            }
        }
    }

    false
}

/// Parses `ffprobe -of csv=p=0` output (e.g. `"3840,2160\n"`) into `(width, height)`,
/// safely skipping empty lines, trailing commas, `\r\n`, or non-numeric metadata rows.
pub fn parse_ffprobe_dimensions(raw: &str) -> Option<(u32, u32)> {
    for line in raw.lines() {
        let trimmed = line.trim().trim_end_matches(',');
        if trimmed.is_empty() {
            continue;
        }
        let mut parts = trimmed.split(',');
        let Some(w_str) = parts.next() else {
            continue;
        };
        let Some(h_str) = parts.next() else {
            continue;
        };
        let Ok(w) = w_str.trim().parse::<u32>() else {
            continue;
        };
        let Ok(h) = h_str.trim().parse::<u32>() else {
            continue;
        };
        if w > 0 && h > 0 {
            return Some((w, h));
        }
    }
    None
}

/// Probes source video stream dimensions using `ffprobe`.
pub fn probe_video_dimensions(path: &Path) -> Option<(u32, u32)> {
    let output = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height",
            "-of",
            "csv=p=0",
        ])
        .arg(path)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    parse_ffprobe_dimensions(&stdout)
}

/// Computes aspect-ratio-preserving target decode dimensions `(width, height)` capped at
/// `(max_w, max_h)` and aligned to even numbers (`>= 2`) for clean FFmpeg scaling.
pub fn compute_scaled_dimensions(src_w: u32, src_h: u32, max_w: u32, max_h: u32) -> (u32, u32) {
    let sw = src_w.max(2) as f64;
    let sh = src_h.max(2) as f64;
    let mw = max_w.max(2) as f64;
    let mh = max_h.max(2) as f64;

    let scale = (mw / sw).min(mh / sh).min(1.0);
    let raw_w = (sw * scale).round().max(2.0) as u32;
    let raw_h = (sh * scale).round().max(2.0) as u32;

    let even_w = (raw_w & !1).max(2);
    let even_h = (raw_h & !1).max(2);
    (even_w, even_h)
}

/// Builds the exact `ffmpeg` argument vector for muted, paced, infinitely looping raw RGBA streaming
/// using aspect-fill (`cover`) scaling + centered crop so frames never stretch even when `ffprobe`
/// fails or source media contains rotation metadata, while guaranteeing exact `target_w * target_h * 4`
/// byte frames on stdout.
pub fn build_ffmpeg_stream_args(
    path: &Path,
    target_w: u32,
    target_h: u32,
    fps: u32,
) -> Vec<String> {
    let w = (target_w & !1).max(2);
    let h = (target_h & !1).max(2);
    vec![
        "-loglevel".into(),
        "error".into(),
        "-stream_loop".into(),
        "-1".into(),
        "-re".into(),
        "-an".into(),
        "-i".into(),
        path.to_string_lossy().into_owned(),
        "-vf".into(),
        format!(
            "scale={w}:{h}:flags=bilinear:force_original_aspect_ratio=increase,crop={w}:{h}"
        ),
        "-r".into(),
        fps.clamp(1, 60).to_string(),
        "-f".into(),
        "rawvideo".into(),
        "-pix_fmt".into(),
        "rgba".into(),
        "pipe:1".into(),
    ]
}

struct SharedState {
    latest_frame: Mutex<Option<VideoFrame>>,
    redraw_pending: AtomicBool,
    redraw_notify: Arc<Notify>,
    paused: AtomicBool,
    stop: AtomicBool,
    frame_sequence: AtomicU64,
    active_child: Mutex<Option<Child>>,
    wake_lock: Mutex<()>,
    wake_cond: Condvar,
}

impl SharedState {
    fn new(redraw_notify: Arc<Notify>, initially_paused: bool) -> Self {
        Self {
            latest_frame: Mutex::new(None),
            redraw_pending: AtomicBool::new(false),
            redraw_notify,
            paused: AtomicBool::new(initially_paused),
            stop: AtomicBool::new(false),
            frame_sequence: AtomicU64::new(0),
            active_child: Mutex::new(None),
            wake_lock: Mutex::new(()),
            wake_cond: Condvar::new(),
        }
    }

    fn kill_active_child(&self) {
        if let Ok(mut guard) = self.active_child.lock() {
            if let Some(mut child) = guard.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }

    fn notify_worker(&self) {
        if let Ok(_guard) = self.wake_lock.lock() {
            self.wake_cond.notify_all();
        }
    }

    fn wait_while_paused_or_backoff(&self, duration: Option<Duration>) {
        let Ok(mut guard) = self.wake_lock.lock() else {
            return;
        };
        match duration {
            Some(dur) => {
                let _ = self.wake_cond.wait_timeout(guard, dur);
            }
            None => {
                while self.paused.load(Ordering::Acquire) && !self.stop.load(Ordering::Acquire) {
                    guard = match self.wake_cond.wait(guard) {
                        Ok(g) => g,
                        Err(poisoned) => poisoned.into_inner(),
                    };
                }
            }
        }
    }
}

/// Managed looping video wallpaper engine with double-buffered RGBA8 frame delivery,
/// automatic VM/software capping, occlusion pause/resume, and deterministic child cleanup.
pub struct VideoWallpaperEngine {
    profile: VideoDecodeProfile,
    source_path: Option<PathBuf>,
    target_dims: (u32, u32),
    redraw_notify: Arc<Notify>,
    shared: Arc<SharedState>,
    worker: Option<JoinHandle<()>>,
}

impl std::fmt::Debug for VideoWallpaperEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VideoWallpaperEngine")
            .field("profile", &self.profile)
            .field("source_path", &self.source_path)
            .field("target_dims", &self.target_dims)
            .field("active", &self.is_active())
            .field("paused", &self.is_paused())
            .finish()
    }
}

impl VideoWallpaperEngine {
    /// Creates a new video wallpaper engine using the specified software/hardware mode.
    pub fn new(software_mode: bool) -> Self {
        let profile = VideoDecodeProfile::for_mode(software_mode);
        let redraw_notify = Arc::new(Notify::new());
        Self {
            profile,
            source_path: None,
            target_dims: (profile.max_width, profile.max_height),
            shared: Arc::new(SharedState::new(Arc::clone(&redraw_notify), false)),
            redraw_notify,
            worker: None,
        }
    }

    /// Creates a new video wallpaper engine auto-detecting hardware GPU vs VM/`llvmpipe` mode.
    pub fn detect() -> Self {
        Self::new(detect_software_or_vm_mode())
    }

    /// Returns a persistent async wake-up notifier signalled whenever a new RGBA video frame
    /// is queued for GPU upload (`queue_redraw`), ensuring continuous animation even when idle.
    pub fn redraw_notifier(&self) -> Arc<Notify> {
        Arc::clone(&self.redraw_notify)
    }

    /// Returns the active decode ceiling profile (`1280x720@24` in VM/SW, `1920x1080@30` on GPU).
    pub fn profile(&self) -> VideoDecodeProfile {
        self.profile
    }

    /// Returns the active video path if a video wallpaper is loaded.
    pub fn source_path(&self) -> Option<&Path> {
        self.source_path.as_deref()
    }

    /// Returns the computed aspect-preserving target decode dimensions `(width, height)`.
    pub fn target_dimensions(&self) -> (u32, u32) {
        self.target_dims
    }

    /// Returns true if a video wallpaper worker is currently loaded.
    pub fn is_active(&self) -> bool {
        self.source_path.is_some() && self.worker.is_some()
    }

    /// Returns true if decoding is currently paused (due to occlusion, lock, or user command).
    pub fn is_paused(&self) -> bool {
        self.shared.paused.load(Ordering::Acquire)
    }

    /// Loads `path` into the looping video engine.
    ///
    /// Stops any existing `ffmpeg` worker first. If `path` is not a readable video file
    /// (e.g., a static `.png`/`.jpg`/`.webp` image or missing path), returns `false` so the
    /// caller cleanly falls back to static image rendering.
    pub fn load(&mut self, path: impl AsRef<Path>) -> bool {
        self.load_with_paused(path, false)
    }

    /// Loads `path` into the looping video engine with an explicit initial pause state,
    /// avoiding a wasted `ffmpeg` spawn when loading while occluded or user-paused.
    pub fn load_with_paused(&mut self, path: impl AsRef<Path>, initially_paused: bool) -> bool {
        self.stop();

        let path = path.as_ref();
        if !path.is_file() || !is_video_wallpaper(path) {
            return false;
        }

        let (src_w, src_h) = probe_video_dimensions(path)
            .unwrap_or((DEFAULT_FALLBACK_WIDTH, DEFAULT_FALLBACK_HEIGHT));
        let (target_w, target_h) = compute_scaled_dimensions(
            src_w,
            src_h,
            self.profile.max_width,
            self.profile.max_height,
        );

        let shared = Arc::new(SharedState::new(
            Arc::clone(&self.redraw_notify),
            initially_paused,
        ));
        let worker_shared = Arc::clone(&shared);
        let worker_path = path.to_path_buf();
        let fps = self.profile.fps;

        info!(
            path = %worker_path.display(),
            src_w,
            src_h,
            target_w,
            target_h,
            fps,
            software_mode = self.profile.software_mode,
            "starting looping video wallpaper decoder"
        );

        let handle = thread::Builder::new()
            .name("furryties-video-wp".into())
            .spawn(move || {
                video_decode_worker(worker_shared, worker_path, target_w, target_h, fps);
            });

        match handle {
            Ok(join) => {
                self.shared = shared;
                self.source_path = Some(path.to_path_buf());
                self.target_dims = (target_w, target_h);
                self.worker = Some(join);
                true
            }
            Err(err) => {
                warn!(error = %err, "failed to spawn video wallpaper worker thread");
                false
            }
        }
    }

    /// Pauses video frame decoding (kills active `ffmpeg` child to conserve CPU while occluded
    /// by an opaque fullscreen window, locked, or explicitly paused via `furryties-ctl`).
    pub fn pause(&self) {
        if !self.shared.paused.swap(true, Ordering::AcqRel) {
            debug!("pausing video live wallpaper decoder");
            self.shared.kill_active_child();
            self.shared.notify_worker();
        }
    }

    /// Resumes looping video frame decoding after pause or unocclusion.
    pub fn resume(&self) {
        if self.shared.paused.swap(false, Ordering::AcqRel) {
            debug!("resuming video live wallpaper decoder");
            self.shared.notify_worker();
        }
    }

    /// Returns true if a newly decoded RGBA8 frame is queued and waiting for upload (`queue_redraw`).
    pub fn has_pending_redraw(&self) -> bool {
        self.shared.redraw_pending.load(Ordering::Acquire)
    }

    /// Takes the newest decoded RGBA8 [`VideoFrame`] if one has arrived since the last poll,
    /// clearing the pending redraw flag atomically.
    pub fn take_latest_frame(&self) -> Option<VideoFrame> {
        if !self.shared.redraw_pending.swap(false, Ordering::AcqRel) {
            return None;
        }
        self.shared.latest_frame.lock().ok()?.take()
    }

    /// Copies the latest decoded RGBA8 frame into `dest_rgba` without reallocating when dimensions
    /// match, returning `Some((width, height, sequence))` if a new frame was uploaded.
    pub fn take_frame_into(&self, dest_rgba: &mut Vec<u8>) -> Option<(u32, u32, u64)> {
        if !self.shared.redraw_pending.swap(false, Ordering::AcqRel) {
            return None;
        }
        let mut guard = self.shared.latest_frame.lock().ok()?;
        let frame = guard.as_mut()?;
        let expected = (frame.width as usize).saturating_mul(frame.height as usize).saturating_mul(4);
        if dest_rgba.len() == expected && frame.rgba.len() == expected {
            // Double-buffer swap avoids allocating a new pixel Vec on every frame.
            std::mem::swap(dest_rgba, &mut frame.rgba);
        } else {
            dest_rgba.clear();
            dest_rgba.extend_from_slice(&frame.rgba);
        }
        Some((frame.width, frame.height, frame.sequence))
    }

    /// Stops the background decoder worker and guarantees termination of any child `ffmpeg` process.
    pub fn stop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        self.shared.kill_active_child();
        self.shared.notify_worker();

        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
        self.source_path = None;
    }
}

impl Drop for VideoWallpaperEngine {
    fn drop(&mut self) {
        self.stop();
    }
}

fn video_decode_worker(
    shared: Arc<SharedState>,
    path: PathBuf,
    width: u32,
    height: u32,
    fps: u32,
) {
    let frame_bytes = (width as usize).saturating_mul(height as usize).saturating_mul(4);
    if frame_bytes == 0 {
        return;
    }

    let mut back_buf = vec![0u8; frame_bytes];
    let mut consecutive_failures: u32 = 0;

    while !shared.stop.load(Ordering::Acquire) {
        if shared.paused.load(Ordering::Acquire) {
            shared.kill_active_child();
            shared.wait_while_paused_or_backoff(None);
            continue;
        }

        let args = build_ffmpeg_stream_args(&path, width, height, fps);
        let spawned = Command::new("ffmpeg")
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn();

        let mut child = match spawned {
            Ok(c) => c,
            Err(err) => {
                consecutive_failures += 1;
                warn!(
                    path = %path.display(),
                    error = %err,
                    attempt = consecutive_failures,
                    "failed to spawn ffmpeg for video wallpaper"
                );
                if consecutive_failures >= MAX_CONSECUTIVE_FAILURES {
                    warn!("video wallpaper worker reached max spawn failures; idling");
                    break;
                }
                let backoff = Duration::from_millis((250u64 << consecutive_failures.min(3)).min(2000));
                shared.wait_while_paused_or_backoff(Some(backoff));
                continue;
            }
        };

        let Some(mut stdout) = child.stdout.take() else {
            let _ = child.kill();
            let _ = child.wait();
            break;
        };

        if let Ok(mut guard) = shared.active_child.lock() {
            *guard = Some(child);
        }

        let mut produced_any_frame = false;
        while !shared.stop.load(Ordering::Acquire) && !shared.paused.load(Ordering::Acquire) {
            if back_buf.len() != frame_bytes {
                back_buf.resize(frame_bytes, 0);
            }
            match stdout.read_exact(&mut back_buf) {
                Ok(()) => {
                    produced_any_frame = true;
                    consecutive_failures = 0;
                    let seq = shared.frame_sequence.fetch_add(1, Ordering::Relaxed) + 1;
                    if let Ok(mut slot) = shared.latest_frame.lock() {
                        match slot.as_mut() {
                            Some(existing)
                                if existing.width == width
                                    && existing.height == height
                                    && existing.rgba.len() == frame_bytes =>
                            {
                                std::mem::swap(&mut existing.rgba, &mut back_buf);
                                existing.sequence = seq;
                            }
                            _ => {
                                let mut fresh = vec![0u8; frame_bytes];
                                std::mem::swap(&mut fresh, &mut back_buf);
                                *slot = Some(VideoFrame {
                                    width,
                                    height,
                                    rgba: fresh,
                                    sequence: seq,
                                });
                            }
                        }
                    }
                    shared.redraw_pending.store(true, Ordering::Release);
                    shared.redraw_notify.notify_one();
                }
                Err(_) => {
                    break;
                }
            }
        }

        // Always reap child process before looping or exiting so zero orphans remain.
        shared.kill_active_child();

        if shared.stop.load(Ordering::Acquire) {
            break;
        }
        if shared.paused.load(Ordering::Acquire) {
            continue;
        }

        if !produced_any_frame {
            consecutive_failures += 1;
            if consecutive_failures >= MAX_CONSECUTIVE_FAILURES {
                warn!(
                    path = %path.display(),
                    "ffmpeg video wallpaper stream exited repeatedly without frames; stopping worker"
                );
                break;
            }
        }
        let backoff = Duration::from_millis((250u64 << consecutive_failures.min(3)).min(2000));
        shared.wait_while_paused_or_backoff(Some(backoff));
    }

    shared.kill_active_child();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ffprobe_csv_dimensions() {
        assert_eq!(parse_ffprobe_dimensions("3840,2160\n"), Some((3840, 2160)));
        assert_eq!(parse_ffprobe_dimensions("1920,1080,\r\n"), Some((1920, 1080)));
        assert_eq!(
            parse_ffprobe_dimensions("N/A,N/A\n\n2560,1440\n"),
            Some((2560, 1440))
        );
        assert_eq!(parse_ffprobe_dimensions("invalid"), None);
        assert_eq!(parse_ffprobe_dimensions("0,1080"), None);
    }

    #[test]
    fn scales_dimensions_preserving_aspect_ratio_and_even_alignment() {
        // 4K source capped to 1080p in hardware mode
        assert_eq!(compute_scaled_dimensions(3840, 2160, 1920, 1080), (1920, 1080));
        // 4K source capped to 720p in VM/llvmpipe software mode
        assert_eq!(compute_scaled_dimensions(3840, 2160, 1280, 720), (1280, 720));
        // Smaller source is not upscaled unnecessarily
        assert_eq!(compute_scaled_dimensions(800, 600, 1920, 1080), (800, 600));
        // Odd dimensions round down to even values >= 2
        let (w, h) = compute_scaled_dimensions(1921, 1081, 1280, 720);
        assert_eq!(w % 2, 0);
        assert_eq!(h % 2, 0);
        assert!(w <= 1280 && h <= 720);
    }

    #[test]
    fn builds_muted_looping_rgba_ffmpeg_command() {
        let args = build_ffmpeg_stream_args(
            Path::new("/usr/share/backgrounds/furryties/default.mp4"),
            1280,
            720,
            24,
        );
        assert!(args.windows(2).any(|w| w == ["-stream_loop", "-1"]));
        assert!(args.contains(&"-re".to_string()));
        assert!(args.contains(&"-an".to_string()));
        assert!(args.windows(2).any(|w| w == ["-pix_fmt", "rgba"]));
        assert!(args.windows(2).any(|w| {
            w == [
                "-vf",
                "scale=1280:720:flags=bilinear:force_original_aspect_ratio=increase,crop=1280:720",
            ]
        }));
        assert!(args.windows(2).any(|w| w == ["-r", "24"]));
        assert_eq!(args.last().map(String::as_str), Some("pipe:1"));
    }

    #[test]
    fn profile_caps_vm_software_mode_vs_hardware_mode() {
        let sw = VideoDecodeProfile::for_mode(true);
        assert_eq!((sw.max_width, sw.max_height, sw.fps), (1280, 720, 24));
        let hw = VideoDecodeProfile::for_mode(false);
        assert_eq!((hw.max_width, hw.max_height, hw.fps), (1920, 1080, 30));
    }

    #[test]
    fn engine_ignores_static_images_and_stops_cleanly() {
        let mut engine = VideoWallpaperEngine::new(true);
        assert!(!engine.load(Path::new("/nonexistent/default.jpg")));
        assert!(!engine.load_with_paused(Path::new("/nonexistent/default.mp4"), true));
        assert!(!engine.is_active());
        engine.pause();
        assert!(engine.is_paused());
        engine.resume();
        assert!(!engine.is_paused());
        engine.stop();
    }

    #[test]
    fn builtin_lulu_pastel_wallpaper_loops_seamlessly_with_poster_fallback() {
        let lulu_path = Path::new(furryties_theme::LULU_PASTEL_WALLPAPER_PATH);
        let default_path = Path::new(furryties_theme::DEFAULT_WALLPAPER_PATH);

        assert!(is_video_wallpaper(lulu_path));
        assert!(is_builtin_video_wallpaper(lulu_path));
        assert!(is_builtin_video_wallpaper(default_path));
        assert!(builtin_video_wallpapers()
            .iter()
            .any(|b| b.id == "furryties-03" && b.duration_secs == 24));
        assert_eq!(
            expected_video_poster_path(lulu_path),
            Some(PathBuf::from(furryties_theme::LULU_PASTEL_POSTER_PATH))
        );

        let args = build_ffmpeg_stream_args(lulu_path, 1920, 1080, 30);
        assert!(args.windows(2).any(|w| w == ["-stream_loop", "-1"]));
        assert!(args.contains(&"-re".to_string()));
        assert!(args.contains(&"-an".to_string()));
        assert!(args.windows(2).any(|w| w == ["-r", "30"]));
        assert!(args.windows(2).any(|w| w == ["-pix_fmt", "rgba"]));
        assert_eq!(args.last().map(String::as_str), Some("pipe:1"));

        let dir = std::env::temp_dir().join(format!(
            "furryties-compositor-lulu-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let tmp_video = dir.join("furryties-03.mp4");
        let tmp_poster = dir.join("furryties-03-poster.png");
        std::fs::write(&tmp_video, b"stub-mp4").expect("write stub mp4");
        std::fs::write(&tmp_poster, b"stub-png").expect("write stub png");

        assert_eq!(
            resolve_video_poster_fallback(&tmp_video).as_deref(),
            Some(tmp_poster.as_path())
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
