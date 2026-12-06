#[derive(Clone, Copy, Debug)]
pub struct DriftConfig {
    /// Ring fill the loop steers toward, in frames.
    pub target_frames: f32,
    /// Loop bandwidth. Low enough that block-size jitter in the fill does not reach the pitch.
    pub natural_hz: f32,
    pub damping: f32,
    /// Time constant of the fill average, in seconds.
    pub fill_average_s: f32,
    /// Largest relative ratio change the loop may ask for (0.01 is 1 percent).
    pub max_correction: f32,
}

impl DriftConfig {
    pub fn new(target_frames: f32) -> DriftConfig {
        DriftConfig {
            target_frames,
            natural_hz: 0.03,
            damping: 1.0,
            fill_average_s: 1.0,
            max_correction: 0.005,
        }
    }
}

/// PI controller that turns the ring fill into a relative resampling ratio.
///
/// With fill error `e` (frames) and correction `u`, the fill obeys `e'' + fs*kp*e' + fs*ki*e = 0`,
/// so `kp` and `ki` follow from the chosen bandwidth and damping.
pub struct DriftController {
    config: DriftConfig,
    kp: f32,
    ki: f32,
    average: Option<f32>,
    integral: f32,
}

impl DriftController {
    pub fn new(config: DriftConfig, sample_rate: f32) -> DriftController {
        let omega = 2.0 * std::f32::consts::PI * config.natural_hz;
        DriftController {
            config,
            kp: 2.0 * config.damping * omega / sample_rate,
            ki: omega * omega / sample_rate,
            average: None,
            integral: 0.0,
        }
    }

    pub fn reset(&mut self) {
        self.average = None;
        self.integral = 0.0;
    }

    /// `fill_frames` is the ring fill seen by the consumer, `dt` the time since the last call in
    /// seconds. Returns the ratio relative to nominal (output rate over input rate): below 1 when
    /// the ring is too full, so the consumer eats input faster.
    pub fn update(&mut self, fill_frames: f32, dt: f32) -> f64 {
        let alpha = 1.0 - (-dt / self.config.fill_average_s).exp();
        let average = match self.average {
            Some(previous) => previous + alpha * (fill_frames - previous),
            None => fill_frames,
        };
        self.average = Some(average);

        let error = average - self.config.target_frames;
        let limit = self.config.max_correction;
        self.integral = (self.integral + self.ki * error * dt).clamp(-limit, limit);
        let correction = (self.kp * error + self.integral).clamp(-limit, limit);
        1.0 - f64::from(correction)
    }
}
