//! Uploaded image files: `<support>/images/<id>.png|jpg`. The API writes them; the state lists
//! them. This module reads them for image sources and removes the ones the state dropped.

use std::fs;
use std::path::Path;

use control::BUILTIN_BRB_PNG;
use model::{BUILTIN_BRB_IMAGE_ID, State};

use control::files;

const EXTENSIONS: [&str; 2] = ["png", "jpg"];

pub(crate) fn load(dir: &Path, id: &str) -> Option<Vec<u8>> {
    if id == BUILTIN_BRB_IMAGE_ID {
        return Some(BUILTIN_BRB_PNG.to_vec());
    }
    EXTENSIONS.iter().find_map(|ext| fs::read(dir.join(format!("{id}.{ext}"))).ok())
}

pub(crate) fn remove_files(dir: &Path, id: &str) {
    for ext in EXTENSIONS {
        files::remove_file(&dir.join(format!("{id}.{ext}")), "image");
    }
}

/// Deletes every file in `dir` that the state no longer lists, such as uploads that were never
/// registered or images removed while the app was not running. Returns how many it removed.
pub fn remove_unreferenced(dir: &Path, state: &State) -> usize {
    files::remove_unreferenced(dir, "image", |path| {
        path.file_stem().and_then(|s| s.to_str()).is_some_and(|id| state.video.image(id).is_some())
    })
}

#[cfg(test)]
mod tests {
    use model::ImageInfo;

    use super::*;

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("app-images-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn state_with(ids: &[&str]) -> State {
        let mut state = State::new();
        for id in ids {
            state.add_image(ImageInfo { id: id.to_string(), name: "Logo".to_string(), width: 4, height: 4 }).unwrap();
        }
        state
    }

    #[test]
    fn files_the_state_does_not_list_are_removed_on_startup() {
        let dir = temp_dir("cleanup");
        for name in ["keep.png", "keep2.jpg", "gone.png", "partial.jpg", "notes.txt"] {
            fs::write(dir.join(name), b"x").unwrap();
        }
        let removed = remove_unreferenced(&dir, &state_with(&["keep", "keep2"]));
        assert_eq!(removed, 3);
        let mut left: Vec<String> = fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        assert_eq!(left, ["keep.png", "keep2.jpg"]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_missing_folder_is_fine() {
        assert_eq!(remove_unreferenced(Path::new("/nonexistent/app-images"), &State::new()), 0);
    }

    #[test]
    fn removing_an_image_deletes_its_file_in_either_format() {
        let dir = temp_dir("remove");
        fs::write(dir.join("a.png"), b"x").unwrap();
        fs::write(dir.join("b.jpg"), b"x").unwrap();
        remove_files(&dir, "a");
        remove_files(&dir, "b");
        remove_files(&dir, "never-existed");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_finds_stored_and_built_in_images() {
        let dir = temp_dir("load");
        fs::write(dir.join("pic.jpg"), b"jpeg-bytes").unwrap();
        assert_eq!(load(&dir, "pic").unwrap(), b"jpeg-bytes");
        assert!(load(&dir, "nope").is_none());
        assert!(load(&dir, BUILTIN_BRB_IMAGE_ID).unwrap().starts_with(&[0x89, b'P', b'N', b'G']));
        let _ = fs::remove_dir_all(&dir);
    }
}
