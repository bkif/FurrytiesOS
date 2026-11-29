//! Buffer-age surface damage tracker with Liquid Glass blur-halo expansion,
//! bounding-box coalescing, and opaque region occlusion culling.

use furryties_ui::geometry::{rect_intersect, rect_union};
use furryties_ui::math::Rect;
use std::collections::VecDeque;

/// Maximum swapchain buffer age history retained (triple/quad buffering).
const MAX_HISTORY_FRAMES: usize = 4;

/// Tracks per-frame screen damage for minimal GPU redraws and DRM `FB_DAMAGE_CLIPS`.
#[derive(Debug, Clone)]
pub struct DamageTracker {
    output_bounds: Rect,
    current_damage: Vec<Rect>,
    history: VecDeque<Vec<Rect>>,
    full_damage_pending: bool,
    max_rects: usize,
}

impl DamageTracker {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            output_bounds: Rect::new(0.0, 0.0, width as f32, height as f32),
            current_damage: Vec::new(),
            history: VecDeque::with_capacity(MAX_HISTORY_FRAMES),
            full_damage_pending: true,
            max_rects: 16,
        }
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        self.output_bounds = Rect::new(0.0, 0.0, width as f32, height as f32);
        self.mark_full_damage();
    }

    pub fn mark_full_damage(&mut self) {
        self.full_damage_pending = true;
        self.current_damage.clear();
    }

    /// Returns true if any full or partial damage is queued for the next frame commit.
    pub fn has_damage(&self) -> bool {
        self.full_damage_pending || !self.current_damage.is_empty()
    }

    /// Marks `rect` dirty, automatically clipped to output bounds and merged with
    /// overlapping rectangles to keep clip counts small.
    pub fn add_damage(&mut self, rect: Rect) {
        if self.full_damage_pending {
            return;
        }
        let Some(clipped) = rect_intersect(rect, self.output_bounds) else {
            return;
        };
        if clipped.width <= 0.0 || clipped.height <= 0.0 {
            return;
        }

        // Merge with any overlapping existing damage rect.
        let mut merged = clipped;
        let mut i = 0;
        while i < self.current_damage.len() {
            if rect_intersect(merged, self.current_damage[i]).is_some() {
                merged = rect_union(merged, self.current_damage[i]);
                self.current_damage.swap_remove(i);
            } else {
                i += 1;
            }
        }
        self.current_damage.push(merged);

        // Coalesce to bounding box if too fragmented.
        if self.current_damage.len() > self.max_rects {
            let mut bbox = self.current_damage[0];
            for &r in &self.current_damage[1..] {
                bbox = rect_union(bbox, r);
            }
            self.current_damage.clear();
            self.current_damage.push(bbox);
        }
    }

    /// Marks a Liquid Glass surface damaged, expanding the dirty clip by `blur_radius`
    /// so Dual-Kawase blur kernels never read stale pixels along panel edges.
    pub fn add_glass_damage(&mut self, rect: Rect, blur_radius: f32) {
        let halo = blur_radius.clamp(0.0, 64.0).ceil();
        self.add_damage(Rect::new(
            rect.x - halo,
            rect.y - halo,
            rect.width + halo * 2.0,
            rect.height + halo * 2.0,
        ));
    }

    /// Computes final damage rectangles required for a swapchain buffer of `buffer_age`
    /// (`0` = unknown/new buffer -> full output; `1` = previous frame; `2..=3` = double/triple buffered),
    /// then commits the current frame into the ring history.
    pub fn commit_frame(&mut self, buffer_age: usize) -> Vec<Rect> {
        let frame_damage = if self.full_damage_pending {
            vec![self.output_bounds]
        } else {
            self.current_damage.clone()
        };

        let effective = if buffer_age == 0 || buffer_age > self.history.len() + 1 || self.full_damage_pending {
            vec![self.output_bounds]
        } else {
            let mut combined = frame_damage.clone();
            for past in self.history.iter().take(buffer_age.saturating_sub(1)) {
                for &r in past {
                    merge_rect_into(&mut combined, r);
                }
            }
            combined
        };

        self.history.push_front(frame_damage);
        while self.history.len() > MAX_HISTORY_FRAMES {
            self.history.pop_back();
        }
        self.current_damage.clear();
        self.full_damage_pending = false;

        effective
    }

    /// Returns `true` if `candidate` is completely covered by any opaque occluder above it.
    pub fn is_occluded(candidate: Rect, opaque_occluders: &[Rect]) -> bool {
        opaque_occluders.iter().any(|occ| {
            candidate.x >= occ.x
                && candidate.y >= occ.y
                && candidate.x + candidate.width <= occ.x + occ.width
                && candidate.y + candidate.height <= occ.y + occ.height
        })
    }

    /// Returns total damaged pixel area ratio (`0.0..=1.0`) for telemetry diagnostics.
    pub fn damage_coverage(rects: &[Rect], output: Rect) -> f32 {
        let total = (output.width * output.height).max(1.0);
        let damaged: f32 = rects.iter().map(|r| r.width * r.height).sum();
        (damaged / total).clamp(0.0, 1.0)
    }
}

fn merge_rect_into(list: &mut Vec<Rect>, mut r: Rect) {
    let mut i = 0;
    while i < list.len() {
        if rect_intersect(r, list[i]).is_some() {
            r = rect_union(r, list[i]);
            list.swap_remove(i);
        } else {
            i += 1;
        }
    }
    list.push(r);
}
