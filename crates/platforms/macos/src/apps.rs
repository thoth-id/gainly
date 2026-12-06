//! User-facing apps from NSWorkspace, so daemons and helper processes stay out of the app list.

use std::ffi::{CStr, c_char};

use platform::AudioApp;
use objc2::msg_send;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject};

#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {}

/// `NSApplicationActivationPolicyRegular`: apps with a Dock icon and a menu bar.
const ACTIVATION_POLICY_REGULAR: isize = 0;

/// (bundle ID, localized name, activation policy, pid)
type Candidate = (String, String, isize, u32);

pub fn user_facing(candidates: impl IntoIterator<Item = Candidate>) -> Vec<AudioApp> {
    let mut apps: Vec<AudioApp> = Vec::new();
    for (bundle_id, name, policy, pid) in candidates {
        if policy != ACTIVATION_POLICY_REGULAR || bundle_id.is_empty() || apps.iter().any(|a| a.bundle_id == bundle_id) {
            continue;
        }
        let name = if name.is_empty() { bundle_id.rsplit('.').next().unwrap_or(&bundle_id).to_string() } else { name };
        apps.push(AudioApp { bundle_id, name, pid });
    }
    apps.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then_with(|| a.bundle_id.cmp(&b.bundle_id)));
    apps
}

pub(crate) fn string_of(object: &AnyObject) -> Option<String> {
    // SAFETY: callers pass an NSString.
    let chars: *const c_char = unsafe { msg_send![object, UTF8String] };
    // SAFETY: a non-null pointer from `UTF8String` is NUL-terminated and valid while `object` lives.
    (!chars.is_null()).then(|| unsafe { CStr::from_ptr(chars) }.to_string_lossy().into_owned())
}

fn running_candidates() -> Vec<Candidate> {
    let Some(workspace_class) = AnyClass::get(c"NSWorkspace") else { return Vec::new() };
    // SAFETY: both selectors take no arguments and return objects.
    let apps: Option<Retained<AnyObject>> = unsafe {
        let workspace: Option<Retained<AnyObject>> = msg_send![workspace_class, sharedWorkspace];
        workspace.and_then(|w| msg_send![&*w, runningApplications])
    };
    let Some(apps) = apps else { return Vec::new() };
    // SAFETY: `apps` is an NSArray.
    let count: usize = unsafe { msg_send![&*apps, count] };
    let mut out = Vec::with_capacity(count);
    for index in 0..count {
        // SAFETY: `index` is below the count and each element is an NSRunningApplication.
        let (app, policy, pid): (Retained<AnyObject>, isize, i32) = unsafe {
            let app: Retained<AnyObject> = msg_send![&*apps, objectAtIndex: index];
            let policy: isize = msg_send![&*app, activationPolicy];
            let pid: i32 = msg_send![&*app, processIdentifier];
            (app, policy, pid)
        };
        // SAFETY: both properties return an NSString or nil.
        let (bundle_id, name): (Option<Retained<AnyObject>>, Option<Retained<AnyObject>>) =
            unsafe { (msg_send![&*app, bundleIdentifier], msg_send![&*app, localizedName]) };
        let Some(bundle_id) = bundle_id.as_deref().and_then(string_of) else { continue };
        let name = name.as_deref().and_then(string_of).unwrap_or_default();
        let Ok(pid) = u32::try_from(pid) else { continue };
        out.push((bundle_id, name, policy, pid));
    }
    out
}

/// Bundle folders of the running apps with these bundle IDs, each with a trailing slash.
pub fn bundle_folders(bundle_ids: &[String]) -> Vec<String> {
    let Some(workspace_class) = AnyClass::get(c"NSWorkspace") else { return Vec::new() };
    // SAFETY: both selectors take no arguments and return objects.
    let apps: Option<Retained<AnyObject>> = unsafe {
        let workspace: Option<Retained<AnyObject>> = msg_send![workspace_class, sharedWorkspace];
        workspace.and_then(|w| msg_send![&*w, runningApplications])
    };
    let Some(apps) = apps else { return Vec::new() };
    // SAFETY: `apps` is an NSArray.
    let count: usize = unsafe { msg_send![&*apps, count] };
    let mut folders: Vec<String> = Vec::new();
    for index in 0..count {
        // SAFETY: `index` is below the count and each element is an NSRunningApplication; the
        // properties return an NSString or nil, and `bundleURL` an NSURL or nil.
        let (bundle_id, path): (Option<Retained<AnyObject>>, Option<Retained<AnyObject>>) = unsafe {
            let app: Retained<AnyObject> = msg_send![&*apps, objectAtIndex: index];
            let bundle_id: Option<Retained<AnyObject>> = msg_send![&*app, bundleIdentifier];
            let url: Option<Retained<AnyObject>> = msg_send![&*app, bundleURL];
            let path = url.and_then(|u| msg_send![&*u, path]);
            (bundle_id, path)
        };
        let Some(bundle_id) = bundle_id.as_deref().and_then(string_of) else { continue };
        if !bundle_ids.contains(&bundle_id) {
            continue;
        }
        let Some(path) = path.as_deref().and_then(string_of) else { continue };
        let folder = if path.ends_with('/') { path } else { format!("{path}/") };
        if !folders.contains(&folder) {
            folders.push(folder);
        }
    }
    folders
}

pub fn running_user_apps() -> Vec<AudioApp> {
    let own_pid = std::process::id();
    user_facing(running_candidates().into_iter().filter(|c| c.3 != own_pid))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(bundle: &str, name: &str, policy: isize) -> Candidate {
        (bundle.to_string(), name.to_string(), policy, 1)
    }

    #[test]
    fn keeps_only_regular_apps_sorted_by_name() {
        let apps = user_facing([
            entry("com.apple.systemsoundserverd", "systemsoundserverd", 1),
            entry("com.zed.Zed", "Zed", 0),
            entry("com.apple.controlcenter", "ControlCenter", 2),
            entry("com.apple.Music", "music", 0),
        ]);
        let names: Vec<&str> = apps.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["music", "Zed"]);
    }

    #[test]
    fn lists_each_bundle_id_once_and_names_unnamed_apps() {
        let apps = user_facing([entry("com.x.App", "App", 0), entry("com.x.App", "App", 0), entry("com.x.Other", "", 0)]);
        assert_eq!(apps.len(), 2);
        assert_eq!(apps[1].name, "Other");
    }
}
