//! `GET /artwork/<id>`: cover images the core saved for the Now Playing page (ADR-0031).

use std::path::Path;

/// The files are named after a content hash, so an id is a short run of hex digits.
const MAX_ID_LEN: usize = 64;

/// `<id>.jpg` or `<id>.png` of the path segment, when the id is lowercase hex. Nothing that could
/// leave the artwork folder.
pub fn id_of(file: &str) -> Option<&str> {
    let id = file.strip_suffix(".jpg").or_else(|| file.strip_suffix(".png")).unwrap_or(file);
    (!id.is_empty() && id.len() <= MAX_ID_LEN && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))).then_some(id)
}

pub fn load(dir: &Path, id: &str) -> Option<(&'static str, Vec<u8>)> {
    [("jpg", "image/jpeg"), ("png", "image/png")]
        .into_iter()
        .find_map(|(extension, mime)| Some((mime, std::fs::read(dir.join(format!("{id}.{extension}"))).ok()?)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_lowercase_hex_with_an_optional_image_extension() {
        assert_eq!(id_of("ad65fb1e693d877a"), Some("ad65fb1e693d877a"));
        assert_eq!(id_of("ad65fb1e693d877a.jpg"), Some("ad65fb1e693d877a"));
        for bad in ["", ".jpg", "..", "../a", "a/b", "AD65", "xyz", "a.b", "a%2e", &"a".repeat(65)] {
            assert_eq!(id_of(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn loads_either_extension_and_nothing_else() {
        let dir = std::env::temp_dir().join(format!("app-api-artwork-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("ab01.png"), b"png").unwrap();
        std::fs::write(dir.join("cd02.jpg"), b"jpg").unwrap();
        assert_eq!(load(&dir, "ab01"), Some(("image/png", b"png".to_vec())));
        assert_eq!(load(&dir, "cd02"), Some(("image/jpeg", b"jpg".to_vec())));
        assert_eq!(load(&dir, "ef03"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
