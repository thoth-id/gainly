pub mod bridge;
pub mod denoiser;
pub mod drift;
pub mod engine;
pub mod frames;
pub mod gain;
pub mod mic_dynamics;
pub mod mixer;
pub mod noise;
pub mod params;
pub mod shm;
pub mod soundboard;

#[cfg(all(test, debug_assertions))]
#[global_allocator]
static ALLOCATOR: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

#[cfg(test)]
mod mic_dynamics_tests;
#[cfg(test)]
mod noise_tests;
#[cfg(test)]
mod shm_tests;
#[cfg(test)]
mod tests;
