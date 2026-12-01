//! Live video wallpaper studio & importer for `furryties-settings`.
//!
//! Scans `/usr/share/backgrounds/furryties` and `~/Videos` for static images and
//! looping video wallpapers (`.mp4`, `.webm`, `.mkv`, `.mov`), parses `ffprobe`
//! metadata (resolution, FPS, duration, codec), pairs videos with `*-poster.png`
//! sidecar thumbnails (`LIVE` badge), generates poster frames via `ffmpeg`, and
//! dispatches `Request::SetWallpaper` + Matugen HCT `Request::ApplyTheme` commands.

use anyhow::{Context, Result};
use furryties_ipc::protocol::Request;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Media type managed by [`WallpaperStudio`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WallpaperMediaKind {
    StaticImage,
    LiveVideo,
}

/// Decoded video stream metadata parsed from `ffprobe -print_format json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VideoProbeMetadata {
    pub width: u32,
    pub height: u32,
    pub fps: f32,
    pub duration_secs: f32,
    pub codec: String,
}

/// One gallery tile displayed in the Wallpaper Studio UI.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StudioWallpaperItem {
    pub id: String,
    pub display_name: String,
    pub path: PathBuf,
    pub kind: WallpaperMediaKind,
    pub live_badge: bool,
    pub poster_path: Option<PathBuf>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub video_meta: Option<VideoProbeMetadata>,
    #[serde(default)]
    pub seed_hex: Option<String>,
    pub active: bool,
}

/// Returns the curated built-in live wallpapers shipped with FurrytiesOS (`default.mp4`
/// and `"Furryties Lulu Pastel"` / `furryties-03.mp4` with pastel `#E8A2B8` HCT preset).
pub fn builtin_live_wallpaper_items(active_path: Option<&Path>) -> Vec<StudioWallpaperItem> {
    furryties_theme::BUILTIN_LIVE_WALLPAPERS
        .iter()
        .map(|entry| {
            let path = PathBuf::from(entry.path);
            let poster = furryties_theme::resolve_builtin_poster_fallback(&path)
                .unwrap_or_else(|| PathBuf::from(entry.poster_path));
            let dims = image::image_dimensions(&poster).ok();
            let active = active_path.is_some_and(|a| {
                a == path.as_path()
                    || a.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.eq_ignore_ascii_case(entry.file_name))
            });
            StudioWallpaperItem {
                id: entry.id.to_string(),
                display_name: entry.display_name.to_string(),
                path,
                kind: WallpaperMediaKind::LiveVideo,
                live_badge: true,
                poster_path: Some(poster),
                width: dims.map(|(w, _)| w),
                height: dims.map(|(_, h)| h),
                video_meta: None,
                seed_hex: entry.seed_hex.map(str::to_string),
                active,
            }
        })
        .collect()
}

/// Stateful live wallpaper studio browser, metadata prober, and importer.
#[derive(Debug, Clone, Default)]
pub struct WallpaperStudio {
    pub scan_dirs: Vec<PathBuf>,
    pub items: Vec<StudioWallpaperItem>,
    pub active_path: Option<PathBuf>,
    pub filter_live_only: bool,
}

impl WallpaperStudio {
    /// Initializes the studio with FurrytiesOS default search roots (`/usr/share/backgrounds/furryties`
    /// and `~/Videos`).
    pub fn with_default_dirs(active_path: Option<PathBuf>) -> Self {
        let mut dirs = vec![PathBuf::from("/usr/share/backgrounds/furryties")];
        if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
            dirs.push(home.join("Videos"));
            dirs.push(home.join("Pictures").join("Wallpapers"));
        }
        Self {
            scan_dirs: dirs,
            items: Vec::new(),
            active_path,
            filter_live_only: false,
        }
    }

    /// Scans all configured directories and populates `self.items` with deduplicated image & video wallpapers.
    pub fn refresh(&mut self) -> usize {
        self.items = scan_wallpaper_directories(&self.scan_dirs, self.active_path.as_deref());
        self.items.len()
    }

    /// Returns items honoring the optional `filter_live_only` toggle.
    pub fn visible_items(&self) -> Vec<&StudioWallpaperItem> {
        self.items
            .iter()
            .filter(|i| !self.filter_live_only || i.live_badge)
            .collect()
    }

    /// Selects a wallpaper, extracts a harmonized Matugen HCT theme seed when `sync_matugen`
    /// is enabled, and returns the IPC requests to dispatch to `furrytiesd` / `furryties-compositor`.
    pub fn select_and_build_requests(
        &mut self,
        path: impl AsRef<Path>,
        dark_mode: bool,
        sync_matugen: bool,
    ) -> Result<(Request, Option<Request>)> {
        let wp = path.as_ref().to_path_buf();
        if !wp.is_file() {
            anyhow::bail!("wallpaper file not found: {}", wp.display());
        }
        self.active_path = Some(wp.clone());
        for item in &mut self.items {
            item.active = item.path == wp;
        }

        let theme_req = if sync_matugen {
            let seed_hex = furryties_theme::preset_seed_for_wallpaper(&wp)
                .map(str::to_string)
                .or_else(|| {
                    furryties_theme::theme_from_wallpaper(&wp, dark_mode)
                        .ok()
                        .map(|t| t.seed_hex)
                });
            Some(Request::ApplyTheme {
                wallpaper: Some(wp.clone()),
                seed_hex,
                dark_mode,
            })
        } else {
            None
        };

        Ok((Request::SetWallpaper(wp), theme_req))
    }

    /// Imports an external video or image file into `dest_dir`, generating a poster frame for videos.
    pub fn import_media(&mut self, source: &Path, dest_dir: &Path) -> Result<StudioWallpaperItem> {
        if !source.is_file() {
            anyhow::bail!("source media does not exist: {}", source.display());
        }
        let is_video = furryties_theme::is_video_wallpaper_ext(source);
        let is_img = is_supported_image_ext(source);
        if !is_video && !is_img {
            anyhow::bail!("unsupported wallpaper format: {}", source.display());
        }

        std::fs::create_dir_all(dest_dir)
            .with_context(|| format!("failed to create {}", dest_dir.display()))?;
        let fname = source
            .file_name()
            .ok_or_else(|| anyhow::anyhow!("missing file name on {}", source.display()))?;
        let dest = dest_dir.join(fname);
        if source != dest {
            std::fs::copy(source, &dest).with_context(|| {
                format!("failed to copy {} -> {}", source.display(), dest.display())
            })?;
        }

        if is_video {
            let poster = derive_poster_sidecar_path(&dest);
            let _ = generate_poster_thumbnail(&dest, &poster);
        }

        let item = build_studio_item(&dest, self.active_path.as_deref());
        if !self.items.iter().any(|i| i.path == item.path) {
            self.items.push(item.clone());
        }
        Ok(item)
    }
}

/// Scans `dirs` for image and live video wallpapers, pairing videos with poster sidecars.
pub fn scan_wallpaper_directories(
    dirs: &[PathBuf],
    active_path: Option<&Path>,
) -> Vec<StudioWallpaperItem> {
    let mut seen = HashSet::new();
    let mut items = Vec::new();

    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        let mut paths: Vec<PathBuf> = entries
            .filter_map(|e| e.ok().map(|de| de.path()))
            .filter(|p| p.is_file())
            .collect();
        paths.sort();

        for path in paths {
            if is_poster_sidecar_file(&path) {
                continue;
            }
            if !furryties_theme::is_video_wallpaper_ext(&path) && !is_supported_image_ext(&path) {
                continue;
            }
            let canonical = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
            if !seen.insert(canonical) {
                continue;
            }
            items.push(build_studio_item(&path, active_path));
        }
    }

    items.sort_by(|a, b| {
        b.active
            .cmp(&a.active)
            .then_with(|| b.live_badge.cmp(&a.live_badge))
            .then_with(|| a.display_name.cmp(&b.display_name))
    });
    items
}

fn build_studio_item(path: &Path, active_path: Option<&Path>) -> StudioWallpaperItem {
    let is_video = furryties_theme::is_video_wallpaper_ext(path);
    let builtin = furryties_theme::builtin_live_wallpaper_for_path(path);
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("wallpaper");
    let display_name = builtin
        .map(|b| b.display_name.to_string())
        .unwrap_or_else(|| humanize_stem(stem));
    let seed_hex = builtin.and_then(|b| b.seed_hex).map(str::to_string);
    let active = active_path.is_some_and(|a| a == path);

    if is_video {
        let sidecar = derive_poster_sidecar_path(path);
        let poster_path = if sidecar.is_file() {
            Some(sidecar)
        } else {
            furryties_theme::resolve_builtin_poster_fallback(path)
        };
        let video_meta = probe_video_metadata(path).ok();
        let (width, height) = match &video_meta {
            Some(m) => (Some(m.width), Some(m.height)),
            None => poster_path
                .as_deref()
                .and_then(|p| image::image_dimensions(p).ok())
                .map(|(w, h)| (Some(w), Some(h)))
                .unwrap_or((None, None)),
        };
        StudioWallpaperItem {
            id: stem.to_string(),
            display_name,
            path: path.to_path_buf(),
            kind: WallpaperMediaKind::LiveVideo,
            live_badge: true,
            poster_path,
            width,
            height,
            video_meta,
            seed_hex,
            active,
        }
    } else {
        let dims = image::image_dimensions(path).ok();
        StudioWallpaperItem {
            id: stem.to_string(),
            display_name,
            path: path.to_path_buf(),
            kind: WallpaperMediaKind::StaticImage,
            live_badge: false,
            poster_path: Some(path.to_path_buf()),
            width: dims.map(|(w, _)| w),
            height: dims.map(|(_, h)| h),
            video_meta: None,
            seed_hex,
            active,
        }
    }
}

/// Derives the `*-poster.png` thumbnail path for a video wallpaper.
pub fn derive_poster_sidecar_path(video_path: &Path) -> PathBuf {
    let stem = video_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("video");
    video_path.with_file_name(format!("{stem}-poster.png"))
}

fn is_poster_sidecar_file(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|name| name.ends_with("-poster.png") || name.ends_with("-poster.jpg"))
}

fn is_supported_image_ext(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .is_some_and(|ext| matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp"))
}

fn humanize_stem(stem: &str) -> String {
    stem.split(['-', '_'])
        .filter(|s| !s.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Parses `ffprobe -v quiet -print_format json -show_streams -show_format` JSON output.
pub fn parse_ffprobe_json(raw: &str) -> Result<VideoProbeMetadata> {
    let root: Value = serde_json::from_str(raw).context("invalid ffprobe JSON")?;
    let stream = root
        .get("streams")
        .and_then(Value::as_array)
        .and_then(|arr| {
            arr.iter()
                .find(|s| s.get("codec_type").and_then(Value::as_str) == Some("video"))
        })
        .ok_or_else(|| anyhow::anyhow!("ffprobe output contained no video stream"))?;

    let width = stream
        .get("width")
        .and_then(Value::as_u64)
        .ok_or_else(|| anyhow::anyhow!("missing video width"))? as u32;
    let height = stream
        .get("height")
        .and_then(Value::as_u64)
        .ok_or_else(|| anyhow::anyhow!("missing video height"))? as u32;
    let codec = stream
        .get("codec_name")
        .and_then(Value::as_str)
        .unwrap_or("unknown")
        .to_string();

    let fps = stream
        .get("avg_frame_rate")
        .or_else(|| stream.get("r_frame_rate"))
        .and_then(Value::as_str)
        .and_then(parse_fraction_fps)
        .unwrap_or(24.0);

    let duration_secs = stream
        .get("duration")
        .or_else(|| root.get("format").and_then(|f| f.get("duration")))
        .and_then(|v| {
            v.as_str()
                .and_then(|s| s.parse::<f32>().ok())
                .or_else(|| v.as_f64().map(|f| f as f32))
        })
        .unwrap_or(0.0)
        .max(0.0);

    Ok(VideoProbeMetadata {
        width,
        height,
        fps,
        duration_secs,
        codec,
    })
}

fn parse_fraction_fps(raw: &str) -> Option<f32> {
    if let Some((num, den)) = raw.split_once('/') {
        let n: f32 = num.trim().parse().ok()?;
        let d: f32 = den.trim().parse().ok()?;
        if d > 0.0 && n > 0.0 {
            return Some(n / d);
        }
        return None;
    }
    raw.trim().parse::<f32>().ok().filter(|v| *v > 0.0)
}

/// Runs `ffprobe` on `video_path` to extract stream resolution, FPS, codec, and duration.
pub fn probe_video_metadata(video_path: &Path) -> Result<VideoProbeMetadata> {
    let out = std::process::Command::new("ffprobe")
        .args([
            "-v",
            "quiet",
            "-print_format",
            "json",
            "-show_streams",
            "-show_format",
        ])
        .arg(video_path)
        .output()
        .context("failed to execute ffprobe")?;
    if !out.status.success() {
        anyhow::bail!("ffprobe failed for {}", video_path.display());
    }
    let text = String::from_utf8(out.stdout).context("ffprobe returned non-UTF-8 output")?;
    parse_ffprobe_json(&text)
}

/// Extracts frame 0 of `video_path` into a `poster_path` PNG thumbnail using `ffmpeg`.
pub fn generate_poster_thumbnail(video_path: &Path, poster_path: &Path) -> Result<()> {
    let status = std::process::Command::new("ffmpeg")
        .args(["-y", "-loglevel", "error", "-i"])
        .arg(video_path)
        .args(["-frames:v", "1", "-vf", "scale=640:-2"])
        .arg(poster_path)
        .status()
        .context("failed to spawn ffmpeg for poster thumbnail")?;
    if !status.success() {
        anyhow::bail!("ffmpeg poster extraction failed with {status}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ffprobe_metadata_with_fractional_fps() {
        let sample = r#"{
          "streams": [
            { "codec_type": "audio", "codec_name": "aac" },
            {
              "codec_type": "video",
              "codec_name": "h264",
              "width": 1920,
              "height": 1080,
              "avg_frame_rate": "30000/1001",
              "duration": "14.50"
            }
          ],
          "format": { "duration": "14.50" }
        }"#;
        let meta = parse_ffprobe_json(sample).unwrap();
        assert_eq!((meta.width, meta.height), (1920, 1080));
        assert_eq!(meta.codec, "h264");
        assert!((meta.fps - 29.97).abs() < 0.05);
        assert!((meta.duration_secs - 14.5).abs() < 0.01);
    }

    #[test]
    fn scans_videos_with_live_badges_and_hides_poster_sidecars() {
        let dir = std::env::temp_dir().join(format!(
            "furryties-wallpaper-studio-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let video = dir.join("neon_rain.mp4");
        let poster = dir.join("neon_rain-poster.png");
        let static_img = dir.join("alpine_lake.png");

        std::fs::write(&video, b"fake-mp4-placeholder").unwrap();
        image::RgbaImage::from_pixel(16, 9, image::Rgba([40, 80, 160, 255]))
            .save(&poster)
            .unwrap();
        image::RgbaImage::from_pixel(32, 18, image::Rgba([10, 20, 30, 255]))
            .save(&static_img)
            .unwrap();

        let mut studio = WallpaperStudio {
            scan_dirs: vec![dir.clone()],
            items: Vec::new(),
            active_path: Some(video.clone()),
            filter_live_only: false,
        };
        assert_eq!(studio.refresh(), 2);
        assert_eq!(studio.items[0].kind, WallpaperMediaKind::LiveVideo);
        assert!(studio.items[0].live_badge);
        assert_eq!(studio.items[0].poster_path.as_deref(), Some(poster.as_path()));
        assert!(studio.items[0].active);

        studio.filter_live_only = true;
        assert_eq!(studio.visible_items().len(), 1);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn registers_lulu_pastel_live_wallpaper_with_poster_and_seed_preset() {
        let builtins = builtin_live_wallpaper_items(Some(Path::new(
            furryties_theme::LULU_PASTEL_WALLPAPER_PATH,
        )));
        let lulu_builtin = builtins
            .iter()
            .find(|item| item.id == "furryties-03")
            .expect("Furryties Lulu Pastel registered as built-in live wallpaper");
        assert_eq!(lulu_builtin.display_name, "Furryties Lulu Pastel");
        assert_eq!(lulu_builtin.kind, WallpaperMediaKind::LiveVideo);
        assert!(lulu_builtin.live_badge);
        assert!(lulu_builtin.active);
        assert_eq!(lulu_builtin.seed_hex.as_deref(), Some("#E8A2B8"));
        assert!(lulu_builtin
            .poster_path
            .as_deref()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .is_some_and(|n| n == "furryties-03-poster.png"));

        let dir = std::env::temp_dir().join(format!(
            "furryties-lulu-studio-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let video = dir.join("furryties-03.mp4");
        let poster = dir.join("furryties-03-poster.png");
        std::fs::write(&video, b"lulu-mp4-placeholder").unwrap();
        image::RgbaImage::from_pixel(16, 9, image::Rgba([0xE8, 0xA2, 0xB8, 0xFF]))
            .save(&poster)
            .unwrap();

        let mut studio = WallpaperStudio {
            scan_dirs: vec![dir.clone()],
            items: Vec::new(),
            active_path: None,
            filter_live_only: false,
        };
        assert_eq!(studio.refresh(), 1);
        let item = &studio.items[0];
        assert_eq!(item.display_name, "Furryties Lulu Pastel");
        assert_eq!(item.kind, WallpaperMediaKind::LiveVideo);
        assert!(item.live_badge);
        assert_eq!(item.poster_path.as_deref(), Some(poster.as_path()));
        assert_eq!(item.seed_hex.as_deref(), Some("#E8A2B8"));

        let (wp_req, theme_req) = studio
            .select_and_build_requests(&video, true, true)
            .expect("select lulu wallpaper");
        assert_eq!(wp_req, Request::SetWallpaper(video.clone()));
        assert_eq!(
            theme_req,
            Some(Request::ApplyTheme {
                wallpaper: Some(video),
                seed_hex: Some("#E8A2B8".to_string()),
                dark_mode: true,
            })
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
