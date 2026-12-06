//! Copies `apps/web/dist` into `OUT_DIR/web`, which the crate embeds. Without a built UI the folder
//! stays empty and the server answers with a plain "UI not built" page.

use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

fn copy_dir(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

fn main() {
    let manifest = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR"));
    let dist = manifest.join("../../apps/web/dist");
    let target = PathBuf::from(env::var_os("OUT_DIR").expect("cargo sets OUT_DIR")).join("web");

    println!("cargo:rerun-if-changed={}", dist.display());
    let _ = fs::remove_dir_all(&target);
    if dist.is_dir() {
        if let Err(error) = copy_dir(&dist, &target) {
            println!("cargo:warning=could not embed apps/web/dist: {error}");
            let _ = fs::create_dir_all(&target);
        }
    } else {
        fs::create_dir_all(&target).expect("create the empty asset folder");
    }
}
