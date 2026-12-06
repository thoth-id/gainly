//! Render plan: what to draw this frame, derived from a scene.

use std::collections::BTreeSet;

use crate::fit::{Crop, Fit, Rect};

pub type SourceId = String;

/// A scene layer as the model describes it. Rectangles are normalized to the canvas.
#[derive(Clone, Debug, PartialEq)]
pub struct LayerSpec {
    pub source: SourceId,
    pub rect: Rect,
    pub crop: Crop,
    pub fit: Fit,
    pub opacity: f32,
    pub visible: bool,
}

impl LayerSpec {
    /// Full canvas, cover, opaque, visible.
    pub fn new(source: impl Into<SourceId>) -> Self {
        Self { source: source.into(), rect: Rect::FULL, crop: Crop::default(), fit: Fit::Cover, opacity: 1.0, visible: true }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Canvas {
    pub width: u32,
    pub height: u32,
}

/// Layers in draw order (first is the bottom) that will actually be drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct RenderPlan {
    pub canvas: Canvas,
    pub layers: Vec<LayerSpec>,
}

impl RenderPlan {
    /// Drops hidden and fully transparent layers and sanitizes the rest.
    pub fn from_layers(canvas: Canvas, layers: &[LayerSpec]) -> Self {
        let layers = layers
            .iter()
            .filter(|l| l.visible && l.opacity.is_finite() && l.opacity > 0.0 && l.rect.w > 0.0 && l.rect.h > 0.0)
            .map(|l| LayerSpec { opacity: l.opacity.min(1.0), crop: l.crop.sanitized(), ..l.clone() })
            .collect();
        Self { canvas, layers }
    }

    pub fn sources(&self) -> BTreeSet<SourceId> {
        self.layers.iter().map(|l| l.source.clone()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CANVAS: Canvas = Canvas { width: 1920, height: 1080 };

    #[test]
    fn hidden_and_transparent_layers_are_dropped() {
        let mut hidden = LayerSpec::new("a");
        hidden.visible = false;
        let mut clear = LayerSpec::new("b");
        clear.opacity = 0.0;
        let shown = LayerSpec::new("c");
        let plan = RenderPlan::from_layers(CANVAS, &[hidden, clear, shown]);
        assert_eq!(plan.layers.len(), 1);
        assert_eq!(plan.layers[0].source, "c");
    }

    #[test]
    fn draw_order_is_kept() {
        let plan = RenderPlan::from_layers(CANVAS, &[LayerSpec::new("screen"), LayerSpec::new("cam")]);
        let order: Vec<&str> = plan.layers.iter().map(|l| l.source.as_str()).collect();
        assert_eq!(order, ["screen", "cam"]);
    }

    #[test]
    fn sources_are_unique() {
        let plan = RenderPlan::from_layers(CANVAS, &[LayerSpec::new("cam"), LayerSpec::new("cam"), LayerSpec::new("img")]);
        let sources: Vec<String> = plan.sources().into_iter().collect();
        assert_eq!(sources, ["cam", "img"]);
    }

    #[test]
    fn hidden_layer_does_not_start_its_source() {
        let mut hidden = LayerSpec::new("cam");
        hidden.visible = false;
        assert!(RenderPlan::from_layers(CANVAS, &[hidden]).sources().is_empty());
    }

    #[test]
    fn opacity_above_one_is_clamped_and_crop_sanitized() {
        let mut l = LayerSpec::new("a");
        l.opacity = 3.0;
        l.crop = Crop { left: -1.0, top: 0.0, right: 5.0, bottom: 0.0 };
        let plan = RenderPlan::from_layers(CANVAS, &[l]);
        assert_eq!(plan.layers[0].opacity, 1.0);
        assert!(plan.layers[0].crop.left >= 0.0 && plan.layers[0].crop.right < 1.0);
    }
}
