//! App icon endpoint helpers: strict bundle ID check, the size query, and the disk cache, which
//! is keyed by bundle ID, size and app version so an app update renders a fresh icon.

use std::fs;
use std::path::Path;

use platform::AppIcons;

pub const DEFAULT_SIZE: u32 = 32;
/// 32 px for 1x screens, 64 px for 2x.
pub const SIZES: [u32; 2] = [32, 64];
pub const CACHE_CONTROL: &str = "private, max-age=3600";

const MAX_BUNDLE_ID_LEN: usize = 255;

/// Reverse-DNS characters only: dot-separated, non-empty segments of ASCII letters, digits, `-`
/// and `_`. Nothing that could leave the cache folder.
pub fn is_bundle_id(value: &str) -> bool {
    value.len() <= MAX_BUNDLE_ID_LEN
        && value.split('.').all(|segment| {
            !segment.is_empty() && segment.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        })
}

pub fn bundle_id_of(file: &str) -> Option<&str> {
    file.strip_suffix(".png").filter(|id| is_bundle_id(id))
}

/// The `size` query value: 32 when absent, none when it is not a supported size.
pub fn requested_size(query: Option<&str>) -> Option<u32> {
    let Some(value) = query.and_then(|q| q.split('&').find_map(|pair| pair.strip_prefix("size="))) else {
        return Some(DEFAULT_SIZE);
    };
    value.parse().ok().filter(|size| SIZES.contains(size))
}

fn cache_prefix(bundle_id: &str, size: u32) -> String {
    format!("{bundle_id}@{size}-")
}

/// `<bundleId>@<size>-<version>.png`. The version keeps letters, digits, `.` and `-`; `@` cannot
/// occur in a bundle ID, so one ID's files never match another's prefix.
pub fn cache_file_name(bundle_id: &str, size: u32, version: &str) -> String {
    let version: String =
        version.chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' { c } else { '_' }).collect();
    format!("{}{version}.png", cache_prefix(bundle_id, size))
}

fn is_stale(file_name: &str, bundle_id: &str, size: u32, current: &str) -> bool {
    file_name != current && file_name.starts_with(&cache_prefix(bundle_id, size))
}

/// The icon from the cache, rendered and stored first when the cache has none for the app's
/// current version. None when no app has this bundle ID.
pub fn load(source: &dyn AppIcons, dir: &Path, bundle_id: &str, size: u32) -> Option<Vec<u8>> {
    let version = source.version(bundle_id)?;
    let name = cache_file_name(bundle_id, size, &version);
    if let Ok(png) = fs::read(dir.join(&name)) {
        return Some(png);
    }
    let png = source.png(bundle_id, size)?;
    if let Err(error) = store(dir, bundle_id, size, &name, &png) {
        tracing::warn!(%error, bundle_id, "cannot cache the app icon");
    }
    Some(png)
}

fn store(dir: &Path, bundle_id: &str, size: u32, name: &str, png: &[u8]) -> std::io::Result<()> {
    fs::create_dir_all(dir)?;
    let partial = dir.join(format!("{name}.part"));
    fs::write(&partial, png)?;
    fs::rename(&partial, dir.join(name))?;
    for entry in fs::read_dir(dir)?.flatten() {
        if entry.file_name().to_str().is_some_and(|file| is_stale(file, bundle_id, size, name)) {
            let _ = fs::remove_file(entry.path());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;

    #[test]
    fn accepts_reverse_dns_bundle_ids() {
        for id in ["com.apple.Safari", "us.zoom.xos", "com.my-company.App_2", "Safari", "org.mozilla.firefox"] {
            assert!(is_bundle_id(id), "{id}");
        }
    }

    #[test]
    fn rejects_ids_that_could_leave_the_cache_folder() {
        for id in [
            "", ".", "..", "../etc/passwd", "com..apple", ".com.apple", "com.apple.", "a/b", "a\\b", "com.apple.Safari/../x",
            "com.apple@32", "com apple", "com.apple\0", "é.app", "%2e%2e",
        ] {
            assert!(!is_bundle_id(id), "{id:?}");
        }
        assert!(!is_bundle_id(&"a".repeat(256)));
    }

    #[test]
    fn file_segment_needs_the_png_extension() {
        assert_eq!(bundle_id_of("com.apple.Safari.png"), Some("com.apple.Safari"));
        assert_eq!(bundle_id_of("com.apple.Safari"), None);
        assert_eq!(bundle_id_of("..png"), None);
        assert_eq!(bundle_id_of(".png"), None);
        assert_eq!(bundle_id_of("a%2Fb.png"), None);
    }

    #[test]
    fn size_defaults_to_32_and_allows_only_32_and_64() {
        assert_eq!(requested_size(None), Some(32));
        assert_eq!(requested_size(Some("")), Some(32));
        assert_eq!(requested_size(Some("v=2")), Some(32));
        assert_eq!(requested_size(Some("size=32")), Some(32));
        assert_eq!(requested_size(Some("v=2&size=64")), Some(64));
        for query in ["size=", "size=16", "size=128", "size=abc", "size=-32", "size=064x"] {
            assert_eq!(requested_size(Some(query)), None, "{query}");
        }
    }

    #[test]
    fn cache_name_changes_with_id_size_and_version() {
        let base = cache_file_name("com.a.B", 32, "100 (1.2)");
        assert_eq!(base, "com.a.B@32-100__1.2_.png");
        assert_ne!(base, cache_file_name("com.a.B", 64, "100 (1.2)"));
        assert_ne!(base, cache_file_name("com.a.B", 32, "101 (1.2)"));
        assert_ne!(base, cache_file_name("com.a.C", 32, "100 (1.2)"));
        assert!(!cache_file_name("com.a.B", 32, "../../x").contains('/'));
    }

    #[test]
    fn only_other_versions_of_the_same_icon_are_stale() {
        let current = cache_file_name("com.a.B", 32, "2");
        assert!(is_stale(&cache_file_name("com.a.B", 32, "1"), "com.a.B", 32, &current));
        assert!(!is_stale(&current, "com.a.B", 32, &current));
        assert!(!is_stale(&cache_file_name("com.a.B", 64, "1"), "com.a.B", 32, &current));
        assert!(!is_stale(&cache_file_name("com.a.B.Helper", 32, "1"), "com.a.B", 32, &current));
    }

    struct Fake {
        version: AtomicU32,
        renders: AtomicU32,
    }

    impl Fake {
        fn new() -> Fake {
            Fake { version: AtomicU32::new(1), renders: AtomicU32::new(0) }
        }
    }

    impl AppIcons for Fake {
        fn version(&self, bundle_id: &str) -> Option<String> {
            (bundle_id == "com.a.B").then(|| self.version.load(Ordering::SeqCst).to_string())
        }

        fn png(&self, bundle_id: &str, _size: u32) -> Option<Vec<u8>> {
            self.renders.fetch_add(1, Ordering::SeqCst);
            (bundle_id == "com.a.B").then(|| format!("png-{}", self.version.load(Ordering::SeqCst)).into_bytes())
        }
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("app-icons-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn renders_once_per_version_and_drops_the_old_file() {
        let dir = temp_dir("cache");
        let fake = Fake::new();
        assert_eq!(load(&fake, &dir, "com.a.B", 32), Some(b"png-1".to_vec()));
        assert_eq!(load(&fake, &dir, "com.a.B", 32), Some(b"png-1".to_vec()));
        assert_eq!(fake.renders.load(Ordering::SeqCst), 1);
        assert_eq!(load(&fake, &dir, "com.a.B", 64), Some(b"png-1".to_vec()));
        assert_eq!(fake.renders.load(Ordering::SeqCst), 2);

        fake.version.store(2, Ordering::SeqCst);
        assert_eq!(load(&fake, &dir, "com.a.B", 32), Some(b"png-2".to_vec()));
        assert_eq!(fake.renders.load(Ordering::SeqCst), 3);
        let mut files: Vec<String> =
            fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        files.sort();
        assert_eq!(files, ["com.a.B@32-2.png", "com.a.B@64-1.png"]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn unknown_app_is_none_and_leaves_no_file() {
        let dir = temp_dir("unknown");
        let fake = Fake::new();
        assert_eq!(load(&fake, &dir, "com.x.Y", 32), None);
        assert!(!dir.exists());
    }
}
