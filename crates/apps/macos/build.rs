//! Embeds an Info.plist in the binary. Core Audio process taps need
//! `NSAudioCaptureUsageDescription` to ask for the System Audio Recording permission.

use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));
    let plist = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleIdentifier</key>
	<string>{id}</string>
	<key>CFBundleName</key>
	<string>{name}</string>
	<key>CFBundleVersion</key>
	<string>{version}</string>
	<key>CFBundleShortVersionString</key>
	<string>{version}</string>
	<key>NSAudioCaptureUsageDescription</key>
	<string>{name} routes the audio of chosen apps into its own channels.</string>
	<key>NSMicrophoneUsageDescription</key>
	<string>{name} mixes your microphone into its outputs.</string>
</dict>
</plist>
"#,
        id = branding::APP_BUNDLE_ID,
        name = branding::PRODUCT_NAME,
        version = env::var("CARGO_PKG_VERSION").expect("cargo sets CARGO_PKG_VERSION"),
    );
    let path = out.join("Info.plist");
    fs::write(&path, plist).expect("write Info.plist");
    println!("cargo:rustc-link-arg-bins=-Wl,-sectcreate,__TEXT,__info_plist,{}", path.display());
    println!("cargo:rerun-if-changed=build.rs");
}
