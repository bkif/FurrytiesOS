//! Material / Matugen perceptual seed scorer.
//!
//! Aggregates quantized clusters into a 360-degree CAM16 hue-excitement histogram
//! (`+-15°` sliding angular window), scores candidates by proportion + chroma
//! target alignment, and greedily selects up to `desired_count` (default 4)
//! perceptually diverse accent seeds with minimum angular separation.

use crate::color::{Hct, Srgb};
use crate::quantize::kmeans::WeightedCluster;
use crate::quantize::FALLBACK_SEED;
use serde::{Deserialize, Serialize};

/// Tunable parameters for Matugen / Material seed selection.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScoreConfig {
    /// Target CAM16 chroma for vibrant UI accents (Material default = 48.0).
    pub target_chroma: f64,
    /// Weight multiplier for hue population share (Material default = 70.0).
    pub weight_proportion: f64,
    /// Weight multiplier when chroma exceeds `target_chroma`.
    pub weight_chroma_above: f64,
    /// Weight multiplier when chroma is below `target_chroma`.
    pub weight_chroma_below: f64,
    /// Minimum CAM16 chroma required for a candidate to qualify as chromatic.
    pub cutoff_chroma: f64,
    /// Minimum excited hue proportion (`0.0..=1.0`) to filter tiny noisy specks.
    pub cutoff_excited_proportion: f64,
    /// Maximum number of diverse seed colors to emit (typically 4).
    pub desired_count: usize,
    /// Fallback seed when no chromatic candidates pass the cutoffs.
    pub fallback_seed: Srgb,
}

impl Default for ScoreConfig {
    fn default() -> Self {
        Self {
            target_chroma: 48.0,
            weight_proportion: 70.0,
            weight_chroma_above: 0.3,
            weight_chroma_below: 0.1,
            cutoff_chroma: 5.0,
            cutoff_excited_proportion: 0.01,
            desired_count: 4,
            fallback_seed: FALLBACK_SEED,
        }
    }
}

/// A ranked seed candidate extracted from a wallpaper.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ScoredSeed {
    pub color: Srgb,
    pub hct: Hct,
    pub score: f64,
    pub excited_proportion: f64,
}

/// Hue-excitement seed scorer producing top-N diverse wallpaper accent seeds.
pub struct SeedScorer;

impl SeedScorer {
    /// Scores refined clusters and returns up to `cfg.desired_count` diverse seeds.
    pub fn score(clusters: &[WeightedCluster], cfg: &ScoreConfig) -> Vec<ScoredSeed> {
        if clusters.is_empty() {
            return vec![Self::fallback_entry(cfg.fallback_seed)];
        }

        let mut hue_population = [0.0_f64; 360];
        let mut population_sum = 0.0_f64;
        let mut hct_entries: Vec<(Srgb, Hct, u64)> = Vec::with_capacity(clusters.len());

        for cluster in clusters {
            if cluster.weight == 0 {
                continue;
            }
            let hct = Hct::from_srgb(cluster.color);
            let hue_bin = (hct.hue.floor() as usize) % 360;
            hue_population[hue_bin] += cluster.weight as f64;
            population_sum += cluster.weight as f64;
            hct_entries.push((cluster.color, hct, cluster.weight));
        }

        if population_sum <= 0.0 {
            return vec![Self::fallback_entry(cfg.fallback_seed)];
        }

        // Compute +-15 degree excited hue proportion for each degree 0..360.
        let mut excited_proportions = [0.0_f64; 360];
        for (hue, slot) in excited_proportions.iter_mut().enumerate() {
            let mut sum = 0.0;
            for offset in -14_isize..=15_isize {
                let neighbor = (hue as isize + offset).rem_euclid(360) as usize;
                sum += hue_population[neighbor];
            }
            *slot = sum / population_sum;
        }

        // Score every chromatic candidate passing chroma & excitement cutoffs.
        let mut scored: Vec<ScoredSeed> = Vec::new();
        for (color, hct, _weight) in hct_entries {
            let hue_bin = (hct.hue.round() as usize) % 360;
            let excited = excited_proportions[hue_bin];
            if hct.chroma < cfg.cutoff_chroma || excited <= cfg.cutoff_excited_proportion {
                continue;
            }

            let proportion_score = excited * 100.0 * cfg.weight_proportion;
            let chroma_weight = if hct.chroma < cfg.target_chroma {
                cfg.weight_chroma_below
            } else {
                cfg.weight_chroma_above
            };
            let chroma_score = (hct.chroma - cfg.target_chroma) * chroma_weight;
            // Subtle tone penalty for extreme clipped blacks/whites that carry noisy hues.
            let tone_penalty = if hct.tone < 12.0 || hct.tone > 92.0 {
                -10.0
            } else {
                0.0
            };
            let score = proportion_score + chroma_score + tone_penalty;

            scored.push(ScoredSeed {
                color,
                hct,
                score,
                excited_proportion: excited,
            });
        }

        scored.sort_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        // Greedily pick diverse seeds by relaxing minimum hue separation from 90 deg down to 15 deg.
        let desired = cfg.desired_count.max(1);
        let mut chosen: Vec<ScoredSeed> = Vec::with_capacity(desired);

        for min_hue_diff in (15..=90).rev() {
            chosen.clear();
            for candidate in &scored {
                let too_close = chosen
                    .iter()
                    .any(|existing| hue_distance_deg(candidate.hct.hue, existing.hct.hue) < min_hue_diff as f64);
                if !too_close {
                    chosen.push(*candidate);
                    if chosen.len() >= desired {
                        break;
                    }
                }
            }
            if chosen.len() >= desired {
                break;
            }
        }

        if chosen.is_empty() {
            chosen.push(Self::fallback_entry(cfg.fallback_seed));
        }

        chosen
    }

    fn fallback_entry(seed: Srgb) -> ScoredSeed {
        ScoredSeed {
            color: seed,
            hct: Hct::from_srgb(seed),
            score: 0.0,
            excited_proportion: 0.0,
        }
    }
}

/// Shortest angular distance in degrees `[0.0, 180.0]` between two hues.
#[inline]
pub fn hue_distance_deg(a: f64, b: f64) -> f64 {
    180.0 - ((a - b).abs() - 180.0).abs()
}
