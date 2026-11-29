//! Wallpaper color quantization pipeline:
//! 1. Downsampled sRGB pixel collection with alpha filtering.
//! 2. Xiaolin Wu 3D RGB variance-minimizing box quantization (`wu`).
//! 3. Weighted CIE Lab K-Means (`QuantizerWsmeans`) cluster refinement (`kmeans`).
//! 4. 360-degree hue-excitement histogram and diverse top-N seed scoring (`scorer`).

pub mod kmeans;
pub mod scorer;
pub mod wu;

use crate::color::Srgb;
use crate::Result;
use image::DynamicImage;
use std::collections::HashMap;
use std::path::Path;

pub use kmeans::{QuantizerWsmeans, WeightedCluster};
pub use scorer::{ScoreConfig, ScoredSeed, SeedScorer};
pub use wu::{QuantizerWu, WuBox};

/// Fallback FurrytiesOS royal indigo seed when an image is entirely transparent or achromatic.
pub const FALLBACK_SEED: Srgb = Srgb::new(0x67, 0x50, 0xA4);

/// Maximum working dimension for fast wallpaper quantization (128x128 = 16,384 px).
pub const MAX_QUANTIZE_DIM: u32 = 128;

/// Full quantization result containing both the refined palette histogram and ranked seed candidates.
#[derive(Debug, Clone)]
pub struct QuantizeReport {
    /// Refined `(Srgb, pixel_weight)` clusters sorted by weight descending.
    pub clusters: Vec<WeightedCluster>,
    /// Ranked seed candidates (typically up to 4 diverse accent seeds).
    pub ranked_seeds: Vec<ScoredSeed>,
    /// Primary chosen seed color (always populated; falls back to [`FALLBACK_SEED`]).
    pub primary_seed: Srgb,
    /// Number of opaque pixels sampled after downsampling.
    pub sampled_pixels: usize,
}

/// Samples an image down to at most `128x128` and builds a deduplicated `(Srgb, count)` histogram.
pub fn sample_image_histogram(img: &DynamicImage) -> (HashMap<Srgb, u32>, usize) {
    let resized = if img.width() > MAX_QUANTIZE_DIM || img.height() > MAX_QUANTIZE_DIM {
        img.thumbnail(MAX_QUANTIZE_DIM, MAX_QUANTIZE_DIM)
    } else {
        img.clone()
    };
    let rgba = resized.to_rgba8();
    let mut counts: HashMap<Srgb, u32> = HashMap::with_capacity(2048);
    let mut total = 0usize;

    for px in rgba.pixels() {
        // Ignore largely transparent pixels.
        if px[3] < 128 {
            continue;
        }
        let color = Srgb::new(px[0], px[1], px[2]);
        *counts.entry(color).or_insert(0) += 1;
        total += 1;
    }

    (counts, total)
}

/// Executes the complete Wu -> WSMeans -> Hue-Excitement Scorer pipeline on an in-memory image.
pub fn quantize_image(
    img: &DynamicImage,
    max_colors: usize,
    score_cfg: &ScoreConfig,
) -> QuantizeReport {
    let (histogram, sampled_pixels) = sample_image_histogram(img);
    quantize_histogram(&histogram, sampled_pixels, max_colors, score_cfg)
}

/// Executes Wu -> WSMeans -> SeedScorer directly on a pixel color histogram.
pub fn quantize_histogram(
    histogram: &HashMap<Srgb, u32>,
    sampled_pixels: usize,
    max_colors: usize,
    score_cfg: &ScoreConfig,
) -> QuantizeReport {
    if histogram.is_empty() || sampled_pixels == 0 {
        return QuantizeReport {
            clusters: Vec::new(),
            ranked_seeds: Vec::new(),
            primary_seed: FALLBACK_SEED,
            sampled_pixels: 0,
        };
    }

    let k = max_colors.clamp(4, 256);
    let wu_seeds = QuantizerWu::quantize_histogram(histogram, k);
    let refined = QuantizerWsmeans::quantize(histogram, &wu_seeds, k, 12);

    let ranked_seeds = SeedScorer::score(&refined, score_cfg);
    let primary_seed = ranked_seeds
        .first()
        .map(|s| s.color)
        .unwrap_or(FALLBACK_SEED);

    QuantizeReport {
        clusters: refined,
        ranked_seeds,
        primary_seed,
        sampled_pixels,
    }
}

/// Extracts the primary Matugen perceptual seed color from an in-memory [`DynamicImage`].
pub fn extract_seed_from_image(img: &DynamicImage) -> Srgb {
    quantize_image(img, 128, &ScoreConfig::default()).primary_seed
}

/// Extracts up to `desired` perceptually diverse seed colors from an in-memory image.
pub fn extract_top_seeds_from_image(img: &DynamicImage, desired: usize) -> Vec<ScoredSeed> {
    let cfg = ScoreConfig {
        desired_count: desired.clamp(1, 8),
        ..ScoreConfig::default()
    };
    quantize_image(img, 128, &cfg).ranked_seeds
}

/// Loads an image (or representative poster frame for a video wallpaper) from disk
/// and extracts its dominant perceptual seed color.
pub fn extract_seed_from_path(path: &Path) -> Result<Srgb> {
    let effective = if crate::is_video_wallpaper_ext(path) {
        crate::resolve_or_extract_video_poster(path)?
    } else {
        path.to_path_buf()
    };
    let img = image::open(&effective)?;
    Ok(extract_seed_from_image(&img))
}

/// Loads an image (or representative poster frame for a video wallpaper) from disk
/// and returns the full [`QuantizeReport`].
pub fn quantize_path(path: &Path, max_colors: usize) -> Result<QuantizeReport> {
    let effective = if crate::is_video_wallpaper_ext(path) {
        crate::resolve_or_extract_video_poster(path)?
    } else {
        path.to_path_buf()
    };
    let img = image::open(&effective)?;
    Ok(quantize_image(&img, max_colors, &ScoreConfig::default()))
}

/// Runs Wu 3D variance quantization directly over a slice of sRGB pixels.
pub fn quantize_wu(pixels: &[Srgb], max_colors: usize) -> Vec<Srgb> {
    let mut hist: HashMap<Srgb, u32> = HashMap::new();
    for &px in pixels {
        *hist.entry(px).or_insert(0) += 1;
    }
    QuantizerWu::quantize_histogram(&hist, max_colors)
}
