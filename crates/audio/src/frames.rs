/// The engine runs at one fixed rate and layout; the driver publishes the same format (ADR-0004).
pub const SAMPLE_RATE: u32 = 48_000;
pub const CHANNELS: usize = 2;

/// Largest block the engine processes at once. Pre-allocated scratch buffers are sized from it.
pub const MAX_BLOCK_FRAMES: usize = 16_384;

pub fn peak(samples: &[f32]) -> [f32; CHANNELS] {
    samples.chunks_exact(CHANNELS).fold([0.0_f32; CHANNELS], |acc, frame| {
        [acc[0].max(frame[0].abs()), acc[1].max(frame[1].abs())]
    })
}
