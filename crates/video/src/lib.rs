//! Portable video compositor (ADR-0010): turns a scene into a render plan and draws it with wgpu.

pub mod compositor;
pub mod engine;
pub mod error;
pub mod fit;
pub mod gpu;
pub mod plan;

pub use compositor::{Compositor, SourceTexture, TARGET_FORMAT};
pub use engine::{
    EngineConfig, EngineStats, Platform, SourceFailure, SourceInfo, SourceSpec, SourceStatus, VideoEngine,
};
pub use error::{Result, VideoError};
pub use fit::{Crop, Fit, Placement, Rect, place};
pub use gpu::Gpu;
pub use plan::{Canvas, LayerSpec, RenderPlan, SourceId};
