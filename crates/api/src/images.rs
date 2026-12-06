
pub const MAX_IMAGE_BYTES: usize = 20 * 1024 * 1024;
pub const BUILTIN_BRB_PNG: &[u8] = include_bytes!("../assets/brb.png");

const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageFormat {
    Png,
    Jpeg,
}

impl ImageFormat {
    pub fn from_content_type(value: &str) -> Option<ImageFormat> {
        match value.split(';').next()?.trim().to_ascii_lowercase().as_str() {
            "image/png" => Some(ImageFormat::Png),
            "image/jpeg" => Some(ImageFormat::Jpeg),
            _ => None,
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            ImageFormat::Png => "png",
            ImageFormat::Jpeg => "jpg",
        }
    }

    pub fn mime(self) -> &'static str {
        match self {
            ImageFormat::Png => "image/png",
            ImageFormat::Jpeg => "image/jpeg",
        }
    }

    pub fn matches_magic(self, bytes: &[u8]) -> bool {
        match self {
            ImageFormat::Png => bytes.starts_with(&PNG_SIGNATURE),
            ImageFormat::Jpeg => bytes.starts_with(&[0xFF, 0xD8, 0xFF]),
        }
    }

    pub fn dimensions(self, bytes: &[u8]) -> Option<(u32, u32)> {
        let (width, height) = match self {
            ImageFormat::Png => png_dimensions(bytes)?,
            ImageFormat::Jpeg => jpeg_dimensions(bytes)?,
        };
        (width > 0 && height > 0).then_some((width, height))
    }
}

fn be_u32(bytes: &[u8]) -> Option<u32> {
    Some(u32::from_be_bytes(bytes.get(..4)?.try_into().ok()?))
}

fn be_u16(bytes: &[u8]) -> Option<u16> {
    Some(u16::from_be_bytes(bytes.get(..2)?.try_into().ok()?))
}

/// The IHDR chunk comes first: signature, length, "IHDR", width, height.
fn png_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.get(12..16)? != b"IHDR" {
        return None;
    }
    Some((be_u32(bytes.get(16..)?)?, be_u32(bytes.get(20..)?)?))
}

/// Walks the marker segments up to the first start-of-frame one, which holds the size.
fn jpeg_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    let mut at = 2;
    loop {
        while *bytes.get(at)? != 0xFF {
            at += 1;
        }
        while *bytes.get(at)? == 0xFF {
            at += 1;
        }
        let marker = *bytes.get(at)?;
        at += 1;
        match marker {
            0xD9 | 0xDA => return None,
            0x00 | 0x01 | 0xD0..=0xD8 => continue,
            _ => {}
        }
        let length = usize::from(be_u16(bytes.get(at..)?)?);
        if length < 2 {
            return None;
        }
        let is_frame = (0xC0..=0xCF).contains(&marker) && !matches!(marker, 0xC4 | 0xC8 | 0xCC);
        if is_frame {
            let height = be_u16(bytes.get(at + 3..)?)?;
            let width = be_u16(bytes.get(at + 5..)?)?;
            return Some((u32::from(width), u32::from(height)));
        }
        at += length;
    }
}

pub fn query_param(query: Option<&str>, name: &str) -> Option<String> {
    let raw = query?.split('&').find_map(|pair| {
        let (key, value) = pair.split_once('=')?;
        (key == name).then_some(value)
    })?;
    let mut out = Vec::with_capacity(raw.len());
    let bytes = raw.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at] {
            b'%' => {
                let hex = raw.get(at + 1..at + 3)?;
                out.push(u8::from_str_radix(hex, 16).ok()?);
                at += 3;
            }
            b'+' => {
                out.push(b' ');
                at += 1;
            }
            other => {
                out.push(other);
                at += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

/// Ids made by `model::new_image_id`: hex digits only, so a path cannot escape the folder.
pub fn is_stored_image_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = PNG_SIGNATURE.to_vec();
        bytes.extend_from_slice(&13_u32.to_be_bytes());
        bytes.extend_from_slice(b"IHDR");
        bytes.extend_from_slice(&width.to_be_bytes());
        bytes.extend_from_slice(&height.to_be_bytes());
        bytes.extend_from_slice(&[8, 6, 0, 0, 0]);
        bytes
    }

    /// SOI, an APP0 segment, a DQT segment, then SOF0.
    fn jpeg(width: u16, height: u16, marker: u8) -> Vec<u8> {
        let mut bytes = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x04, 0x4A, 0x46, 0xFF, 0xDB, 0x00, 0x03, 0x00];
        bytes.extend_from_slice(&[0xFF, marker, 0x00, 0x0B, 8]);
        bytes.extend_from_slice(&height.to_be_bytes());
        bytes.extend_from_slice(&width.to_be_bytes());
        bytes.extend_from_slice(&[1, 1, 0x11, 0]);
        bytes
    }

    #[test]
    fn png_size_comes_from_ihdr() {
        assert_eq!(ImageFormat::Png.dimensions(&png(640, 360)), Some((640, 360)));
        assert_eq!(ImageFormat::Png.dimensions(&png(0, 360)), None);
        assert_eq!(ImageFormat::Png.dimensions(&png(1, 1)[..20]), None);
        assert_eq!(ImageFormat::Png.dimensions(BUILTIN_BRB_PNG), Some((1920, 1080)));
    }

    #[test]
    fn jpeg_size_comes_from_the_first_frame_header() {
        assert_eq!(ImageFormat::Jpeg.dimensions(&jpeg(800, 600, 0xC0)), Some((800, 600)));
        assert_eq!(ImageFormat::Jpeg.dimensions(&jpeg(1280, 720, 0xC2)), Some((1280, 720)));
        assert_eq!(ImageFormat::Jpeg.dimensions(&jpeg(0, 720, 0xC0)), None);
        assert_eq!(ImageFormat::Jpeg.dimensions(&jpeg(800, 600, 0xC0)[..20]), None);
        assert_eq!(ImageFormat::Jpeg.dimensions(&[0xFF, 0xD8, 0xFF, 0xD9]), None);
    }

    #[test]
    fn magic_bytes_and_content_types() {
        assert!(ImageFormat::Png.matches_magic(&png(1, 1)));
        assert!(!ImageFormat::Png.matches_magic(&jpeg(1, 1, 0xC0)));
        assert!(ImageFormat::Jpeg.matches_magic(&jpeg(1, 1, 0xC0)));
        assert!(!ImageFormat::Jpeg.matches_magic(b"GIF89a"));
        assert_eq!(ImageFormat::from_content_type("image/PNG; charset=x"), Some(ImageFormat::Png));
        assert_eq!(ImageFormat::from_content_type("image/jpeg"), Some(ImageFormat::Jpeg));
        assert_eq!(ImageFormat::from_content_type("image/gif"), None);
        assert_eq!(ImageFormat::from_content_type(""), None);
    }

    #[test]
    fn query_values_are_decoded() {
        assert_eq!(query_param(Some("name=My%20logo%C3%A9&x=1"), "name").as_deref(), Some("My logo\u{e9}"));
        assert_eq!(query_param(Some("x=1&name=a+b"), "name").as_deref(), Some("a b"));
        assert_eq!(query_param(Some("x=1"), "name"), None);
        assert_eq!(query_param(None, "name"), None);
        assert_eq!(query_param(Some("name=%zz"), "name"), None);
        assert_eq!(query_param(Some("name=%ff"), "name"), None);
    }

    #[test]
    fn stored_ids_cannot_escape_the_folder() {
        assert!(is_stored_image_id("0123abcdef"));
        for bad in ["", "../x", "a/b", "a.png", "builtin:brb", "zz"] {
            assert!(!is_stored_image_id(bad), "{bad}");
        }
    }
}
