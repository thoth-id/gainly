//! The model's active scene as the video engine wants it: a render plan and a definition for
//! each source the plan reads.

use std::collections::BTreeMap;

use model::{Fit as ModelFit, Layer, SourceKind, VideoState};
use platform::video::WindowTarget;
use video::{Canvas, Crop, Fit, LayerSpec, Rect, RenderPlan, SourceId};

/// What a source captures or shows. Images are named, not loaded: the video worker reads them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum SourceDef {
    Camera { uid: Option<String> },
    Display { id: Option<u32> },
    Window { target: WindowTarget },
    Image { image: Option<String> },
    Color { rgba: [u8; 4] },
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Desired {
    pub plan: RenderPlan,
    pub defs: BTreeMap<SourceId, SourceDef>,
}

fn fit(fit: ModelFit) -> Fit {
    match fit {
        ModelFit::Cover => Fit::Cover,
        ModelFit::Contain => Fit::Contain,
        ModelFit::Stretch => Fit::Stretch,
    }
}

fn layer_spec(layer: &Layer) -> LayerSpec {
    LayerSpec {
        source: layer.source_id.clone(),
        rect: Rect::new(layer.rect.x, layer.rect.y, layer.rect.w, layer.rect.h),
        crop: Crop { left: layer.crop.left, top: layer.crop.top, right: layer.crop.right, bottom: layer.crop.bottom },
        fit: fit(layer.fit),
        opacity: layer.opacity,
        visible: layer.visible,
    }
}

/// `#rrggbb`, already checked by the model.
fn parse_color(color: &str) -> [u8; 4] {
    let channel = |at: usize| color.get(at..at + 2).and_then(|hex| u8::from_str_radix(hex, 16).ok()).unwrap_or(0);
    [channel(1), channel(3), channel(5), 255]
}

fn definition(kind: &SourceKind) -> SourceDef {
    match kind {
        SourceKind::Camera(s) => SourceDef::Camera { uid: s.device_uid.clone() },
        SourceKind::Display(s) => SourceDef::Display { id: s.display_id },
        SourceKind::Window(s) => SourceDef::Window {
            target: WindowTarget { bundle_id: s.bundle_id.clone(), app_name: s.app_name.clone(), title: s.title.clone() },
        },
        SourceKind::Image(s) => SourceDef::Image { image: s.image_id.clone() },
        SourceKind::Color(s) => SourceDef::Color { rgba: parse_color(&s.color) },
    }
}

pub(crate) fn desired(video: &VideoState) -> Desired {
    let canvas = Canvas { width: video.canvas.width, height: video.canvas.height };
    let layers: Vec<LayerSpec> =
        video.scene(&video.active_scene_id).map(|scene| scene.layers.iter().map(layer_spec).collect()).unwrap_or_default();
    let plan = RenderPlan::from_layers(canvas, &layers);
    let defs = plan
        .sources()
        .into_iter()
        .filter_map(|id| {
            let def = definition(&video.source(&id)?.kind);
            Some((id, def))
        })
        .collect();
    Desired { plan, defs }
}

#[cfg(test)]
mod tests {
    use model::{Command, State, apply};
    use serde_json::json;

    use super::*;

    fn run(state: &mut State, command: serde_json::Value) {
        apply(state, serde_json::from_value::<Command>(command).unwrap()).unwrap();
    }

    #[test]
    fn default_scenes_become_plans() {
        let mut state = State::new();
        let cam = desired(&state.video);
        assert_eq!(cam.plan.canvas, Canvas { width: 1920, height: 1080 });
        assert_eq!(cam.plan.layers.len(), 1);
        assert_eq!(cam.plan.layers[0].source, "camera");
        assert_eq!(cam.plan.layers[0].fit, Fit::Cover);
        assert_eq!(cam.defs.keys().collect::<Vec<_>>(), ["camera"]);
        assert_eq!(cam.defs["camera"], SourceDef::Camera { uid: None });

        run(&mut state, json!({"type": "setActiveScene", "scene": "screen-cam"}));
        let both = desired(&state.video);
        let order: Vec<&str> = both.plan.layers.iter().map(|l| l.source.as_str()).collect();
        assert_eq!(order, ["screen", "camera"]);
        assert_eq!(both.plan.layers[0].fit, Fit::Contain);
        assert_eq!(both.plan.layers[1].rect, Rect::new(0.72, 0.70, 0.26, 0.26));
        assert_eq!(both.defs["screen"], SourceDef::Display { id: None });
        assert_eq!(both.defs.len(), 2);

        run(&mut state, json!({"type": "setActiveScene", "scene": "brb"}));
        let brb = desired(&state.video);
        assert_eq!(brb.defs["brb"], SourceDef::Image { image: Some("builtin:brb".to_string()) });
    }

    #[test]
    fn window_sources_are_translated() {
        let mut state = State::new();
        run(&mut state, json!({"type": "addSource", "source": {"kind": "window", "name": "Notes", "settings": {"bundleId": "com.apple.Notes", "appName": "Notes", "title": "Ideas"}}}));
        let notes = state.video.sources.iter().find(|s| s.name == "Notes").unwrap().id.clone();
        run(&mut state, json!({"type": "addLayer", "scene": "cam", "source": notes}));
        let plan = desired(&state.video);
        let target = WindowTarget { bundle_id: Some("com.apple.Notes".to_string()), app_name: "Notes".to_string(), title: Some("Ideas".to_string()) };
        assert_eq!(plan.defs[&notes], SourceDef::Window { target });
        assert_eq!(plan.plan.layers.len(), 2);
    }

    #[test]
    fn hidden_layers_do_not_start_their_sources() {
        let mut state = State::new();
        run(&mut state, json!({"type": "updateLayer", "scene": "cam", "layer": "cam-camera", "visible": false}));
        let plan = desired(&state.video);
        assert!(plan.plan.layers.is_empty());
        assert!(plan.defs.is_empty());
    }

    #[test]
    fn colors_and_layer_edits_are_translated() {
        let mut state = State::new();
        run(&mut state, json!({"type": "addSource", "source": {"kind": "color", "name": "Teal", "settings": {"color": "#10A0B0"}}}));
        let teal = state.video.sources.iter().find(|s| s.name == "Teal").unwrap().id.clone();
        run(&mut state, json!({"type": "addLayer", "scene": "cam", "source": teal}));
        let layer = state.video.scenes[0].layers[1].id.clone();
        run(&mut state, json!({"type": "updateLayer", "scene": "cam", "layer": layer, "opacity": 0.5, "crop": {"left": 0.1, "top": 0.0, "right": 0.2, "bottom": 0.0}}));
        let plan = desired(&state.video);
        assert_eq!(plan.defs[&teal], SourceDef::Color { rgba: [0x10, 0xa0, 0xb0, 255] });
        assert_eq!(plan.plan.layers[1].opacity, 0.5);
        assert_eq!(plan.plan.layers[1].crop.right, 0.2);
    }

    #[test]
    fn a_missing_active_scene_gives_an_empty_plan() {
        let mut state = State::new();
        state.video.active_scene_id = "gone".to_string();
        assert!(desired(&state.video).plan.layers.is_empty());
    }
}
