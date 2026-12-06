//! HTTP and WebSocket control API (docs/protocol.md, ADR-0007, ADR-0013).

mod artwork;
mod assets;
mod core;
mod guard;
mod icons;
mod images;
mod routes;
mod sounds;
mod token;
mod ws;

pub use core::{
    ArtworkHooks, ConnectionClosed, CoreHandle, DecodeSound, DecodedSound, IconHooks, ImageUpload, PreviewProvider, Request, SoundHooks, SoundUpload, Submit,
    SubmitImage, SubmitSound, VideoHooks,
};
pub use guard::{Guard, Rejection};
pub use images::BUILTIN_BRB_PNG;
pub use routes::{router, serve};
pub use sounds::MAX_SOUND_BYTES;
pub use token::load_or_create_token;
