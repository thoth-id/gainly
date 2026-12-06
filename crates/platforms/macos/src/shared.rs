//! The driver's audio in shared memory (ADR-0029). The core makes up a name, hands it to the
//! driver through a write-only property of the plug-in, and maps the object the driver creates
//! under that name, read-only.

use std::ffi::{CString, c_char, c_int, c_void};
use std::fs::File;
use std::os::fd::FromRawFd;
use std::ptr;

use branding::DRIVER_BUNDLE_ID;
use platform::{PlatformError, Result, SharedAudio, SharedRegion};

use objc2_core_audio::kAudioObjectPropertyScopeGlobal;

use crate::hal::{get_string, has_global_property, plugin_with_bundle_id, set_string, translate_uid};

/// `'mxsh'`, the custom property of the plug-in object that takes the name.
const NAME_PROPERTY: u32 = 0x6d78_7368;

const NAME_PREFIX: &str = "/mx.";
/// Random characters after the prefix. With the prefix the name stays under 31 characters, the
/// longest macOS accepts for a shared memory object.
const NAME_RANDOM_CHARS: usize = 24;

/// Largest object the core agrees to map. The driver's is about a quarter of a megabyte.
const MAX_REGION_BYTES: u64 = 8 * 1024 * 1024;

const O_RDONLY: c_int = 0;
const PROT_READ: c_int = 1;
const MAP_SHARED: c_int = 1;
const PAGE_BYTES: usize = 4096;

unsafe extern "C" {
    fn shm_open(name: *const c_char, oflag: c_int, ...) -> c_int;
    fn mmap(addr: *mut c_void, len: usize, prot: c_int, flags: c_int, fd: c_int, offset: i64) -> *mut c_void;
    fn munmap(addr: *mut c_void, len: usize) -> c_int;
    fn getentropy(buffer: *mut c_void, len: usize) -> c_int;
}

struct Mapped {
    ptr: *mut c_void,
    len: usize,
}

// SAFETY: the mapping is read-only and only read with atomic loads.
unsafe impl Send for Mapped {}
unsafe impl Sync for Mapped {}

impl SharedRegion for Mapped {
    fn as_ptr(&self) -> *const u8 {
        self.ptr.cast::<u8>()
    }

    fn len(&self) -> usize {
        self.len
    }
}

impl Drop for Mapped {
    fn drop(&mut self) {
        // SAFETY: `ptr` and `len` came from a successful mmap that nothing else unmaps.
        unsafe { munmap(self.ptr, self.len) };
    }
}

/// The plug-in that owns the device, when it has the property that takes the name.
fn plugin_with_property(uid: &str) -> Option<u32> {
    translate_uid(uid)?;
    let plugin = plugin_with_bundle_id(DRIVER_BUNDLE_ID)?;
    has_global_property(plugin, NAME_PROPERTY).then_some(plugin)
}

pub fn supported(uid: &str) -> bool {
    plugin_with_property(uid).is_some()
}

/// The driver's nonce, which the property gives back in place of the name.
pub fn nonce(uid: &str) -> Option<String> {
    get_string(plugin_with_property(uid)?, NAME_PROPERTY, kAudioObjectPropertyScopeGlobal).filter(|nonce| !nonce.is_empty())
}

/// A name nobody can guess: letters and digits from the system's random generator.
fn random_name() -> Result<String> {
    const ALPHABET: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";
    // Bytes at or above this would make some characters more likely than others.
    const LIMIT: u8 = 248;
    let mut name = String::from(NAME_PREFIX);
    while name.len() < NAME_PREFIX.len() + NAME_RANDOM_CHARS {
        let mut bytes = [0_u8; 32];
        // SAFETY: `bytes` is writable for its length, which is under the 256 bytes getentropy allows.
        if unsafe { getentropy(bytes.as_mut_ptr().cast::<c_void>(), bytes.len()) } != 0 {
            return Err(PlatformError::Failed("no random numbers for the shared audio name".to_string()));
        }
        for byte in bytes.into_iter().filter(|b| *b < LIMIT) {
            if name.len() < NAME_PREFIX.len() + NAME_RANDOM_CHARS {
                name.push(char::from(ALPHABET[usize::from(byte) % ALPHABET.len()]));
            }
        }
    }
    Ok(name)
}

fn map(name: &str) -> Result<Mapped> {
    let c_name = CString::new(name).map_err(|_| PlatformError::Failed("bad shared audio name".to_string()))?;
    // SAFETY: `c_name` is a valid C string; O_RDONLY takes no mode argument.
    let fd = unsafe { shm_open(c_name.as_ptr(), O_RDONLY) };
    if fd < 0 {
        return Err(PlatformError::Failed(format!("cannot open the shared audio object: {}", std::io::Error::last_os_error())));
    }
    // SAFETY: `fd` is a new descriptor that nothing else owns; the File closes it.
    let file = unsafe { File::from_raw_fd(fd) };
    let size = file.metadata().map_err(|e| PlatformError::Failed(format!("cannot size the shared audio object: {e}")))?.len();
    if size == 0 || size > MAX_REGION_BYTES {
        return Err(PlatformError::Failed(format!("the shared audio object has an unexpected size: {size}")));
    }
    let len = size as usize;
    // SAFETY: a fresh read-only shared mapping of the whole object, which `file` just measured.
    let ptr = unsafe { mmap(ptr::null_mut(), len, PROT_READ, MAP_SHARED, fd, 0) };
    if ptr as isize == -1 {
        return Err(PlatformError::Failed(format!("cannot map the shared audio object: {}", std::io::Error::last_os_error())));
    }
    let mapped = Mapped { ptr, len };
    // Touch every page now, so no page fault happens later on the audio thread.
    for offset in (0..len).step_by(PAGE_BYTES) {
        // SAFETY: `offset` is inside the mapping.
        unsafe { ptr::read_volatile(mapped.as_ptr().add(offset)) };
    }
    Ok(mapped)
}

pub fn open(uid: &str, previous: Option<&str>) -> Result<SharedAudio> {
    let plugin = plugin_with_property(uid).ok_or_else(|| PlatformError::Failed("the driver has no shared audio".to_string()))?;
    let name = random_name()?;
    let request = match previous {
        Some(previous) => format!("{name} {previous}"),
        None => name.clone(),
    };
    let status = set_string(plugin, NAME_PROPERTY, &request);
    if status != 0 {
        return Err(PlatformError::Failed(format!("the driver refused the shared audio name (status {status})")));
    }
    let region = Box::new(map(&name)?);
    Ok(SharedAudio { name, region })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_short_enough_and_use_the_agreed_alphabet() {
        for _ in 0..50 {
            let name = random_name().unwrap();
            assert!(name.len() <= 31, "{name}");
            assert!(name.starts_with("/mx."));
            assert!(name[4..].bytes().all(|b| b.is_ascii_alphanumeric()), "{name}");
            assert_eq!(name.len(), 4 + NAME_RANDOM_CHARS);
        }
    }

    #[test]
    fn names_differ() {
        assert_ne!(random_name().unwrap(), random_name().unwrap());
    }

    unsafe extern "C" {
        fn shm_unlink(name: *const c_char) -> c_int;
        fn ftruncate(fd: c_int, len: i64) -> c_int;
    }

    const O_RDWR: c_int = 2;
    const O_CREAT: c_int = 0x200;
    const O_EXCL: c_int = 0x800;
    const PROT_WRITE: c_int = 2;

    /// Creates an object the way the driver does and maps what the core maps.
    #[test]
    fn maps_an_object_another_party_created() {
        let name = format!("/mx.test{}xxxxxxxxxxxx", std::process::id());
        let c_name = CString::new(name.clone()).unwrap();
        let len = 3 * PAGE_BYTES;
        // SAFETY: plain calls on a descriptor and a mapping this test owns.
        unsafe {
            let fd = shm_open(c_name.as_ptr(), O_CREAT | O_EXCL | O_RDWR, 0o644 as c_int);
            assert!(fd >= 0, "{}", std::io::Error::last_os_error());
            assert_eq!(ftruncate(fd, len as i64), 0);
            let writable = mmap(ptr::null_mut(), len, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0).cast::<u8>();
            *writable.add(5) = 42;
            *writable.add(len - 1) = 7;
            drop(File::from_raw_fd(fd));
            let mapped = map(&name);
            shm_unlink(c_name.as_ptr());
            let mapped = mapped.expect("maps");
            assert!(mapped.len() >= len);
            assert_eq!(*mapped.as_ptr().add(5), 42);
            assert_eq!(*mapped.as_ptr().add(len - 1), 7);
            *writable.add(6) = 9;
            assert_eq!(*mapped.as_ptr().add(6), 9, "the mapping follows the writer");
            munmap(writable.cast::<c_void>(), len);
        }
    }

    #[test]
    fn a_missing_object_is_an_error() {
        assert!(map("/mx.does0not0exist0at0all00").is_err());
    }
}
