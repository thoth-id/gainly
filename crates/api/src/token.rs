use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::Path;

const TOKEN_BYTES: usize = 32;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn valid(token: &str) -> bool {
    token.len() == TOKEN_BYTES * 2 && token.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Reads `<dir>/token`, or creates it (32 random bytes as hex, mode 0600) on the first start.
pub fn load_or_create_token(dir: &Path) -> io::Result<String> {
    let path = dir.join("token");
    if let Ok(existing) = fs::read_to_string(&path) {
        let existing = existing.trim().to_string();
        if valid(&existing) {
            fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
            return Ok(existing);
        }
    }
    fs::create_dir_all(dir)?;
    let mut bytes = [0_u8; TOKEN_BYTES];
    File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    let token = hex(&bytes);
    let mut file = OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&path)?;
    file.write_all(token.as_bytes())?;
    file.sync_all()?;
    Ok(token)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_a_private_token_once() {
        let dir = std::env::temp_dir().join(format!("app-api-token-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let first = load_or_create_token(&dir).unwrap();
        assert!(valid(&first));
        let mode = fs::metadata(dir.join("token")).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        assert_eq!(load_or_create_token(&dir).unwrap(), first);

        fs::write(dir.join("token"), "short").unwrap();
        let replaced = load_or_create_token(&dir).unwrap();
        assert!(valid(&replaced));
        assert_ne!(replaced, first);
        let _ = fs::remove_dir_all(&dir);
    }
}
