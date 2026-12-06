use std::sync::Arc;

use assert_no_alloc::assert_no_alloc;

use crate::bridge::{BridgeConfig, bridge};
use crate::engine::{Command, engine};
use crate::frames::{CHANNELS, SAMPLE_RATE, peak};
use crate::params::{Mix, SOUNDBOARD_SLOT};
use crate::soundboard::{PlayMode, SoundCommand};

const PRODUCER_BLOCK: usize = 512;
const CONSUMER_BLOCK: usize = 480;
const SETTLE_SECONDS: f64 = 120.0;
const SIMULATED_SECONDS: f64 = 3600.0;
const TARGET_FRAMES: usize = 1152;

fn tone(frames: usize) -> Vec<f32> {
    (0..frames)
        .flat_map(|i| {
            let v = (i as f32 * 0.07).sin() * 0.5;
            [v, v]
        })
        .collect()
}

fn loudest(samples: &[f32]) -> f32 {
    let [left, right] = peak(samples);
    left.max(right)
}

/// Producer and consumer run on clocks `producer_ppm` and `consumer_ppm` away from nominal,
/// in bursts of different sizes like two real devices.
fn simulate_drift(producer_ppm: f64, consumer_ppm: f64) {
    let config = BridgeConfig {
        engine_rate: f64::from(SAMPLE_RATE),
        capacity_frames: 8192,
        target_frames: TARGET_FRAMES,
        nominal_ratio: 1.0,
        resample: true,
    };
    let (mut producer, mut consumer, stats) = bridge(&config).unwrap();
    let rate = f64::from(SAMPLE_RATE);
    let producer_period = PRODUCER_BLOCK as f64 / (rate * (1.0 + producer_ppm * 1e-6));
    let consumer_period = CONSUMER_BLOCK as f64 / (rate * (1.0 + consumer_ppm * 1e-6));
    let input = tone(PRODUCER_BLOCK);
    let mut output = vec![0.0_f32; CONSUMER_BLOCK * CHANNELS];

    let (mut next_producer, mut next_consumer) = (0.0_f64, consumer_period * 0.37);
    let mut settled_at = None;
    let (mut min_fill, mut max_fill) = (u32::MAX, 0_u32);
    let mut last_output_peak = 0.0_f32;
    let (mut ratio_sum, mut ratio_count, mut ratio_worst) = (0.0_f64, 0_u64, 0.0_f64);
    let expected = (1.0 + consumer_ppm * 1e-6) / (1.0 + producer_ppm * 1e-6);

    while next_consumer < SIMULATED_SECONDS {
        if next_producer <= next_consumer {
            producer.push(&input);
            next_producer += producer_period;
            continue;
        }
        consumer.read(&mut output);
        let snapshot = stats.snapshot();
        if next_consumer >= SETTLE_SECONDS {
            let (underruns, overruns) = *settled_at.get_or_insert((snapshot.underruns, snapshot.overruns));
            assert_eq!(snapshot.underruns, underruns, "underrun at t={next_consumer:.1}s");
            assert_eq!(snapshot.overruns, overruns, "overrun at t={next_consumer:.1}s");
            min_fill = min_fill.min(snapshot.fill_frames);
            max_fill = max_fill.max(snapshot.fill_frames);
            last_output_peak = loudest(&output);
            ratio_sum += snapshot.ratio;
            ratio_count += 1;
            ratio_worst = ratio_worst.max((snapshot.ratio - expected).abs());
        }
        next_consumer += consumer_period;
    }

    let margin = (PRODUCER_BLOCK + CONSUMER_BLOCK) as u32;
    let target = TARGET_FRAMES as u32;
    assert!(min_fill + margin >= target, "fill dipped to {min_fill}");
    assert!(max_fill <= target + margin, "fill rose to {max_fill}");
    assert!(last_output_peak > 0.1, "output went silent");
    let mean_ratio = ratio_sum / ratio_count as f64;
    assert!((mean_ratio - expected).abs() < 20e-6, "mean ratio {mean_ratio} expected {expected}");
    assert!(ratio_worst < 500e-6, "ratio swung {ratio_worst} away from {expected}");
}

#[test]
fn drift_consumer_slow_producer_fast() {
    simulate_drift(300.0, -300.0);
}

#[test]
fn drift_consumer_fast_producer_slow() {
    simulate_drift(-300.0, 300.0);
}

#[test]
fn drift_matched_clocks_stay_unity() {
    simulate_drift(0.0, 0.0);
}

fn config(resample: bool) -> BridgeConfig {
    BridgeConfig {
        engine_rate: f64::from(SAMPLE_RATE),
        capacity_frames: 8192,
        target_frames: 512,
        nominal_ratio: 1.0,
        resample,
    }
}

#[test]
fn process_is_allocation_free_including_bridge_swaps() {
    let (mut engine, mut handle) = engine();
    let (mut mic_in, mic_out, _) = bridge(&config(true)).unwrap();
    let (personal_in, mut personal_out, _) = bridge(&config(true)).unwrap();
    let (stream_in, mut stream_out, _) = bridge(&config(false)).unwrap();
    let (mut spare_in, spare_out, _) = bridge(&config(true)).unwrap();
    assert!(handle.send(Command::SetInput(0, Some(Box::new(mic_out)))).is_ok());
    assert!(handle.send(Command::SetPersonal(Some(Box::new(personal_in)))).is_ok());
    assert!(handle.send(Command::SetStream(Some(Box::new(stream_in)))).is_ok());
    for mix in Mix::ALL {
        handle.shared().params.set_target(0, mix, 1.0);
    }

    let block = tone(256);
    let mut chat = vec![0.0_f32; 256 * CHANNELS];
    let mut personal = vec![0.0_f32; 256 * CHANNELS];
    let mut stream = vec![0.0_f32; 256 * CHANNELS];
    mic_in.push(&tone(1024));
    spare_in.push(&tone(1024));
    let mut spare_out = Some(spare_out);

    for i in 0..300 {
        if i == 150 {
            let replacement = spare_out.take().map(Box::new);
            assert!(handle.send(Command::SetInput(0, replacement)).is_ok());
        }
        assert_no_alloc(|| {
            mic_in.push(&block);
            spare_in.push(&block);
            engine.process(&mut chat);
        });
        personal_out.read(&mut personal);
        stream_out.read(&mut stream);
    }

    assert!(loudest(&chat) > 0.1, "mic did not reach the chat mix");
    assert!(loudest(&personal) > 0.1, "mic did not reach the personal bridge");
    assert!(loudest(&stream) > 0.1, "mic did not reach the stream bridge");
    handle.collect_retired();
}

#[test]
fn muted_send_is_silent_and_meters_report_levels() {
    let (mut engine, mut handle) = engine();
    let (mut mic_in, mic_out, _) = bridge(&config(false)).unwrap();
    assert!(handle.send(Command::SetInput(3, Some(Box::new(mic_out)))).is_ok());
    handle.shared().params.set_target(3, Mix::Personal, 1.0);
    handle.shared().params.set_send_gain(3, Mix::Personal, 0.5);

    let mut chat = vec![0.0_f32; 256 * CHANNELS];
    for _ in 0..20 {
        mic_in.push(&tone(256));
        engine.process(&mut chat);
    }
    assert_eq!(loudest(&chat), 0.0, "chat send has no gain");
    let shared = handle.shared();
    let input = shared.meters.take_channel(3)[0];
    assert!(input > 0.1);
    let send = shared.meters.take_send(3, Mix::Personal)[0];
    assert!((send - input * 0.5).abs() < 1e-6, "send meter is the input peak times the send gain");
    assert!(shared.meters.take_mix(Mix::Personal)[0] > 0.1);
    assert_eq!(shared.meters.take_mix(Mix::Chat), [0.0, 0.0]);
    assert_eq!(shared.meters.take_channel(4), [0.0, 0.0]);
    assert_eq!(shared.meters.take_send(3, Mix::Chat), [0.0, 0.0], "muted send meter is silent");
}

/// Feeds the mic into all three mixes at the given gains and returns the loudest sample each
/// output received once the ramps have settled: the chat device, the personal device, the stream device.
fn listened_levels(mix_gains: [f32; 3], monitor: [f32; 3]) -> [f32; 3] {
    let (mut engine, mut handle) = engine();
    let (mut mic_in, mic_out, _) = bridge(&config(false)).unwrap();
    let (personal_in, mut personal_out, _) = bridge(&config(false)).unwrap();
    let (stream_in, mut stream_out, _) = bridge(&config(false)).unwrap();
    assert!(handle.send(Command::SetInput(0, Some(Box::new(mic_out)))).is_ok());
    assert!(handle.send(Command::SetPersonal(Some(Box::new(personal_in)))).is_ok());
    assert!(handle.send(Command::SetStream(Some(Box::new(stream_in)))).is_ok());
    for mix in Mix::ALL {
        handle.shared().params.set_target(0, mix, mix_gains[mix as usize]);
        handle.shared().params.set_monitor_gain(mix, monitor[mix as usize]);
    }
    let mut chat = vec![0.0_f32; 256 * CHANNELS];
    let mut personal = vec![0.0_f32; 256 * CHANNELS];
    let mut stream = vec![0.0_f32; 256 * CHANNELS];
    for _ in 0..20 {
        mic_in.push(&tone(256));
        assert_no_alloc(|| engine.process(&mut chat));
        personal_out.read(&mut personal);
        stream_out.read(&mut stream);
    }
    [loudest(&chat), loudest(&personal), loudest(&stream)]
}

#[test]
fn the_personal_device_plays_the_listened_mix_and_the_others_are_untouched() {
    let gains = [1.0, 0.5, 0.25];
    let [chat, personal, stream] = listened_levels(gains, [1.0, 0.0, 0.0]);
    assert!((chat - 0.25).abs() < 0.02 && (stream - 0.125).abs() < 0.02 && personal > 0.4, "personal: {personal}");

    let [chat, personal, stream] = listened_levels(gains, [0.0, 0.8, 0.0]);
    assert!((chat - 0.25).abs() < 0.02, "chat device keeps the chat mix");
    assert!((stream - 0.125).abs() < 0.02, "stream device keeps the stream mix");
    assert!((personal - chat * 0.8).abs() < 0.02, "headphones play chat at the monitor level, got {personal}");

    let [_, personal, stream] = listened_levels(gains, [0.0, 0.0, 1.0]);
    assert!((personal - stream).abs() < 0.02, "headphones play stream, got {personal}");

    let [chat, personal, stream] = listened_levels(gains, [0.0; 3]);
    assert_eq!(personal, 0.0, "none is silent");
    assert!(chat > 0.2 && stream > 0.1);
}

#[test]
fn the_personal_mix_meter_stays_live_while_another_mix_is_listened() {
    let (mut engine, mut handle) = engine();
    let (mut mic_in, mic_out, _) = bridge(&config(false)).unwrap();
    assert!(handle.send(Command::SetInput(0, Some(Box::new(mic_out)))).is_ok());
    for mix in Mix::ALL {
        handle.shared().params.set_target(0, mix, 1.0);
    }
    for mix in [Mix::Personal, Mix::Stream] {
        handle.shared().params.set_monitor_gain(mix, 0.0);
    }
    handle.shared().params.set_monitor_gain(Mix::Chat, 1.0);
    let mut chat = vec![0.0_f32; 256 * CHANNELS];
    for _ in 0..20 {
        mic_in.push(&tone(256));
        engine.process(&mut chat);
    }
    assert!(handle.shared().meters.take_mix(Mix::Personal)[0] > 0.1);
}

#[test]
fn switching_the_listened_mix_ramps_without_a_step() {
    let (mut engine, mut handle) = engine();
    let (mut mic_in, mic_out, _) = bridge(&config(false)).unwrap();
    let (personal_in, mut personal_out, _) = bridge(&config(false)).unwrap();
    assert!(handle.send(Command::SetInput(0, Some(Box::new(mic_out)))).is_ok());
    assert!(handle.send(Command::SetPersonal(Some(Box::new(personal_in)))).is_ok());
    let params = &handle.shared().params;
    for mix in Mix::ALL {
        params.set_target(0, mix, 1.0);
    }
    let mut chat = vec![0.0_f32; 256 * CHANNELS];
    let mut out = vec![0.0_f32; 256 * CHANNELS];
    let dc = vec![0.5_f32; 4096 * CHANNELS];
    mic_in.push(&dc);
    for _ in 0..10 {
        engine.process(&mut chat);
        personal_out.read(&mut out);
    }
    params.set_monitor_gain(Mix::Personal, 0.0);
    mic_in.push(&dc);
    engine.process(&mut chat);
    personal_out.read(&mut out);
    let largest_step = out.chunks_exact(2).map(|f| f[0]).collect::<Vec<_>>().windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0_f32, f32::max);
    assert!(largest_step < 0.5 / 256.0 * 1.5, "step of {largest_step}");
}

#[test]
fn soundboard_reaches_the_mixes_and_never_allocates_on_the_io_thread() {
    let (mut engine, handle) = engine();
    let shared = Arc::clone(handle.shared());
    for mix in Mix::ALL {
        shared.params.set_target(SOUNDBOARD_SLOT, mix, 1.0);
        shared.params.set_send_gain(SOUNDBOARD_SLOT, mix, 1.0);
    }
    let clip: Arc<[f32]> = tone(2000).into();
    let send = |command| assert!(shared.sounds.lock().unwrap().send(command).is_ok());
    let mut chat = vec![0.0_f32; 256 * CHANNELS];

    for _ in 0..3 {
        assert_no_alloc(|| engine.process(&mut chat));
    }
    assert_eq!(loudest(&chat), 0.0, "silent until a sound plays");
    send(SoundCommand::Play { sound: 7, clip: Arc::clone(&clip), gain: 1.0, mode: PlayMode::Overlap });
    for _ in 0..2 {
        assert_no_alloc(|| engine.process(&mut chat));
    }
    assert!(loudest(&chat) > 0.1, "sound did not reach the chat mix");
    assert!(shared.playing.position(7).is_some());
    assert!(shared.meters.take_channel(SOUNDBOARD_SLOT)[0] > 0.1);
    assert!(shared.meters.take_send(SOUNDBOARD_SLOT, Mix::Stream)[0] > 0.1);

    send(SoundCommand::StopAll);
    for _ in 0..4 {
        assert_no_alloc(|| engine.process(&mut chat));
    }
    assert_eq!(shared.playing.position(7), None);
    assert_eq!(loudest(&chat), 0.0);
    shared.sounds.lock().unwrap().collect_retired();
    assert_eq!(Arc::strong_count(&clip), 1);
}

#[test]
fn a_clip_that_ends_on_its_own_is_returned_for_freeing() {
    let (mut engine, handle) = engine();
    let shared = Arc::clone(handle.shared());
    let clip: Arc<[f32]> = tone(300).into();
    assert!(shared.sounds.lock().unwrap().send(SoundCommand::Play { sound: 0, clip: Arc::clone(&clip), gain: 1.0, mode: PlayMode::Overlap }).is_ok());
    let mut chat = vec![0.0_f32; 256 * CHANNELS];
    for _ in 0..3 {
        assert_no_alloc(|| engine.process(&mut chat));
    }
    assert_eq!(shared.playing.position(0), None);
    shared.sounds.lock().unwrap().collect_retired();
    assert_eq!(Arc::strong_count(&clip), 1);
}
