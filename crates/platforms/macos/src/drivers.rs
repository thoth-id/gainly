//! The audio plug-in behind a virtual device. Core Audio does not say which plug-in owns a
//! device, but a plug-in can give its devices an icon, and that file lives in its bundle.

use std::fs;
use std::path::Path;

use platform::DriverDetails;
use objc2::msg_send;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject};
use objc2_foundation::NSString;

use crate::apps::string_of;

/// The driver whose bundle holds this file, with the app it belongs to when one is installed.
pub fn describe(icon_path: &str) -> Option<DriverDetails> {
    let bundle = Path::new(icon_path).ancestors().find(|p| p.extension().is_some_and(|e| e == "driver"))?;
    let info = bundle_info(bundle)?;
    Some(DriverDetails { app: app_of(&info.bundle_id), bundle_id: info.bundle_id, name: info.name })
}

struct BundleInfo {
    bundle_id: String,
    name: Option<String>,
    /// File name without the extension, which for an app is the name people know it by.
    folder_name: String,
}

fn path_stem(path: &Path) -> Option<String> {
    Some(path.file_stem()?.to_str()?.to_string())
}

fn bundle_info(path: &Path) -> Option<BundleInfo> {
    let bundle_class = AnyClass::get(c"NSBundle")?;
    let folder_name = path_stem(path)?;
    let path = NSString::from_str(path.to_str()?);
    // SAFETY: `bundleWithPath:` takes an NSString and returns an NSBundle or nil; the other
    // selectors return an NSString, an NSDictionary or nil.
    unsafe {
        let bundle: Option<Retained<AnyObject>> = msg_send![bundle_class, bundleWithPath: &*path];
        let bundle = bundle?;
        let bundle_id: Option<Retained<AnyObject>> = msg_send![&*bundle, bundleIdentifier];
        let info: Option<Retained<AnyObject>> = msg_send![&*bundle, infoDictionary];
        let name = info.as_deref().and_then(|info| {
            ["CFBundleDisplayName", "CFBundleName"].into_iter().find_map(|key| {
                let key = NSString::from_str(key);
                let value: Option<Retained<AnyObject>> = msg_send![info, objectForKey: &*key];
                value.as_deref().and_then(string_of).filter(|s| !s.is_empty())
            })
        });
        Some(BundleInfo { bundle_id: string_of(&*bundle_id?)?, name, folder_name })
    }
}

/// An installed app whose bundle ID is the driver's with trailing parts removed
/// (the app owns its driver this way), or a sibling in the same vendor
/// namespace whose last part starts the driver's ("com.elgato.WaveLink" and
/// "com.elgato.WaveLink3VirtualAudio").
fn app_of(driver_id: &str) -> Option<(String, String)> {
    let parts: Vec<&str> = driver_id.split('.').collect();
    for len in (3..parts.len()).rev() {
        if let Some(found) = installed_app(&parts[..len].join(".")) {
            return Some(found);
        }
    }
    let namespace = parts.get(..2)?.join(".");
    let last = parts.last()?.to_ascii_lowercase();
    let home = std::env::var("HOME").ok().map(|home| format!("{home}/Applications"));
    let folders = ["/Applications".to_string()].into_iter().chain(home);
    folders
        .filter_map(|folder| fs::read_dir(folder).ok())
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|e| e == "app"))
        .filter_map(|path| bundle_info(&path))
        .filter(|app| app.bundle_id.strip_prefix(&namespace).is_some_and(|rest| rest.starts_with('.')))
        .filter_map(|app| {
            let part = app.bundle_id.rsplit('.').next()?.to_ascii_lowercase();
            (part.len() >= 4 && last.starts_with(&part)).then_some((part.len(), app.bundle_id, app.folder_name))
        })
        .max_by_key(|(len, ..)| *len)
        .map(|(_, bundle_id, name)| (bundle_id, name))
}

fn installed_app(bundle_id: &str) -> Option<(String, String)> {
    let workspace_class = AnyClass::get(c"NSWorkspace")?;
    let id = NSString::from_str(bundle_id);
    // SAFETY: `URLForApplicationWithBundleIdentifier:` takes an NSString and returns an NSURL or
    // nil; `path` returns an NSString.
    let path = unsafe {
        let workspace: Retained<AnyObject> = msg_send![workspace_class, sharedWorkspace];
        let url: Option<Retained<AnyObject>> = msg_send![&*workspace, URLForApplicationWithBundleIdentifier: &*id];
        let path: Option<Retained<AnyObject>> = msg_send![&*url?, path];
        string_of(&*path?)?
    };
    Some((bundle_id.to_string(), bundle_info(Path::new(&path))?.folder_name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn needs_a_driver_bundle_in_the_path() {
        assert_eq!(describe("/Users/someone/Pictures/icon.icns"), None);
    }
}
