//! Live `ffprobe` video, audio, and subtitle metadata inspector for the
//! `furryties-files` split preview pane.
//!
//! Parses `ffprobe -v quiet -print_format json -show_format -show_streams` into
//! structured container, video (codec/profile/pixel format/HDR/FPS/aspect),
//! audio (codec/channels/sample rate), and subtitle summaries without blocking
//! or panicking when `ffprobe` is absent in minimal VMs.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;

/// Detailed video stream descriptor parsed from `ffprobe`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VideoStreamInfo {
    pub codec_name: String,
    pub profile: Option<String>,
    pub width: u32,
    pub height: u32,
    pub fps: f32,
    pub pix_fmt: Option<String>,
    pub color_primaries: Option<String>,
    pub is_hdr: bool,
    pub bitrate_kbps: Option<u32>,
}

impl VideoStreamInfo {
    /// Returns a human-readable reduced aspect ratio such as `"16:9"` or `"21:9"`.
    pub fn aspect_ratio_label(&self) -> String {
        if self.width == 0 || self.height == 0 {
            return "unknown".into();
        }
        let g = gcd(self.width, self.height);
        format!("{}:{}", self.width / g, self.height / g)
    }
}

/// Detailed audio stream descriptor parsed from `ffprobe`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioStreamInfo {
    pub codec_name: String,
    pub channels: u32,
    pub channel_layout: Option<String>,
    pub sample_rate_hz: Option<u32>,
    pub language: Option<String>,
}

/// Complete media file preview summary rendered in the split preview pane.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MediaPreviewMetadata {
    pub format_name: String,
    pub duration_secs: f64,
    pub file_size_bytes: u64,
    pub overall_bitrate_kbps: Option<u32>,
    pub video: Option<VideoStreamInfo>,
    pub audio_streams: Vec<AudioStreamInfo>,
    pub subtitle_languages: Vec<String>,
}

impl MediaPreviewMetadata {
    /// Formats structured key-value lines for the Liquid Glass preview sidebar.
    pub fn format_preview_lines(&self) -> Vec<(String, String)> {
        let mut rows = Vec::new();
        rows.push(("Container".into(), self.format_name.clone()));
        rows.push(("Duration".into(), format_duration(self.duration_secs)));
        rows.push((
            "File Size".into(),
            format!("{:.2} MiB", self.file_size_bytes as f64 / (1024.0 * 1024.0)),
        ));
        if let Some(br) = self.overall_bitrate_kbps {
            rows.push(("Bitrate".into(), format!("{br} kb/s")));
        }
        if let Some(ref v) = self.video {
            let hdr_tag = if v.is_hdr { " HDR" } else { "" };
            rows.push((
                "Video".into(),
                format!(
                    "{}x{} ({}) @ {:.2} fps{}",
                    v.width,
                    v.height,
                    v.aspect_ratio_label(),
                    v.fps,
                    hdr_tag
                ),
            ));
            let codec_detail = match (&v.profile, &v.pix_fmt) {
                (Some(p), Some(pf)) => format!("{} ({p}, {pf})", v.codec_name),
                (Some(p), None) => format!("{} ({p})", v.codec_name),
                (None, Some(pf)) => format!("{} ({pf})", v.codec_name),
                (None, None) => v.codec_name.clone(),
            };
            rows.push(("Codec".into(), codec_detail));
        }
        for (idx, a) in self.audio_streams.iter().enumerate() {
            let sr = a
                .sample_rate_hz
                .map(|hz| format!("{:.1} kHz", hz as f32 / 1000.0))
                .unwrap_or_else(|| "? kHz".into());
            let layout = a
                .channel_layout
                .clone()
                .unwrap_or_else(|| format!("{}ch", a.channels));
            rows.push((
                format!("Audio #{}", idx + 1),
                format!("{} • {} • {}", a.codec_name, layout, sr),
            ));
        }
        if !self.subtitle_languages.is_empty() {
            rows.push(("Subtitles".into(), self.subtitle_languages.join(", ")));
        }
        rows
    }
}

/// Returns `true` if `path` has a recognized video or audio container extension.
pub fn is_media_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .is_some_and(|ext| {
            matches!(
                ext.as_str(),
                "mp4" | "mkv" | "webm" | "mov" | "avi" | "m4v" | "flac" | "mp3" | "ogg" | "opus" | "wav"
            )
        })
}

/// Executes `ffprobe` on `path` and parses full stream & container metadata.
pub fn probe_media_file(path: &Path) -> Result<MediaPreviewMetadata> {
    let out = std::process::Command::new("ffprobe")
        .args([
            "-v",
            "quiet",
            "-print_format",
            "json",
            "-show_format",
            "-show_streams",
        ])
        .arg(path)
        .output()
        .context("failed to execute `ffprobe` (is ffmpeg installed?)")?;
    if !out.status.success() {
        anyhow::bail!("ffprobe exited with status {} for {}", out.status, path.display());
    }
    let text = String::from_utf8(out.stdout).context("ffprobe returned non-UTF-8 output")?;
    parse_ffprobe_media_json(&text)
}

/// Parses raw `ffprobe` JSON output into [`MediaPreviewMetadata`].
pub fn parse_ffprobe_media_json(raw: &str) -> Result<MediaPreviewMetadata> {
    let root: Value = serde_json::from_str(raw).context("invalid ffprobe JSON payload")?;
    let fmt = root
        .get("format")
        .and_then(Value::as_object)
        .ok_or_else(|| anyhow::anyhow!("ffprobe JSON missing `format` object"))?;

    let format_name = fmt
        .get("format_long_name")
        .or_else(|| fmt.get("format_name"))
        .and_then(Value::as_str)
        .unwrap_or("unknown")
        .to_string();
    let duration_secs = parse_json_f64(fmt.get("duration")).unwrap_or(0.0).max(0.0);
    let file_size_bytes = parse_json_u64(fmt.get("size")).unwrap_or(0);
    let overall_bitrate_kbps = parse_json_u64(fmt.get("bit_rate")).map(|b| (b / 1000) as u32);

    let mut video: Option<VideoStreamInfo> = None;
    let mut audio_streams = Vec::new();
    let mut subtitle_languages = Vec::new();

    if let Some(streams) = root.get("streams").and_then(Value::as_array) {
        for s in streams {
            let kind = s.get("codec_type").and_then(Value::as_str).unwrap_or("");
            match kind {
                "video" if video.is_none() => {
                    let codec_name = s
                        .get("codec_name")
                        .and_then(Value::as_str)
                        .unwrap_or("unknown")
                        .to_string();
                    let width = s.get("width").and_then(Value::as_u64).unwrap_or(0) as u32;
                    let height = s.get("height").and_then(Value::as_u64).unwrap_or(0) as u32;
                    let fps = s
                        .get("avg_frame_rate")
                        .or_else(|| s.get("r_frame_rate"))
                        .and_then(Value::as_str)
                        .and_then(parse_fps_ratio)
                        .unwrap_or(0.0);
                    let profile = s
                        .get("profile")
                        .and_then(Value::as_str)
                        .map(ToString::to_string);
                    let pix_fmt = s
                        .get("pix_fmt")
                        .and_then(Value::as_str)
                        .map(ToString::to_string);
                    let color_primaries = s
                        .get("color_primaries")
                        .and_then(Value::as_str)
                        .map(ToString::to_string);
                    let color_transfer = s
                        .get("color_transfer")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let is_hdr = matches!(color_transfer, "smpte2084" | "arib-std-b67")
                        || color_primaries.as_deref() == Some("bt2020");
                    let bitrate_kbps =
                        parse_json_u64(s.get("bit_rate")).map(|b| (b / 1000) as u32);
                    video = Some(VideoStreamInfo {
                        codec_name,
                        profile,
                        width,
                        height,
                        fps,
                        pix_fmt,
                        color_primaries,
                        is_hdr,
                        bitrate_kbps,
                    });
                }
                "audio" => {
                    let codec_name = s
                        .get("codec_name")
                        .and_then(Value::as_str)
                        .unwrap_or("unknown")
                        .to_string();
                    let channels = s.get("channels").and_then(Value::as_u64).unwrap_or(2) as u32;
                    let channel_layout = s
                        .get("channel_layout")
                        .and_then(Value::as_str)
                        .map(ToString::to_string);
                    let sample_rate_hz =
                        parse_json_u64(s.get("sample_rate")).map(|v| v as u32);
                    let language = s
                        .get("tags")
                        .and_then(|t| t.get("language"))
                        .and_then(Value::as_str)
                        .map(ToString::to_string);
                    audio_streams.push(AudioStreamInfo {
                        codec_name,
                        channels,
                        channel_layout,
                        sample_rate_hz,
                        language,
                    });
                }
                "subtitle" => {
                    let lang = s
                        .get("tags")
                        .and_then(|t| t.get("language"))
                        .and_then(Value::as_str)
                        .unwrap_or("und")
                        .to_string();
                    subtitle_languages.push(lang);
                }
                _ => {}
            }
        }
    }

    Ok(MediaPreviewMetadata {
        format_name,
        duration_secs,
        file_size_bytes,
        overall_bitrate_kbps,
        video,
        audio_streams,
        subtitle_languages,
    })
}

fn parse_fps_ratio(raw: &str) -> Option<f32> {
    if let Some((n, d)) = raw.split_once('/') {
        let num: f32 = n.trim().parse().ok()?;
        let den: f32 = d.trim().parse().ok()?;
        if den > 0.0 && num > 0.0 {
            return Some(num / den);
        }
        return None;
    }
    raw.trim().parse::<f32>().ok().filter(|v| *v > 0.0)
}

fn parse_json_f64(v: Option<&Value>) -> Option<f64> {
    let val = v?;
    val.as_f64()
        .or_else(|| val.as_str().and_then(|s| s.parse::<f64>().ok()))
}

fn parse_json_u64(v: Option<&Value>) -> Option<u64> {
    let val = v?;
    val.as_u64()
        .or_else(|| val.as_str().and_then(|s| s.parse::<u64>().ok()))
}

fn gcd(mut a: u32, mut b: u32) -> u32 {
    while b != 0 {
        let r = a % b;
        a = b;
        b = r;
    }
    a.max(1)
}

fn format_duration(secs: f64) -> String {
    let total = secs.max(0.0).round() as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{h:02}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hdr_video_audio_and_subtitles_from_ffprobe_json() {
        let json = r#"{
          "streams": [
            {
              "codec_type": "video",
              "codec_name": "hevc",
              "profile": "Main 10",
              "width": 3840,
              "height": 2160,
              "pix_fmt": "yuv420p10le",
              "color_primaries": "bt2020",
              "color_transfer": "smpte2084",
              "avg_frame_rate": "60000/1001",
              "bit_rate": "18500000"
            },
            {
              "codec_type": "audio",
              "codec_name": "opus",
              "channels": 2,
              "channel_layout": "stereo",
              "sample_rate": "48000",
              "tags": { "language": "fra" }
            },
            {
              "codec_type": "subtitle",
              "tags": { "language": "eng" }
            }
          ],
          "format": {
            "format_long_name": "Matroska / WebM",
            "duration": "125.4",
            "size": "10485760",
            "bit_rate": "19200000"
          }
        }"#;

        let meta = parse_ffprobe_media_json(json).unwrap();
        let vid = meta.video.as_ref().unwrap();
        assert_eq!(vid.aspect_ratio_label(), "16:9");
        assert!(vid.is_hdr);
        assert!((vid.fps - 59.94).abs() < 0.05);
        assert_eq!(meta.audio_streams.len(), 1);
        assert_eq!(meta.subtitle_languages, vec!["eng"]);

        let lines = meta.format_preview_lines();
        assert!(lines.iter().any(|(k, v)| k == "Video" && v.contains("HDR")));
        assert!(lines.iter().any(|(k, v)| k == "Duration" && v == "02:05"));
    }
}
