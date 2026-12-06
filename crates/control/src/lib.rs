//! The control thread, the `Feature` trait and the registry that plugs features into the thread
//! (ADR-0033). Audio routing and the devices still live here; the features are crates of their own.

pub mod demand;
mod device_info;
pub mod driver;
mod feature;
pub mod files;
mod hardware;
mod jobs;
mod control_thread;
pub mod platform;
mod runtime;
mod shared_audio;
mod worker;

#[cfg(any(test, feature = "testing"))]
pub mod testing;
#[cfg(test)]
mod tests;

pub use api::{BUILTIN_BRB_PNG, CoreHandle, DecodeSound, DecodedSound, ImageUpload, PreviewProvider, Request, SoundUpload};
pub use control_thread::{Control, Message, STARTUP_WAIT, connection_closed, subscribe, submitter};
pub use feature::{Context, Descriptor, Feature, Mailbox, downcast_report, take_report, warn_unexpected_report};
pub use jobs::spawn_worker;
pub use runtime::{AudioRuntime, Hang};

#[cfg(all(test, debug_assertions))]
#[global_allocator]
static ALLOCATOR: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;
