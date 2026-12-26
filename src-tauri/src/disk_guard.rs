//! One disk-space rule for everything that writes audio (CAP-03).
//!
//! Recording, import and export share these thresholds, so an export can
//! never eat the space that the running recording was promised.

use std::io::{Read, Write};
use std::path::Path;

/// A recording does not start below this.
pub(crate) const MIN_FREE_BYTES_TO_START: u64 = 2 * 1024 * 1024 * 1024;
/// Below this the user is told that space is running out.
pub(crate) const LOW_DISK_WARN_BYTES: u64 = 1024 * 1024 * 1024;
/// Below this writing stops, which leaves room to finalise the audio and the
/// ledger instead of failing halfway through a file.
pub(crate) const MIN_FREE_BYTES_TO_CONTINUE: u64 = 256 * 1024 * 1024;
/// How much a transfer of unknown size may write between two checks.
const CHECK_EVERY_BYTES: u64 = 32 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DiskSpace {
    /// Enough, or the volume did not answer. A failed query is not a full
    /// disk: refusing to record because of it would be the worse failure.
    Enough,
    Low(u64),
    Exhausted(u64),
}

fn classify(free: Option<u64>) -> DiskSpace {
    match free {
        Some(free) if free < MIN_FREE_BYTES_TO_CONTINUE => DiskSpace::Exhausted(free),
        Some(free) if free < LOW_DISK_WARN_BYTES => DiskSpace::Low(free),
        _ => DiskSpace::Enough,
    }
}

pub(crate) fn check(path: &Path) -> DiskSpace {
    classify(free_disk_bytes(path))
}

pub(crate) fn low_space_message(free: u64) -> String {
    format!("พื้นที่ดิสก์เหลือน้อย {} — บันทึกต่อได้อีกไม่นาน", human_gib(free))
}

pub(crate) fn exhausted_message(free: u64) -> String {
    format!(
        "พื้นที่ดิสก์เหลือ {} — หยุดบันทึกเพื่อรักษาเสียงที่บันทึกไว้แล้ว",
        human_gib(free)
    )
}

/// Refuses to start a recording that the volume cannot hold.
pub(crate) fn ensure_can_start_recording(path: &Path) -> Result<(), String> {
    match free_disk_bytes(path) {
        Some(free) if free < MIN_FREE_BYTES_TO_START => Err(format!(
            "พื้นที่ดิสก์เหลือ {} ซึ่งน้อยกว่าขั้นต่ำ {} สำหรับเริ่มบันทึก — ปล่อยพื้นที่ก่อนเริ่มประชุม",
            human_gib(free),
            human_gib(MIN_FREE_BYTES_TO_START)
        )),
        _ => Ok(()),
    }
}

/// Refuses a write of `needed` bytes that would leave less than the reserve.
/// Pass 0 when the size is not known yet.
pub(crate) fn ensure_room_for(path: &Path, needed: u64) -> Result<(), String> {
    let required = needed.saturating_add(MIN_FREE_BYTES_TO_CONTINUE);
    match free_disk_bytes(path) {
        Some(free) if free < required => Err(format!(
            "พื้นที่ดิสก์ไม่พอ: ต้องใช้อย่างน้อย {} แต่เหลือ {} — ปล่อยพื้นที่แล้วลองใหม่",
            human_gib(required),
            human_gib(free)
        )),
        _ => Ok(()),
    }
}

/// Bytes that may still be written to the volume, or `None` when unknown.
pub(crate) fn writable_bytes(path: &Path) -> Option<u64> {
    free_disk_bytes(path).map(|free| free.saturating_sub(MIN_FREE_BYTES_TO_CONTINUE))
}

/// Copies a stream of unknown size and stops before the volume is full. What
/// was written stays, so a resumable transfer can go on from there.
pub(crate) fn copy_with_room(
    reader: &mut impl Read,
    writer: &mut impl Write,
    path: &Path,
) -> Result<u64, String> {
    let mut total = 0u64;
    loop {
        ensure_room_for(path, 0)?;
        let copied = std::io::copy(&mut reader.by_ref().take(CHECK_EVERY_BYTES), writer)
            .map_err(|error| error.to_string())?;
        total += copied;
        if copied < CHECK_EVERY_BYTES {
            return Ok(total);
        }
    }
}

/// Free bytes on the volume that holds `path`. `None` means "cannot tell".
pub(crate) fn free_disk_bytes(path: &Path) -> Option<u64> {
    #[cfg(test)]
    if let Some(free) = test_override::get(path) {
        return Some(free);
    }
    query_free_bytes(path)
}

#[cfg(windows)]
fn query_free_bytes(path: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

    // The directory may not exist yet when this runs before a session; walk up
    // to the nearest existing ancestor, which is on the same volume. The API
    // wants a directory, so a file is asked about through its parent.
    let mut probe = path;
    while !probe.is_dir() {
        probe = probe.parent()?;
    }
    let mut wide: Vec<u16> = probe.as_os_str().encode_wide().collect();
    wide.push(0);

    let mut available: u64 = 0;
    // SAFETY: `wide` is a NUL-terminated UTF-16 path that outlives the call,
    // and `available` is a valid writable u64. The other two out-params are
    // optional per the API contract and passed as null.
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut available,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    (ok != 0).then_some(available)
}

#[cfg(not(windows))]
fn query_free_bytes(_path: &Path) -> Option<u64> {
    None
}

pub(crate) fn human_gib(bytes: u64) -> String {
    format!("{:.1} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
}

/// Lets a test decide how full the volume under one directory looks, from any
/// thread and without touching other tests.
#[cfg(test)]
pub(crate) mod test_override {
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;

    static FREE: Mutex<Option<HashMap<PathBuf, u64>>> = Mutex::new(None);

    pub(crate) struct FreeSpace(PathBuf);

    pub(crate) fn set(root: &Path, free: u64) -> FreeSpace {
        FREE.lock()
            .unwrap()
            .get_or_insert_with(HashMap::new)
            .insert(root.to_path_buf(), free);
        FreeSpace(root.to_path_buf())
    }

    pub(super) fn get(path: &Path) -> Option<u64> {
        let map = FREE.lock().unwrap();
        let map = map.as_ref()?;
        path.ancestors().find_map(|dir| map.get(dir).copied())
    }

    impl Drop for FreeSpace {
        fn drop(&mut self) {
            if let Some(map) = FREE.lock().unwrap().as_mut() {
                map.remove(&self.0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIB: u64 = 1024 * 1024;

    #[test]
    fn an_unknown_answer_is_never_a_full_disk() {
        assert_eq!(classify(None), DiskSpace::Enough);
    }

    #[test]
    fn space_is_classified_at_the_exact_thresholds() {
        assert_eq!(classify(Some(LOW_DISK_WARN_BYTES)), DiskSpace::Enough);
        assert_eq!(
            classify(Some(LOW_DISK_WARN_BYTES - 1)),
            DiskSpace::Low(LOW_DISK_WARN_BYTES - 1)
        );
        assert_eq!(
            classify(Some(MIN_FREE_BYTES_TO_CONTINUE)),
            DiskSpace::Low(MIN_FREE_BYTES_TO_CONTINUE)
        );
        assert_eq!(
            classify(Some(MIN_FREE_BYTES_TO_CONTINUE - 1)),
            DiskSpace::Exhausted(MIN_FREE_BYTES_TO_CONTINUE - 1)
        );
    }

    #[test]
    fn the_thresholds_leave_room_for_a_meeting_and_for_finalising_it() {
        const {
            assert!(MIN_FREE_BYTES_TO_CONTINUE > 0);
            assert!(LOW_DISK_WARN_BYTES > MIN_FREE_BYTES_TO_CONTINUE);
            assert!(MIN_FREE_BYTES_TO_START > LOW_DISK_WARN_BYTES);
            // One hour of two 48 kHz channels.
            assert!(MIN_FREE_BYTES_TO_START > 690 * 1024 * 1024);
        }
    }

    #[test]
    fn a_write_must_fit_with_the_reserve_left_over() {
        let dir = tempfile::tempdir().unwrap();
        let _free = test_override::set(dir.path(), 356 * MIB);
        assert!(ensure_room_for(&dir.path().join("new/file.wav"), 100 * MIB).is_ok());
        let error = ensure_room_for(dir.path(), 101 * MIB).unwrap_err();
        assert!(error.contains("พื้นที่ดิสก์ไม่พอ"), "{error}");
        assert_eq!(writable_bytes(dir.path()), Some(100 * MIB));
        assert!(ensure_can_start_recording(dir.path()).is_err());
    }

    #[test]
    fn a_transfer_stops_when_the_volume_fills_up_and_keeps_what_it_wrote() {
        struct Filling<'a> {
            root: &'a Path,
            held: Option<test_override::FreeSpace>,
            written: u64,
        }
        impl Write for Filling<'_> {
            fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
                self.written += data.len() as u64;
                if self.written >= CHECK_EVERY_BYTES {
                    self.held = Some(test_override::set(self.root, 1));
                }
                Ok(data.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let mut sink = Filling {
            root: dir.path(),
            held: None,
            written: 0,
        };
        let error = copy_with_room(&mut std::io::repeat(0), &mut sink, dir.path()).unwrap_err();
        assert!(error.contains("พื้นที่ดิสก์ไม่พอ"), "{error}");
        assert_eq!(sink.written, CHECK_EVERY_BYTES);
    }

    #[test]
    fn a_short_transfer_is_copied_whole() {
        let dir = tempfile::tempdir().unwrap();
        let mut out = Vec::new();
        assert_eq!(
            copy_with_room(&mut &b"audio"[..], &mut out, dir.path()),
            Ok(5)
        );
        assert_eq!(out, b"audio");
    }

    #[test]
    fn free_space_is_measurable_and_plausible() {
        let unborn = std::env::temp_dir()
            .join("fung-disk-check-unborn")
            .join("nested");
        // Only unsupported platforms may answer "unknown".
        if cfg!(windows) {
            assert!(query_free_bytes(&unborn).expect("windows can always answer") > 0);
        }
    }

    #[test]
    fn human_gib_is_readable_at_the_sizes_the_guard_reports() {
        assert_eq!(human_gib(2 * 1024 * 1024 * 1024), "2.0 GB");
        assert_eq!(human_gib(256 * 1024 * 1024), "0.2 GB");
    }
}
