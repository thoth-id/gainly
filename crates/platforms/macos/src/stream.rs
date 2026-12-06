//! Mapping between Core Audio buffer lists and interleaved stereo.

use std::slice;

use objc2_core_audio_types::{AudioBuffer, AudioBufferList};

use platform::CHANNELS;

/// # Safety
/// `list` must point to a valid `AudioBufferList` that outlives the returned slice.
pub(super) unsafe fn buffers<'a>(list: *const AudioBufferList) -> &'a [AudioBuffer] {
    // SAFETY: `mNumberBuffers` entries follow the header contiguously.
    unsafe { slice::from_raw_parts((*list).mBuffers.as_ptr(), (*list).mNumberBuffers as usize) }
}

fn total_channels(buffers: &[AudioBuffer]) -> usize {
    buffers.iter().map(|b| b.mNumberChannels as usize).sum()
}

fn buffer_frames(buffer: &AudioBuffer) -> usize {
    let channels = (buffer.mNumberChannels as usize).max(1);
    buffer.mDataByteSize as usize / (channels * size_of::<f32>())
}

/// Frames available in a buffer list (the shortest buffer).
///
/// # Safety
/// `list` must point to a valid `AudioBufferList`.
pub(super) unsafe fn frames_in(list: *const AudioBufferList) -> usize {
    unsafe { buffers(list) }.iter().map(buffer_frames).min().unwrap_or(0)
}

/// Copies the first two device channels (a mono device feeds both) into `out`, interleaved.
/// Handles one interleaved buffer or one buffer per channel.
///
/// # Safety
/// `list` must point to a valid input `AudioBufferList` of 32-bit float data.
pub(super) unsafe fn read_stereo(list: *const AudioBufferList, out: &mut [f32]) {
    out.fill(0.0);
    let bufs = unsafe { buffers(list) };
    let total = total_channels(bufs);
    let frames = (out.len() / CHANNELS).min(unsafe { frames_in(list) });
    let mut channel = 0;
    for buffer in bufs {
        let width = buffer.mNumberChannels as usize;
        if buffer.mData.is_null() || width == 0 {
            channel += width;
            continue;
        }
        // SAFETY: the buffer holds `frames * width` floats.
        let data = unsafe { slice::from_raw_parts(buffer.mData.cast::<f32>(), frames * width) };
        for c in 0..width {
            let target = channel + c;
            if target >= CHANNELS {
                break;
            }
            for (frame, sample) in data.chunks_exact(width).enumerate() {
                out[frame * CHANNELS + target] = sample[c];
            }
        }
        channel += width;
    }
    if total == 1 {
        for frame in out.chunks_exact_mut(CHANNELS) {
            frame[1] = frame[0];
        }
    }
}

/// Writes interleaved stereo into the output buffers: left and right to the first two device
/// channels, mono devices get the average, extra channels get silence. Frames past the end of
/// `stereo` are zeroed.
///
/// # Safety
/// `list` must point to a valid output `AudioBufferList` of 32-bit float data.
pub(super) unsafe fn write_stereo(list: *mut AudioBufferList, stereo: &[f32]) {
    let bufs = unsafe { buffers(list) };
    let total = total_channels(bufs);
    let mut channel = 0;
    for buffer in bufs {
        let width = buffer.mNumberChannels as usize;
        if buffer.mData.is_null() || width == 0 {
            channel += width;
            continue;
        }
        let frames = buffer_frames(buffer);
        // SAFETY: the buffer holds `frames * width` floats and is exclusively ours during the callback.
        let data = unsafe { slice::from_raw_parts_mut(buffer.mData.cast::<f32>(), frames * width) };
        for (frame, samples) in data.chunks_exact_mut(width).enumerate() {
            let source = stereo.get(frame * CHANNELS..frame * CHANNELS + CHANNELS);
            for (c, sample) in samples.iter_mut().enumerate() {
                *sample = match (source, total, channel + c) {
                    (Some(s), 1, _) => 0.5 * (s[0] + s[1]),
                    (Some(s), _, 0) => s[0],
                    (Some(s), _, 1) => s[1],
                    _ => 0.0,
                };
            }
        }
        channel += width;
    }
}

/// Zeroes every output buffer.
///
/// # Safety
/// `list` must point to a valid output `AudioBufferList`.
pub(super) unsafe fn silence(list: *mut AudioBufferList) {
    for buffer in unsafe { buffers(list) } {
        if !buffer.mData.is_null() {
            // SAFETY: `mDataByteSize` bytes are writable.
            unsafe { buffer.mData.cast::<u8>().write_bytes(0, buffer.mDataByteSize as usize) };
        }
    }
}
