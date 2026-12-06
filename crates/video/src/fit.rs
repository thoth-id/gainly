//! Layer placement math: where a source lands inside a layer rectangle for each fit mode.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub const FULL: Rect = Rect::new(0.0, 0.0, 1.0, 1.0);
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Crop {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    Cover,
    Contain,
    Stretch,
}

/// Where to draw and what to sample. `dst` is in the same units as the layer rectangle given
/// to `place`; `uv` is normalized to the full (uncropped) source texture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub dst: Rect,
    pub uv: Rect,
}

impl Crop {
    /// Keeps each side in 0..1 and leaves at least a sliver of the source.
    pub fn sanitized(self) -> Crop {
        const MIN_KEPT: f32 = 0.001;
        let left = clamp01(self.left);
        let top = clamp01(self.top);
        let right = clamp01(self.right).min(1.0 - left - MIN_KEPT).max(0.0);
        let bottom = clamp01(self.bottom).min(1.0 - top - MIN_KEPT).max(0.0);
        Crop { left: left.min(1.0 - MIN_KEPT), top: top.min(1.0 - MIN_KEPT), right, bottom }
    }

    fn region(self) -> Rect {
        let c = self.sanitized();
        Rect::new(c.left, c.top, 1.0 - c.left - c.right, 1.0 - c.top - c.bottom)
    }
}

fn clamp01(v: f32) -> f32 {
    if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 }
}

/// Places a source of `src_w` x `src_h` pixels, cropped by `crop`, into `layer`.
///
/// Cover fills the layer and trims the source symmetrically; contain keeps the whole cropped
/// source and centers it; stretch fills the layer ignoring the aspect ratio.
pub fn place(layer: Rect, src_w: f32, src_h: f32, crop: Crop, fit: Fit) -> Placement {
    let region = crop.region();
    if !(layer.w > 0.0 && layer.h > 0.0 && src_w > 0.0 && src_h > 0.0) || fit == Fit::Stretch {
        return Placement { dst: layer, uv: region };
    }

    let shown_w = src_w * region.w;
    let shown_h = src_h * region.h;
    let source_aspect = shown_w / shown_h;
    let layer_aspect = layer.w / layer.h;

    match fit {
        Fit::Contain => {
            let (w, h) = if source_aspect > layer_aspect {
                (layer.w, layer.w / source_aspect)
            } else {
                (layer.h * source_aspect, layer.h)
            };
            let dst = Rect::new(layer.x + (layer.w - w) / 2.0, layer.y + (layer.h - h) / 2.0, w, h);
            Placement { dst, uv: region }
        }
        Fit::Cover => {
            let (kept_w, kept_h) = if source_aspect > layer_aspect {
                (region.w * layer_aspect / source_aspect, region.h)
            } else {
                (region.w, region.h * source_aspect / layer_aspect)
            };
            let uv = Rect::new(
                region.x + (region.w - kept_w) / 2.0,
                region.y + (region.h - kept_h) / 2.0,
                kept_w,
                kept_h,
            );
            Placement { dst: layer, uv }
        }
        Fit::Stretch => Placement { dst: layer, uv: region },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: Rect, b: Rect) -> bool {
        (a.x - b.x).abs() < 1e-4 && (a.y - b.y).abs() < 1e-4 && (a.w - b.w).abs() < 1e-4 && (a.h - b.h).abs() < 1e-4
    }

    const NO_CROP: Crop = Crop { left: 0.0, top: 0.0, right: 0.0, bottom: 0.0 };

    #[test]
    fn stretch_fills_the_layer_with_the_whole_source() {
        let layer = Rect::new(100.0, 50.0, 400.0, 200.0);
        let p = place(layer, 1920.0, 1080.0, NO_CROP, Fit::Stretch);
        assert_eq!(p.dst, layer);
        assert_eq!(p.uv, Rect::FULL);
    }

    #[test]
    fn contain_letterboxes_a_wide_source_in_a_square() {
        let layer = Rect::new(0.0, 0.0, 100.0, 100.0);
        let p = place(layer, 200.0, 100.0, NO_CROP, Fit::Contain);
        assert!(near(p.dst, Rect::new(0.0, 25.0, 100.0, 50.0)));
        assert_eq!(p.uv, Rect::FULL);
    }

    #[test]
    fn contain_pillarboxes_a_tall_source_in_a_wide_layer() {
        let layer = Rect::new(10.0, 10.0, 200.0, 100.0);
        let p = place(layer, 100.0, 200.0, NO_CROP, Fit::Contain);
        assert!(near(p.dst, Rect::new(10.0 + 75.0, 10.0, 50.0, 100.0)));
    }

    #[test]
    fn contain_with_the_same_aspect_fills_the_layer() {
        let layer = Rect::new(0.0, 0.0, 1920.0, 1080.0);
        let p = place(layer, 3840.0, 2160.0, NO_CROP, Fit::Contain);
        assert!(near(p.dst, layer));
    }

    #[test]
    fn cover_trims_the_sides_of_a_wide_source() {
        let layer = Rect::new(0.0, 0.0, 100.0, 100.0);
        let p = place(layer, 200.0, 100.0, NO_CROP, Fit::Cover);
        assert_eq!(p.dst, layer);
        assert!(near(p.uv, Rect::new(0.25, 0.0, 0.5, 1.0)));
    }

    #[test]
    fn cover_trims_top_and_bottom_of_a_tall_source() {
        let layer = Rect::new(0.0, 0.0, 200.0, 100.0);
        let p = place(layer, 100.0, 100.0, NO_CROP, Fit::Cover);
        assert!(near(p.uv, Rect::new(0.0, 0.25, 1.0, 0.5)));
    }

    #[test]
    fn crop_limits_the_sampled_region_for_stretch() {
        let crop = Crop { left: 0.1, top: 0.2, right: 0.3, bottom: 0.0 };
        let p = place(Rect::FULL, 100.0, 100.0, crop, Fit::Stretch);
        assert!(near(p.uv, Rect::new(0.1, 0.2, 0.6, 0.8)));
    }

    #[test]
    fn contain_uses_the_cropped_aspect_ratio() {
        // 200x100 source cropped to its left half is 100x100.
        let crop = Crop { left: 0.0, top: 0.0, right: 0.5, bottom: 0.0 };
        let layer = Rect::new(0.0, 0.0, 100.0, 100.0);
        let p = place(layer, 200.0, 100.0, crop, Fit::Contain);
        assert!(near(p.dst, layer));
        assert!(near(p.uv, Rect::new(0.0, 0.0, 0.5, 1.0)));
    }

    #[test]
    fn cover_trims_inside_the_crop_region() {
        // Cropped source is 100x100 (left half of 200x100); a 200x100 layer trims 25% top and bottom.
        let crop = Crop { left: 0.0, top: 0.0, right: 0.5, bottom: 0.0 };
        let p = place(Rect::new(0.0, 0.0, 200.0, 100.0), 200.0, 100.0, crop, Fit::Cover);
        assert!(near(p.uv, Rect::new(0.0, 0.25, 0.5, 0.5)));
    }

    #[test]
    fn extreme_crop_is_clamped_to_a_sliver() {
        let crop = Crop { left: 0.9, top: 0.0, right: 0.9, bottom: 0.0 };
        let p = place(Rect::FULL, 100.0, 100.0, crop, Fit::Stretch);
        assert!(p.uv.w > 0.0 && p.uv.x + p.uv.w <= 1.0 + 1e-6);
    }

    #[test]
    fn degenerate_sizes_fall_back_to_the_layer() {
        let layer = Rect::new(0.0, 0.0, 10.0, 10.0);
        assert_eq!(place(layer, 0.0, 0.0, NO_CROP, Fit::Cover).dst, layer);
        let empty = Rect::new(0.0, 0.0, 0.0, 10.0);
        assert_eq!(place(empty, 10.0, 10.0, NO_CROP, Fit::Contain).dst, empty);
    }
}
