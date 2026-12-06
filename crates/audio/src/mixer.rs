use crate::params::{MAX_CHANNELS, MIX_COUNT};

/// Sums the input channels into the mixes. Gain changes are applied as a linear ramp across
/// the block, so a fader move or a mute never produces a step. A cell with a ramp length ramps
/// over that many frames instead, across blocks if need be.
pub struct Mixer {
    applied: [[f32; MIX_COUNT]; MAX_CHANNELS],
    goal: [[f32; MIX_COUNT]; MAX_CHANNELS],
    step: [[f32; MIX_COUNT]; MAX_CHANNELS],
    left: [[u32; MIX_COUNT]; MAX_CHANNELS],
}

impl Mixer {
    /// Starts silent: the first block fades in.
    pub fn new() -> Mixer {
        Mixer {
            applied: [[0.0; MIX_COUNT]; MAX_CHANNELS],
            goal: [[0.0; MIX_COUNT]; MAX_CHANNELS],
            step: [[0.0; MIX_COUNT]; MAX_CHANNELS],
            left: [[0; MIX_COUNT]; MAX_CHANNELS],
        }
    }

    pub fn process(
        &mut self,
        targets: &[[f32; MIX_COUNT]; MAX_CHANNELS],
        inputs: [&[f32]; MAX_CHANNELS],
        outputs: [&mut [f32]; MIX_COUNT],
    ) {
        self.process_ramped(targets, &[[0; MIX_COUNT]; MAX_CHANNELS], inputs, outputs);
    }

    /// Like `process`, but a cell whose `ramps` entry is not zero takes that many frames to reach
    /// a new target, however long the blocks are. A new target restarts the ramp from the gain
    /// the cell has now.
    pub fn process_ramped(
        &mut self,
        targets: &[[f32; MIX_COUNT]; MAX_CHANNELS],
        ramps: &[[u32; MIX_COUNT]; MAX_CHANNELS],
        inputs: [&[f32]; MAX_CHANNELS],
        mut outputs: [&mut [f32]; MIX_COUNT],
    ) {
        for (mix, out) in outputs.iter_mut().enumerate() {
            out.fill(0.0);
            let frames = out.len() / 2;
            if frames == 0 {
                continue;
            }
            for (channel, input) in inputs.iter().enumerate() {
                let ramp = ramps[channel][mix];
                if ramp > 0 {
                    self.add_timed(channel, mix, targets[channel][mix], ramp, input, out);
                    continue;
                }
                self.left[channel][mix] = 0;
                self.goal[channel][mix] = targets[channel][mix];
                let start = self.applied[channel][mix];
                let end = targets[channel][mix];
                self.applied[channel][mix] = end;
                if start == 0.0 && end == 0.0 {
                    continue;
                }
                let step = (end - start) / frames as f32;
                let frames_in = out.chunks_exact_mut(2).zip(input.chunks_exact(2));
                for (i, (dst, src)) in frames_in.enumerate() {
                    let gain = start + step * (i + 1) as f32;
                    dst[0] += src[0] * gain;
                    dst[1] += src[1] * gain;
                }
            }
            for sample in out.iter_mut() {
                *sample = sample.clamp(-1.0, 1.0);
            }
        }
    }

    fn add_timed(&mut self, channel: usize, mix: usize, target: f32, ramp: u32, input: &[f32], out: &mut [f32]) {
        if target != self.goal[channel][mix] {
            self.goal[channel][mix] = target;
            self.left[channel][mix] = ramp;
            self.step[channel][mix] = (target - self.applied[channel][mix]) / ramp as f32;
        }
        let (goal, step) = (self.goal[channel][mix], self.step[channel][mix]);
        let (mut gain, mut left) = (self.applied[channel][mix], self.left[channel][mix]);
        if left == 0 && gain == 0.0 {
            return;
        }
        for (dst, src) in out.chunks_exact_mut(2).zip(input.chunks_exact(2)) {
            if left > 0 {
                left -= 1;
                gain = if left == 0 { goal } else { gain + step };
            }
            dst[0] += src[0] * gain;
            dst[1] += src[1] * gain;
        }
        self.applied[channel][mix] = gain;
        self.left[channel][mix] = left;
    }

    pub fn applied(&self, channel: usize, mix: usize) -> f32 {
        self.applied[channel][mix]
    }
}

impl Default for Mixer {
    fn default() -> Mixer {
        Mixer::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BLOCK: usize = 100;

    fn constant(value: f32) -> Vec<f32> {
        vec![value; BLOCK * 2]
    }

    fn targets(entries: &[(usize, usize, f32)]) -> [[f32; MIX_COUNT]; MAX_CHANNELS] {
        let mut all = [[0.0; MIX_COUNT]; MAX_CHANNELS];
        for (channel, mix, gain) in entries {
            all[*channel][*mix] = *gain;
        }
        all
    }

    fn run(mixer: &mut Mixer, t: [[f32; MIX_COUNT]; MAX_CHANNELS], mic: f32, system: f32) -> [Vec<f32>; 3] {
        let silent = constant(0.0);
        let (mic, system) = (constant(mic), constant(system));
        let inputs: [&[f32]; MAX_CHANNELS] = std::array::from_fn(|i| match i {
            0 => &mic[..],
            1 => &system[..],
            _ => &silent[..],
        });
        let mut outs = [constant(9.0), constant(9.0), constant(9.0)];
        let [a, b, c] = &mut outs;
        mixer.process(&t, inputs, [a, b, c]);
        outs
    }

    #[test]
    fn steady_gain_scales_and_sums_channels() {
        let mut mixer = Mixer::new();
        let t = targets(&[(0, 0, 0.5), (0, 1, 1.0), (1, 0, 0.25), (1, 2, 1.0)]);
        run(&mut mixer, t, 0.4, 0.4);
        let [personal, chat, stream] = run(&mut mixer, t, 0.4, 0.4);
        assert!(personal.iter().all(|s| (s - 0.3).abs() < 1e-6));
        assert!(chat.iter().all(|s| (s - 0.4).abs() < 1e-6));
        assert!(stream.iter().all(|s| (s - 0.4).abs() < 1e-6));
    }

    #[test]
    fn mute_ramps_to_zero_without_a_step() {
        let mut mixer = Mixer::new();
        run(&mut mixer, targets(&[(0, 0, 1.0), (0, 1, 1.0)]), 0.5, 0.0);
        let [personal, ..] = run(&mut mixer, targets(&[(0, 1, 1.0)]), 0.5, 0.0);
        let largest_step = personal
            .chunks_exact(2)
            .map(|f| f[0])
            .collect::<Vec<_>>()
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0_f32, f32::max);
        assert!(largest_step < 0.5 / BLOCK as f32 * 1.01);
        assert!(personal[BLOCK * 2 - 1].abs() < 1e-6);
        assert_eq!(mixer.applied(0, 0), 0.0);
        let [personal, ..] = run(&mut mixer, targets(&[(0, 1, 1.0)]), 0.5, 0.0);
        assert!(personal.iter().all(|s| *s == 0.0));
    }

    #[test]
    fn a_timed_ramp_spans_blocks_without_a_step() {
        let mut mixer = Mixer::new();
        let ramps = [[720; MIX_COUNT]; MAX_CHANNELS];
        let mut samples = Vec::new();
        let run_block = |mixer: &mut Mixer, gain: f32| {
            let silent = constant(0.0);
            let mic = constant(1.0);
            let inputs: [&[f32]; MAX_CHANNELS] = std::array::from_fn(|i| if i == 0 { &mic[..] } else { &silent[..] });
            let mut outs = [constant(0.0), constant(0.0), constant(0.0)];
            let [a, b, c] = &mut outs;
            mixer.process_ramped(&targets(&[(0, 0, gain)]), &ramps, inputs, [a, b, c]);
            outs[0].chunks_exact(2).map(|f| f[0]).collect::<Vec<_>>()
        };
        // 15 ms at 48 kHz is 720 frames: seven and a bit of these 100 frame blocks.
        for _ in 0..8 {
            samples.extend(run_block(&mut mixer, 1.0));
        }
        let largest_step = samples.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0_f32, f32::max);
        assert!(largest_step <= 1.0 / 720.0 * 1.01, "step {largest_step}");
        assert!(samples[0] < 0.01);
        assert!(samples[500] > 0.6 && samples[500] < 0.8, "still on the way after 500 frames");
        assert!((samples[720] - 1.0).abs() < 1e-5, "reaches the target after 720 frames");
        assert_eq!(mixer.applied(0, 0), 1.0);

        let down = run_block(&mut mixer, 0.0);
        assert!(down[99] > 0.8);
        let up = run_block(&mut mixer, 1.0);
        assert!(up[0] > down[99] - 0.01, "a new target starts from the current gain");
    }

    #[test]
    fn cells_without_a_ramp_keep_the_one_block_behaviour() {
        let mut mixer = Mixer::new();
        let mut ramps = [[0; MIX_COUNT]; MAX_CHANNELS];
        ramps[0][1] = 720;
        let silent = constant(0.0);
        let mic = constant(1.0);
        let inputs: [&[f32]; MAX_CHANNELS] = std::array::from_fn(|i| if i == 0 { &mic[..] } else { &silent[..] });
        let mut outs = [constant(0.0), constant(0.0), constant(0.0)];
        let [a, b, c] = &mut outs;
        mixer.process_ramped(&targets(&[(0, 0, 1.0), (0, 1, 1.0)]), &ramps, inputs, [a, b, c]);
        assert!((outs[0][BLOCK * 2 - 2] - 1.0).abs() < 1e-6, "no ramp reaches the target in one block");
        assert!(outs[1][BLOCK * 2 - 2] < 0.2, "a ramped cell is still on its way");
    }

    #[test]
    fn first_block_fades_in_from_silence() {
        let mut mixer = Mixer::new();
        let [personal, ..] = run(&mut mixer, targets(&[(0, 0, 1.0)]), 0.5, 0.0);
        assert!(personal[0] < 0.01);
        assert!((personal[BLOCK * 2 - 2] - 0.5).abs() < 1e-6);
    }

    #[test]
    fn output_is_clamped() {
        let mut mixer = Mixer::new();
        let t = targets(&[(0, 0, 1.0), (1, 0, 1.0)]);
        run(&mut mixer, t, 0.9, 0.9);
        let [personal, ..] = run(&mut mixer, t, 0.9, 0.9);
        assert!(personal.iter().all(|s| *s == 1.0));
    }
}
