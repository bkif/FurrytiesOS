//! Weighted Squared-Distance K-Means (`QuantizerWsmeans`) in CIE L*a*b* space.
//!
//! Refines initial centroids (typically seeded from [`super::wu::QuantizerWu`])
//! over deduplicated pixel populations using triangle-inequality accelerated
//! nearest-centroid lookup so perceptual color distances are minimized.

use crate::color::{Lab, Srgb};
use std::collections::HashMap;

/// A refined palette color paired with its total weighted pixel population.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WeightedCluster {
    pub color: Srgb,
    pub weight: u64,
}

/// Weighted CIE L*a*b* K-Means quantizer (`QuantizerWsmeans`).
pub struct QuantizerWsmeans;

impl QuantizerWsmeans {
    /// Refines `starting_clusters` against `histogram` in perceptual CIE Lab space.
    pub fn quantize(
        histogram: &HashMap<Srgb, u32>,
        starting_clusters: &[Srgb],
        max_colors: usize,
        max_iterations: usize,
    ) -> Vec<WeightedCluster> {
        if histogram.is_empty() || max_colors == 0 {
            return Vec::new();
        }

        let points: Vec<(Lab, u32)> = histogram
            .iter()
            .filter(|(_, &w)| w > 0)
            .map(|(&c, &w)| (Lab::from_srgb(c), w))
            .collect();

        if points.is_empty() {
            return Vec::new();
        }

        let k = max_colors.min(points.len()).max(1);
        let mut clusters: Vec<Lab> = starting_clusters
            .iter()
            .take(k)
            .map(|&c| Lab::from_srgb(c))
            .collect();

        // Deterministic farthest-point seeding (K-Means++ deterministic variant) if Wu returned fewer than k.
        if clusters.is_empty() {
            let heaviest = points
                .iter()
                .max_by_key(|(_, w)| *w)
                .map(|(lab, _)| *lab)
                .unwrap();
            clusters.push(heaviest);
        }
        while clusters.len() < k {
            let mut farthest_idx = 0usize;
            let mut farthest_score = -1.0_f64;
            for (idx, (pt, w)) in points.iter().enumerate() {
                let mut min_d = f64::MAX;
                for c in &clusters {
                    let d = lab_dist_sq(*pt, *c);
                    if d < min_d {
                        min_d = d;
                    }
                }
                let score = min_d * (*w as f64).sqrt();
                if score > farthest_score {
                    farthest_score = score;
                    farthest_idx = idx;
                }
            }
            if farthest_score <= 1e-6 {
                break;
            }
            clusters.push(points[farthest_idx].0);
        }

        let cluster_count = clusters.len();
        let mut assignments = vec![0usize; points.len()];
        let mut distance_matrix = vec![vec![0.0_f64; cluster_count]; cluster_count];
        let mut sorted_neighbors: Vec<Vec<(usize, f64)>> =
            vec![Vec::with_capacity(cluster_count); cluster_count];

        for iter in 0..max_iterations.max(1) {
            // Pairwise cluster distances for triangle-inequality pruning.
            for i in 0..cluster_count {
                distance_matrix[i][i] = 0.0;
                for j in (i + 1)..cluster_count {
                    let d = lab_dist_sq(clusters[i], clusters[j]);
                    distance_matrix[i][j] = d;
                    distance_matrix[j][i] = d;
                }
            }
            for i in 0..cluster_count {
                sorted_neighbors[i].clear();
                for j in 0..cluster_count {
                    sorted_neighbors[i].push((j, distance_matrix[i][j]));
                }
                sorted_neighbors[i]
                    .sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
            }

            let mut moved = 0usize;
            for (pi, (pt, _)) in points.iter().enumerate() {
                let prev_cluster = assignments[pi];
                let mut best_cluster = prev_cluster;
                let mut best_dist = lab_dist_sq(*pt, clusters[prev_cluster]);

                if iter == 0 {
                    for (ci, c) in clusters.iter().enumerate() {
                        let d = lab_dist_sq(*pt, *c);
                        if d < best_dist {
                            best_dist = d;
                            best_cluster = ci;
                        }
                    }
                } else {
                    // Triangle inequality: if dist(prev, candidate) >= 4 * dist(pt, prev),
                    // candidate cannot be closer than prev (using squared distances).
                    let prune_threshold = 4.0 * best_dist;
                    for &(ci, inter_dist) in &sorted_neighbors[prev_cluster] {
                        if inter_dist >= prune_threshold {
                            break;
                        }
                        let d = lab_dist_sq(*pt, clusters[ci]);
                        if d < best_dist {
                            best_dist = d;
                            best_cluster = ci;
                        }
                    }
                }

                if best_cluster != prev_cluster {
                    assignments[pi] = best_cluster;
                    moved += 1;
                }
            }

            if iter > 0 && moved == 0 {
                break;
            }

            // Recompute weighted Lab centroids.
            let mut sum_l = vec![0.0_f64; cluster_count];
            let mut sum_a = vec![0.0_f64; cluster_count];
            let mut sum_b = vec![0.0_f64; cluster_count];
            let mut sum_w = vec![0_u64; cluster_count];

            for (pi, (pt, w)) in points.iter().enumerate() {
                let ci = assignments[pi];
                let wf = *w as f64;
                sum_l[ci] += pt.l * wf;
                sum_a[ci] += pt.a * wf;
                sum_b[ci] += pt.b * wf;
                sum_w[ci] += *w as u64;
            }

            for ci in 0..cluster_count {
                if sum_w[ci] > 0 {
                    let wf = sum_w[ci] as f64;
                    clusters[ci] = Lab::new(sum_l[ci] / wf, sum_a[ci] / wf, sum_b[ci] / wf);
                }
            }
        }

        // Accumulate final sRGB cluster populations, merging centroids that map to identical sRGB.
        let mut final_weights = vec![0_u64; cluster_count];
        for (pi, (_, w)) in points.iter().enumerate() {
            final_weights[assignments[pi]] += *w as u64;
        }

        let mut merged: HashMap<Srgb, u64> = HashMap::new();
        for (ci, lab) in clusters.into_iter().enumerate() {
            let w = final_weights[ci];
            if w == 0 {
                continue;
            }
            let srgb = lab.to_srgb();
            *merged.entry(srgb).or_insert(0) += w;
        }

        let mut result: Vec<WeightedCluster> = merged
            .into_iter()
            .map(|(color, weight)| WeightedCluster { color, weight })
            .collect();
        result.sort_by(|a, b| b.weight.cmp(&a.weight));
        result
    }
}

#[inline]
fn lab_dist_sq(a: Lab, b: Lab) -> f64 {
    let dl = a.l - b.l;
    let da = a.a - b.a;
    let db = a.b - b.b;
    dl * dl + da * da + db * db
}
