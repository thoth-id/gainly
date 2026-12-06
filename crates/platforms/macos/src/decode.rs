//! Audio file decoding with AudioToolbox's ExtAudioFile, which reads wav, aiff, mp3, m4a, aac
//! and caf and converts them to the client format we ask for: stereo `f32` at the engine rate.

use std::ffi::c_void;
use std::path::Path;
use std::ptr;

use platform::{AudioDecoder, CHANNELS, DECODED_SAMPLE_RATE, DecodedAudio, PlatformError, Result};
use objc2_core_audio_types::{
    AudioBuffer, AudioBufferList, AudioStreamBasicDescription, kAudioFormatFlagIsFloat, kAudioFormatFlagIsPacked,
    kAudioFormatLinearPCM,
};
use objc2_core_foundation::CFURL;

type OsStatus = i32;
type ExtAudioFileRef = *mut c_void;

const PROPERTY_FILE_FORMAT: u32 = u32::from_be_bytes(*b"ffmt");
const PROPERTY_FILE_LENGTH: u32 = u32::from_be_bytes(*b"#frm");
const PROPERTY_CLIENT_FORMAT: u32 = u32::from_be_bytes(*b"cfmt");

const READ_FRAMES: u32 = 8192;

#[link(name = "AudioToolbox", kind = "framework")]
unsafe extern "C" {
    fn ExtAudioFileOpenURL(url: *const CFURL, file: *mut ExtAudioFileRef) -> OsStatus;
    fn ExtAudioFileGetProperty(file: ExtAudioFileRef, property: u32, size: *mut u32, data: *mut c_void) -> OsStatus;
    fn ExtAudioFileSetProperty(file: ExtAudioFileRef, property: u32, size: u32, data: *const c_void) -> OsStatus;
    fn ExtAudioFileRead(file: ExtAudioFileRef, frames: *mut u32, data: *mut AudioBufferList) -> OsStatus;
    fn ExtAudioFileDispose(file: ExtAudioFileRef) -> OsStatus;
}

struct OpenFile(ExtAudioFileRef);

impl Drop for OpenFile {
    fn drop(&mut self) {
        // SAFETY: `self.0` came from a successful `ExtAudioFileOpenURL` and is disposed once.
        unsafe { ExtAudioFileDispose(self.0) };
    }
}

impl OpenFile {
    fn open(path: &Path) -> Result<OpenFile> {
        let url = CFURL::from_file_path(path).ok_or_else(|| PlatformError::NotFound(path.display().to_string()))?;
        let mut file: ExtAudioFileRef = ptr::null_mut();
        // SAFETY: `url` is a valid CFURL for the call and `file` is a valid out pointer.
        let status = unsafe { ExtAudioFileOpenURL(&*url, &mut file) };
        if status != 0 || file.is_null() {
            return Err(PlatformError::Failed("the file is not a supported audio format".to_string()));
        }
        Ok(OpenFile(file))
    }

    /// Reads a property into `value`, which only gives the type its size and a place to land.
    fn property<T: Copy>(&self, property: u32, mut value: T) -> Option<T> {
        let mut size = size_of::<T>() as u32;
        // SAFETY: `value` is valid for `size` bytes, and the property is one whose data is a `T`.
        let status = unsafe { ExtAudioFileGetProperty(self.0, property, &mut size, ptr::from_mut(&mut value).cast()) };
        (status == 0).then_some(value)
    }

    fn set_client_format(&self, format: &AudioStreamBasicDescription) -> Result<()> {
        // SAFETY: `format` is a valid ASBD for the size passed.
        let status = unsafe {
            ExtAudioFileSetProperty(
                self.0,
                PROPERTY_CLIENT_FORMAT,
                size_of::<AudioStreamBasicDescription>() as u32,
                ptr::from_ref(format).cast(),
            )
        };
        if status == 0 { Ok(()) } else { Err(PlatformError::Failed(format!("cannot convert the audio (status {status})"))) }
    }

    fn read(&self, buffer: &mut [f32], frames: u32) -> Result<u32> {
        assert!(buffer.len() >= frames as usize * CHANNELS);
        let mut list = AudioBufferList {
            mNumberBuffers: 1,
            mBuffers: [AudioBuffer {
                mNumberChannels: CHANNELS as u32,
                mDataByteSize: frames * CHANNELS as u32 * size_of::<f32>() as u32,
                mData: buffer.as_mut_ptr().cast(),
            }],
        };
        let mut read = frames;
        // SAFETY: the list describes one buffer inside `buffer`, large enough for `frames` stereo
        // frames (asserted above); the file writes at most that many.
        let status = unsafe { ExtAudioFileRead(self.0, &mut read, &mut list) };
        if status == 0 { Ok(read) } else { Err(PlatformError::Failed(format!("the audio could not be read (status {status})"))) }
    }
}

fn client_format() -> AudioStreamBasicDescription {
    let bytes_per_frame = (CHANNELS * size_of::<f32>()) as u32;
    AudioStreamBasicDescription {
        mSampleRate: f64::from(DECODED_SAMPLE_RATE),
        mFormatID: kAudioFormatLinearPCM,
        mFormatFlags: kAudioFormatFlagIsFloat | kAudioFormatFlagIsPacked,
        mBytesPerPacket: bytes_per_frame,
        mFramesPerPacket: 1,
        mBytesPerFrame: bytes_per_frame,
        mChannelsPerFrame: CHANNELS as u32,
        mBitsPerChannel: 32,
        mReserved: 0,
    }
}

fn too_long(max_frames: usize) -> PlatformError {
    PlatformError::Failed(format!("the clip is longer than {} seconds", max_frames / DECODED_SAMPLE_RATE as usize))
}

#[derive(Clone, Copy, Debug, Default)]
pub struct MacAudioDecoder;

impl AudioDecoder for MacAudioDecoder {
    fn decode(&self, path: &Path, max_frames: usize) -> Result<DecodedAudio> {
        let file = OpenFile::open(path)?;
        let source = file.property(PROPERTY_FILE_FORMAT, client_format());
        let length = file.property(PROPERTY_FILE_LENGTH, 0_i64);
        let expected = match (source, length) {
            (Some(format), Some(length)) if format.mSampleRate > 0.0 && length > 0 => {
                let seconds = length as f64 / format.mSampleRate;
                if seconds * f64::from(DECODED_SAMPLE_RATE) > max_frames as f64 {
                    return Err(too_long(max_frames));
                }
                (seconds * f64::from(DECODED_SAMPLE_RATE)).ceil() as usize
            }
            _ => 0,
        };
        file.set_client_format(&client_format())?;

        let mut samples: Vec<f32> = Vec::with_capacity((expected + READ_FRAMES as usize).min(max_frames) * CHANNELS);
        let mut chunk = vec![0.0_f32; READ_FRAMES as usize * CHANNELS];
        loop {
            let read = file.read(&mut chunk, READ_FRAMES)? as usize;
            if read == 0 {
                break;
            }
            if samples.len() / CHANNELS + read > max_frames {
                return Err(too_long(max_frames));
            }
            samples.extend_from_slice(&chunk[..read * CHANNELS]);
        }
        if samples.is_empty() {
            return Err(PlatformError::Failed("the file has no audio".to_string()));
        }
        Ok(DecodedAudio { samples })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_file(name: &str, bytes: &[u8]) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!("app-decode-{name}-{}", std::process::id()));
        std::fs::write(&path, bytes).unwrap();
        path
    }

    /// A 16-bit PCM wav with `frames` frames of a 440 Hz sine.
    fn wav(rate: u32, channels: u16, frames: u32) -> Vec<u8> {
        let data_len = frames * u32::from(channels) * 2;
        let mut bytes = b"RIFF".to_vec();
        bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16_u32.to_le_bytes());
        bytes.extend_from_slice(&1_u16.to_le_bytes());
        bytes.extend_from_slice(&channels.to_le_bytes());
        bytes.extend_from_slice(&rate.to_le_bytes());
        bytes.extend_from_slice(&(rate * u32::from(channels) * 2).to_le_bytes());
        bytes.extend_from_slice(&(channels * 2).to_le_bytes());
        bytes.extend_from_slice(&16_u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&data_len.to_le_bytes());
        for i in 0..frames {
            let value = ((i as f32 * 440.0 * std::f32::consts::TAU / rate as f32).sin() * 16_000.0) as i16;
            for _ in 0..channels {
                bytes.extend_from_slice(&value.to_le_bytes());
            }
        }
        bytes
    }

    #[test]
    fn a_mono_wav_becomes_stereo_at_the_engine_rate() {
        let path = temp_file("mono.wav", &wav(24_000, 1, 12_000));
        let audio = MacAudioDecoder.decode(&path, 48_000 * 60).unwrap();
        let _ = std::fs::remove_file(&path);
        let frames = audio.frames();
        assert!((frames as i64 - 24_000).abs() < 64, "0.5 s at 48 kHz, got {frames} frames");
        let peak = audio.samples.iter().fold(0.0_f32, |m, s| m.max(s.abs()));
        assert!(peak > 0.3 && peak < 0.6, "peak {peak}");
        assert!(audio.samples.chunks_exact(2).all(|f| (f[0] - f[1]).abs() < 1e-6), "mono is copied to both sides");
    }

    #[test]
    fn a_stereo_wav_at_the_engine_rate_keeps_its_length() {
        let path = temp_file("stereo.wav", &wav(48_000, 2, 4_800));
        let audio = MacAudioDecoder.decode(&path, 48_000 * 60).unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!(audio.frames(), 4_800);
    }

    #[test]
    fn a_clip_over_the_limit_is_refused() {
        let path = temp_file("long.wav", &wav(48_000, 1, 48_000));
        let result = MacAudioDecoder.decode(&path, 24_000);
        let _ = std::fs::remove_file(&path);
        assert!(matches!(result, Err(PlatformError::Failed(message)) if message.contains("longer than")));
    }

    #[test]
    fn data_that_is_not_audio_is_refused() {
        let path = temp_file("noise.wav", b"this is not audio at all, just some text bytes");
        let result = MacAudioDecoder.decode(&path, 48_000 * 60);
        let _ = std::fs::remove_file(&path);
        assert!(result.is_err());
        assert!(MacAudioDecoder.decode(Path::new("/nonexistent/clip.wav"), 48_000).is_err());
    }
}
