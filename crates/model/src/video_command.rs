use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::command::{CommandError, checked_name};
use crate::state::State;
use crate::video::{
    BUILTIN_BRB_IMAGE_ID, Crop, Fit, ImageInfo, Layer, MAX_IMAGES, NewSource, Rect, Scene, Source, SourceKind,
    SourceSettings, crop_is_valid, full_canvas_layer, image_dimensions_are_valid, normalized_color, opacity_is_valid,
    rect_is_valid, new_source,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum PermissionKind {
    Camera,
    Screen,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
#[ts(export)]
pub enum VideoCommand {
    SetActiveScene { scene: String },
    /// Opens or closes the output window. The app also sends it when the user closes the window.
    SetOutputWindow { open: bool },
    /// The manual switch of the capture and compositing pipeline. Off keeps the camera and the
    /// screen captures closed even when the output window or a preview is open.
    SetVideoEnabled { enabled: bool },
    /// Handled by the app, no state change here.
    RequestPermission { kind: PermissionKind },
    AddScene { name: String },
    DuplicateScene { scene: String, name: String },
    RenameScene { scene: String, name: String },
    /// Not the last one.
    RemoveScene { scene: String },
    MoveScene { scene: String, index: usize },
    AddSource { source: NewSource },
    UpdateSource {
        source: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        name: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        settings: Option<SourceSettings>,
    },
    /// Its layers go with it.
    RemoveSource { source: String },
    /// Full canvas, cover, on top.
    AddLayer { scene: String, source: String },
    UpdateLayer {
        scene: String,
        layer: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        rect: Option<Rect>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        crop: Option<Crop>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        fit: Option<Fit>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        opacity: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        visible: Option<bool>,
    },
    RemoveLayer { scene: String, layer: String },
    MoveLayer { scene: String, layer: String, index: usize },
    /// Fails while a source uses it.
    RemoveImage { image: String },
}

fn new_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

fn scene_index(state: &State, id: &str) -> Result<usize, CommandError> {
    state.video.scenes.iter().position(|s| s.id == id).ok_or_else(|| CommandError::UnknownScene(id.to_string()))
}

fn source_index(state: &State, id: &str) -> Result<usize, CommandError> {
    state.video.sources.iter().position(|s| s.id == id).ok_or_else(|| CommandError::UnknownSource(id.to_string()))
}

fn layer_index(layers: &[Layer], id: &str) -> Result<usize, CommandError> {
    layers.iter().position(|l| l.id == id).ok_or_else(|| CommandError::UnknownLayer(id.to_string()))
}

fn checked_kind(state: &State, kind: SourceKind) -> Result<SourceKind, CommandError> {
    match kind {
        SourceKind::Color(mut settings) => {
            settings.color = normalized_color(&settings.color).ok_or(CommandError::InvalidColor)?;
            Ok(SourceKind::Color(settings))
        }
        SourceKind::Image(settings) => {
            if let Some(id) = &settings.image_id {
                if state.video.image(id).is_none() {
                    return Err(CommandError::UnknownImage(id.clone()));
                }
            }
            Ok(SourceKind::Image(settings))
        }
        other => Ok(other),
    }
}

fn kind_from_settings(current: &SourceKind, settings: SourceSettings) -> Result<SourceKind, CommandError> {
    match (current, settings) {
        (SourceKind::Camera(_), SourceSettings::Camera(s)) => Ok(SourceKind::Camera(s)),
        (SourceKind::Display(_), SourceSettings::Display(s)) => Ok(SourceKind::Display(s)),
        (SourceKind::Window(_), SourceSettings::Window(s)) => Ok(SourceKind::Window(s)),
        (SourceKind::Image(_), SourceSettings::Image(s)) => Ok(SourceKind::Image(s)),
        (SourceKind::Color(_), SourceSettings::Color(s)) => Ok(SourceKind::Color(s)),
        _ => Err(CommandError::SettingsKindMismatch),
    }
}

pub(crate) fn apply_video(state: &mut State, command: VideoCommand) -> Result<(), CommandError> {
    match command {
        VideoCommand::SetActiveScene { scene } => {
            scene_index(state, &scene)?;
            state.video.active_scene_id = scene;
            // The user's choice during Privacy stays when it ends.
            state.privacy.restore_scene = None;
        }
        VideoCommand::SetOutputWindow { open } => state.video.output_window.open = open,
        VideoCommand::SetVideoEnabled { enabled } => state.video.enabled = enabled,
        VideoCommand::RequestPermission { .. } => {}
        VideoCommand::AddScene { name } => {
            let name = checked_name(&name)?;
            state.video.scenes.push(Scene { id: new_id(), name, layers: Vec::new() });
        }
        VideoCommand::DuplicateScene { scene, name } => {
            let name = checked_name(&name)?;
            let mut copy = state.video.scenes[scene_index(state, &scene)?].clone();
            copy.id = new_id();
            copy.name = name;
            for layer in &mut copy.layers {
                layer.id = new_id();
            }
            state.video.scenes.push(copy);
        }
        VideoCommand::RenameScene { scene, name } => {
            let name = checked_name(&name)?;
            let index = scene_index(state, &scene)?;
            state.video.scenes[index].name = name;
        }
        VideoCommand::RemoveScene { scene } => {
            let index = scene_index(state, &scene)?;
            if state.video.scenes.len() == 1 {
                return Err(CommandError::LastScene);
            }
            state.video.scenes.remove(index);
            if state.privacy.scene_id.as_deref() == Some(scene.as_str()) {
                state.privacy.scene_id = None;
            }
            if state.privacy.restore_scene.as_deref() == Some(scene.as_str()) {
                let next = state.video.scenes[index.min(state.video.scenes.len() - 1)].id.clone();
                state.privacy.restore_scene = Some(next).filter(|id| state.privacy.scene_id.as_ref() != Some(id));
            }
            if state.video.active_scene_id == scene {
                let next = index.min(state.video.scenes.len() - 1);
                state.video.active_scene_id = state.video.scenes[next].id.clone();
            }
        }
        VideoCommand::MoveScene { scene, index } => {
            let from = scene_index(state, &scene)?;
            if index >= state.video.scenes.len() {
                return Err(CommandError::OutOfRange("index"));
            }
            let moved = state.video.scenes.remove(from);
            state.video.scenes.insert(index, moved);
        }
        VideoCommand::AddSource { source } => {
            let name = checked_name(&source.name)?;
            let kind = checked_kind(state, source.kind)?;
            state.video.sources.push(new_source(&new_id(), &name, kind));
        }
        VideoCommand::UpdateSource { source, name, settings } => {
            let index = source_index(state, &source)?;
            let name = name.as_deref().map(checked_name).transpose()?;
            let kind = match settings {
                Some(settings) => {
                    let kind = kind_from_settings(&state.video.sources[index].kind, settings)?;
                    Some(checked_kind(state, kind)?)
                }
                None => None,
            };
            let target: &mut Source = &mut state.video.sources[index];
            if let Some(name) = name {
                target.name = name;
            }
            if let Some(kind) = kind {
                target.kind = kind;
            }
        }
        VideoCommand::RemoveSource { source } => {
            let index = source_index(state, &source)?;
            state.video.sources.remove(index);
            for scene in &mut state.video.scenes {
                scene.layers.retain(|l| l.source_id != source);
            }
        }
        VideoCommand::AddLayer { scene, source } => {
            source_index(state, &source)?;
            let index = scene_index(state, &scene)?;
            state.video.scenes[index].layers.push(full_canvas_layer(new_id(), &source));
        }
        VideoCommand::UpdateLayer { scene, layer, rect, crop, fit, opacity, visible } => {
            let scene_at = scene_index(state, &scene)?;
            let layer_at = layer_index(&state.video.scenes[scene_at].layers, &layer)?;
            if rect.as_ref().is_some_and(|r| !rect_is_valid(r)) {
                return Err(CommandError::OutOfRange("rect"));
            }
            if crop.as_ref().is_some_and(|c| !crop_is_valid(c)) {
                return Err(CommandError::OutOfRange("crop"));
            }
            if opacity.is_some_and(|o| !opacity_is_valid(o)) {
                return Err(CommandError::OutOfRange("opacity"));
            }
            let target: &mut Layer = &mut state.video.scenes[scene_at].layers[layer_at];
            if let Some(rect) = rect {
                target.rect = rect;
            }
            if let Some(crop) = crop {
                target.crop = crop;
            }
            if let Some(fit) = fit {
                target.fit = fit;
            }
            if let Some(opacity) = opacity {
                target.opacity = opacity;
            }
            if let Some(visible) = visible {
                target.visible = visible;
            }
        }
        VideoCommand::RemoveLayer { scene, layer } => {
            let scene_at = scene_index(state, &scene)?;
            let layer_at = layer_index(&state.video.scenes[scene_at].layers, &layer)?;
            state.video.scenes[scene_at].layers.remove(layer_at);
        }
        VideoCommand::MoveLayer { scene, layer, index } => {
            let scene_at = scene_index(state, &scene)?;
            let layers = &mut state.video.scenes[scene_at].layers;
            let from = layer_index(layers, &layer)?;
            if index >= layers.len() {
                return Err(CommandError::OutOfRange("index"));
            }
            let moved = layers.remove(from);
            layers.insert(index, moved);
        }
        VideoCommand::RemoveImage { image } => {
            if image == BUILTIN_BRB_IMAGE_ID {
                return Err(CommandError::BuiltinImage);
            }
            let index = state.video.images.iter().position(|i| i.id == image).ok_or_else(|| CommandError::UnknownImage(image.clone()))?;
            let in_use = state.video.sources.iter().any(|s| matches!(&s.kind, SourceKind::Image(i) if i.image_id.as_deref() == Some(&image)));
            if in_use {
                return Err(CommandError::ImageInUse(image));
            }
            state.video.images.remove(index);
        }
    }
    Ok(())
}

impl State {
    pub fn add_image(&mut self, image: ImageInfo) -> Result<ImageInfo, CommandError> {
        let uploaded = self.video.images.iter().filter(|i| i.id != BUILTIN_BRB_IMAGE_ID).count();
        if uploaded >= MAX_IMAGES {
            return Err(CommandError::TooManyImages);
        }
        if image.id.is_empty() || image.id == BUILTIN_BRB_IMAGE_ID || self.video.image(&image.id).is_some() {
            return Err(CommandError::InvalidImage);
        }
        if !image_dimensions_are_valid(&image) {
            return Err(CommandError::InvalidImage);
        }
        let name = checked_name(&image.name)?;
        let stored = ImageInfo { name, ..image };
        self.video.images.push(stored.clone());
        Ok(stored)
    }
}
