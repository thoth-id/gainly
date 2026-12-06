//! Sound upload helpers: the audio format from the first bytes (the header alone is not
//! trusted), the stored file extension and the content types each format may arrive with.

pub const MAX_SOUND_BYTES: usize = 20 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoundFormat {
    Wav,
    Aiff,
    Mp3,
    Mp4Audio,
    Aac,
    Caf,
}

impl SoundFormat {
    pub fn from_content_type(value: &str) -> Option<SoundFormat> {
        match value.split(';').next()?.trim().to_ascii_lowercase().as_str() {
            "audio/wav" | "audio/x-wav" => Some(SoundFormat::Wav),
            "audio/aiff" => Some(SoundFormat::Aiff),
            "audio/mpeg" => Some(SoundFormat::Mp3),
            "audio/mp4" | "audio/x-m4a" => Some(SoundFormat::Mp4Audio),
            "audio/aac" => Some(SoundFormat::Aac),
            "audio/x-caf" => Some(SoundFormat::Caf),
            _ => None,
        }
    }

    pub fn sniff(bytes: &[u8]) -> Option<SoundFormat> {
        let tag = |at: usize, text: &[u8]| bytes.get(at..at + text.len()) == Some(text);
        if tag(0, b"RIFF") && tag(8, b"WAVE") {
            Some(SoundFormat::Wav)
        } else if tag(0, b"FORM") && (tag(8, b"AIFF") || tag(8, b"AIFC")) {
            Some(SoundFormat::Aiff)
        } else if tag(0, b"caff") {
            Some(SoundFormat::Caf)
        } else if tag(4, b"ftyp") {
            Some(SoundFormat::Mp4Audio)
        } else if tag(0, b"ID3") {
            Some(SoundFormat::Mp3)
        } else if let [0xFF, second, ..] = bytes {
            // Frame sync: ADTS has layer bits 00, MPEG audio has layer 1 to 3.
            if second & 0xF6 == 0xF0 {
                Some(SoundFormat::Aac)
            } else if second & 0xE0 == 0xE0 && (second >> 1) & 0b11 != 0 {
                Some(SoundFormat::Mp3)
            } else {
                None
            }
        } else {
            None
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            SoundFormat::Wav => "wav",
            SoundFormat::Aiff => "aiff",
            SoundFormat::Mp3 => "mp3",
            SoundFormat::Mp4Audio => "m4a",
            SoundFormat::Aac => "aac",
            SoundFormat::Caf => "caf",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn riff(kind: &[u8; 4]) -> Vec<u8> {
        [b"RIFF".as_slice(), &[0; 4], kind, &[0; 8]].concat()
    }

    #[test]
    fn formats_are_recognized_from_their_first_bytes() {
        assert_eq!(SoundFormat::sniff(&riff(b"WAVE")), Some(SoundFormat::Wav));
        assert_eq!(SoundFormat::sniff(&riff(b"AVI ")), None);
        assert_eq!(SoundFormat::sniff(&[b"FORM".as_slice(), &[0; 4], b"AIFF"].concat()), Some(SoundFormat::Aiff));
        assert_eq!(SoundFormat::sniff(&[b"FORM".as_slice(), &[0; 4], b"AIFC"].concat()), Some(SoundFormat::Aiff));
        assert_eq!(SoundFormat::sniff(&[b"FORM".as_slice(), &[0; 4], b"8SVX"].concat()), None);
        assert_eq!(SoundFormat::sniff(b"caff\x00\x01\x00\x00"), Some(SoundFormat::Caf));
        assert_eq!(SoundFormat::sniff(b"\x00\x00\x00\x20ftypM4A "), Some(SoundFormat::Mp4Audio));
        assert_eq!(SoundFormat::sniff(b"ID3\x04\x00\x00"), Some(SoundFormat::Mp3));
        assert_eq!(SoundFormat::sniff(&[0xFF, 0xFB, 0x90, 0x00]), Some(SoundFormat::Mp3));
        assert_eq!(SoundFormat::sniff(&[0xFF, 0xF1, 0x50, 0x80]), Some(SoundFormat::Aac));
        assert_eq!(SoundFormat::sniff(&[0xFF, 0xD8, 0xFF, 0xE0]), None, "a JPEG is not audio");
        assert_eq!(SoundFormat::sniff(b"\x89PNG\r\n\x1a\n"), None);
        assert_eq!(SoundFormat::sniff(b""), None);
        assert_eq!(SoundFormat::sniff(b"RIFF"), None);
    }

    #[test]
    fn content_types_map_to_formats() {
        for (value, format) in [
            ("audio/wav", SoundFormat::Wav),
            ("audio/x-wav", SoundFormat::Wav),
            ("audio/AIFF", SoundFormat::Aiff),
            ("audio/mpeg; x=y", SoundFormat::Mp3),
            ("audio/mp4", SoundFormat::Mp4Audio),
            ("audio/x-m4a", SoundFormat::Mp4Audio),
            ("audio/aac", SoundFormat::Aac),
            ("audio/x-caf", SoundFormat::Caf),
        ] {
            assert_eq!(SoundFormat::from_content_type(value), Some(format), "{value}");
        }
        for value in ["", "audio/ogg", "video/mp4", "image/png", "application/octet-stream"] {
            assert_eq!(SoundFormat::from_content_type(value), None, "{value}");
        }
    }
}
