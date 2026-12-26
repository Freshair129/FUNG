//! "ส่งออกข้อมูลวินิจฉัย" (ENG-07): a zip the user can attach to a bug report.
//!
//! It holds the log files and a short summary of the app and the machine. Files
//! are taken by name from the log folder only, so audio, transcripts and the
//! database cannot be picked up.

use std::io::Write;
use std::path::{Path, PathBuf};

use tauri::Manager;
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

use crate::logging;

fn write_bundle(
    destination: &Path,
    logs_dir: &Path,
    summary: &str,
    user: Option<&str>,
) -> Result<(), String> {
    let failed = |error: &dyn std::fmt::Display| format!("diagnostics_write_failed: {error}");
    // Written beside the target and renamed, so a failure leaves no half file.
    let partial = destination.with_extension("zip.partial");
    let result = (|| {
        let file = std::fs::File::create(&partial).map_err(|e| failed(&e))?;
        let mut archive = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        archive
            .start_file("summary.txt", options)
            .map_err(|e| failed(&e))?;
        archive
            .write_all(summary.as_bytes())
            .map_err(|e| failed(&e))?;
        for log in logging::log_files(logs_dir) {
            let Ok(bytes) = std::fs::read(&log) else {
                continue;
            };
            let Some(name) = log.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            // Redacted again in case an older build wrote a looser line.
            let text = logging::redact(&String::from_utf8_lossy(&bytes), user);
            archive
                .start_file(format!("logs/{name}"), options)
                .map_err(|e| failed(&e))?;
            // `redact` caps each line, never the file.
            archive.write_all(text.as_bytes()).map_err(|e| failed(&e))?;
        }
        archive.finish().map_err(|e| failed(&e))?;
        std::fs::rename(&partial, destination).map_err(|e| failed(&e))
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&partial);
    }
    result
}

/// App version and hardware. No names, paths or ids.
fn system_summary(data_root: &Path) -> String {
    let gib = |bytes: u64| format!("{:.1} GiB", bytes as f64 / (1u64 << 30) as f64);
    let unknown = || "unknown".to_string();
    let cores = std::thread::available_parallelism()
        .map(|count| count.to_string())
        .unwrap_or_else(|_| unknown());
    let gpus = machine::gpus();
    [
        format!("FUNG {}", env!("CARGO_PKG_VERSION")),
        format!("created: {}", chrono::Local::now().to_rfc3339()),
        format!(
            "os: {} {}",
            std::env::consts::OS,
            machine::os_version().unwrap_or_else(unknown)
        ),
        format!("arch: {}", std::env::consts::ARCH),
        format!(
            "cpu: {}",
            std::env::var("PROCESSOR_IDENTIFIER").unwrap_or_else(|_| unknown())
        ),
        format!("logical cores: {cores}"),
        format!(
            "memory: {}",
            machine::memory_bytes().map(gib).unwrap_or_else(unknown)
        ),
        format!(
            "graphics: {}",
            if gpus.is_empty() {
                unknown()
            } else {
                gpus.join("; ")
            }
        ),
        format!(
            "free space for app data: {}",
            crate::disk_guard::free_disk_bytes(data_root)
                .map(gib)
                .unwrap_or_else(unknown)
        ),
    ]
    .join("\n")
        + "\n"
}

#[cfg(windows)]
mod machine {
    use windows_sys::Win32::Graphics::Gdi::{EnumDisplayDevicesW, DISPLAY_DEVICEW};
    use windows_sys::Win32::System::SystemInformation::{
        GlobalMemoryStatusEx, MEMORYSTATUSEX, OSVERSIONINFOW,
    };

    // `GetVersionExW` answers 6.2 to a program without a Windows 10 manifest.
    #[link(name = "ntdll")]
    extern "system" {
        fn RtlGetVersion(info: *mut OSVERSIONINFOW) -> i32;
    }

    pub(super) fn os_version() -> Option<String> {
        // SAFETY: a zeroed struct of the right size, filled by the call.
        let mut info: OSVERSIONINFOW = unsafe { std::mem::zeroed() };
        info.dwOSVersionInfoSize = std::mem::size_of::<OSVERSIONINFOW>() as u32;
        (unsafe { RtlGetVersion(&mut info) } == 0).then(|| {
            format!(
                "{}.{}.{}",
                info.dwMajorVersion, info.dwMinorVersion, info.dwBuildNumber
            )
        })
    }

    pub(super) fn memory_bytes() -> Option<u64> {
        // SAFETY: a zeroed struct of the right size, filled by the call.
        let mut status: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
        status.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        (unsafe { GlobalMemoryStatusEx(&mut status) } != 0).then_some(status.ullTotalPhys)
    }

    pub(super) fn gpus() -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        for index in 0..16 {
            // SAFETY: a zeroed struct of the right size; a null device name
            // asks for the adapters.
            let mut device: DISPLAY_DEVICEW = unsafe { std::mem::zeroed() };
            device.cb = std::mem::size_of::<DISPLAY_DEVICEW>() as u32;
            if unsafe { EnumDisplayDevicesW(std::ptr::null(), index, &mut device, 0) } == 0 {
                break;
            }
            let length = device
                .DeviceString
                .iter()
                .position(|&unit| unit == 0)
                .unwrap_or(device.DeviceString.len());
            let name = String::from_utf16_lossy(&device.DeviceString[..length]);
            // One entry per adapter, not per output.
            if !name.is_empty() && !names.contains(&name) {
                names.push(name);
            }
        }
        names
    }
}

#[cfg(not(windows))]
mod machine {
    pub(super) fn os_version() -> Option<String> {
        None
    }
    pub(super) fn memory_bytes() -> Option<u64> {
        None
    }
    pub(super) fn gpus() -> Vec<String> {
        Vec::new()
    }
}

pub(crate) fn logs_dir(data_root: &Path) -> PathBuf {
    data_root.join("logs")
}

/// Enough for a stack trace; the log rotates at 1 MiB.
const MAX_UI_ERROR_CHARS: usize = 4000;

/// A failed screen, for the log. The message can quote what was on it.
fn ui_error_line(details: &str) -> String {
    let cut: String = details.chars().take(MAX_UI_ERROR_CHARS).collect();
    format!("[ui] {}", logging::external_text(&cut))
}

#[tauri::command]
pub(crate) fn log_ui_error(details: String) {
    logging::log_line!("{}", ui_error_line(&details));
}

/// Async, because the shell can hold a call open behind a dialog of its own.
#[tauri::command]
pub(crate) async fn open_logs_folder(app: tauri::AppHandle) -> Result<(), String> {
    let data_root = app
        .path()
        .app_data_dir()
        .map_err(|_| "diagnostics_no_data_folder".to_string())?;
    let logs = logs_dir(&data_root);
    std::fs::create_dir_all(&logs).map_err(|error| error.to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        app.opener()
            .open_path(logs.to_string_lossy(), None::<&str>)
            .map_err(|error| error.to_string())
    })
    .await
    .map_err(|_| "diagnostics_open_interrupted".to_string())?
}

/// Asks where to save, then writes the bundle. `None` when the user cancels.
/// Returns only the file name, which is all the screen needs to say.
#[tauri::command]
pub(crate) async fn export_diagnostics(app: tauri::AppHandle) -> Result<Option<String>, String> {
    let data_root = app
        .path()
        .app_data_dir()
        .map_err(|_| "diagnostics_no_data_folder".to_string())?;
    let (sender, receiver) = std::sync::mpsc::channel();
    app.dialog()
        .file()
        .add_filter("Zip", &["zip"])
        .set_file_name(format!(
            "fung-diagnostics-{}.zip",
            chrono::Local::now().format("%Y%m%d-%H%M")
        ))
        .save_file(move |selection| {
            let _ = sender.send(selection.and_then(|value| value.into_path().ok()));
        });
    tauri::async_runtime::spawn_blocking(move || {
        let Some(destination) = receiver
            .recv_timeout(std::time::Duration::from_secs(300))
            .ok()
            .flatten()
        else {
            return Ok(None);
        };
        let user = std::env::var("USERNAME").ok();
        write_bundle(
            &destination,
            &logs_dir(&data_root),
            &system_summary(&data_root),
            user.as_deref(),
        )
        .inspect_err(|error| logging::log_line!("[diagnostics] {error}"))?;
        Ok(destination
            .file_name()
            .map(|name| name.to_string_lossy().into_owned()))
    })
    .await
    .map_err(|_| "diagnostics_export_interrupted".to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    fn entries(path: &Path) -> Vec<(String, String)> {
        let mut archive = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
        (0..archive.len())
            .map(|index| {
                let mut entry = archive.by_index(index).unwrap();
                let mut text = String::new();
                entry.read_to_string(&mut text).unwrap();
                (entry.name().unwrap().into_owned(), text)
            })
            .collect()
    }

    #[test]
    fn the_bundle_holds_only_the_summary_and_redacted_logs() {
        let root = tempfile::tempdir().unwrap();
        let logs = logs_dir(root.path());
        std::fs::create_dir_all(&logs).unwrap();
        std::fs::write(
            logs.join(logging::LOG_FILE),
            "newest token=abcdefgh12 C:\\Users\\somchai\\a.wav\n",
        )
        .unwrap();
        std::fs::write(logs.join("fung.1.log"), "older\n").unwrap();
        // None of these is a log file, wherever it sits.
        std::fs::write(logs.join("transcript.txt"), "what was said").unwrap();
        std::fs::write(logs.join("meeting.wav"), "audio").unwrap();
        std::fs::write(root.path().join("fung.db"), "database").unwrap();

        let destination = root.path().join("out.zip");
        write_bundle(&destination, &logs, "summary\n", Some("somchai")).unwrap();

        let found = entries(&destination);
        let names: Vec<&str> = found.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(names, ["summary.txt", "logs/fung.log", "logs/fung.1.log"]);
        assert_eq!(found[1].1, "newest token=<secret> <path>.wav\n");
        assert!(!root.path().join("out.zip.partial").exists());
    }

    #[test]
    fn a_failed_export_leaves_nothing_behind() {
        let root = tempfile::tempdir().unwrap();
        // A folder cannot be replaced by a file.
        let destination = root.path().join("taken.zip");
        std::fs::create_dir_all(destination.join("child")).unwrap();
        assert!(write_bundle(&destination, root.path(), "s", None).is_err());
        assert!(!root.path().join("taken.zip.partial").exists());
    }

    #[test]
    fn a_screen_error_is_cut_and_loses_what_it_quotes() {
        let line = ui_error_line("Error: ชื่อลูกค้า at `secret plan`");
        assert_eq!(line, "[ui] Error: <text> at `<text>`");
        assert!(ui_error_line(&"x".repeat(9000)).len() <= MAX_UI_ERROR_CHARS + 5);
    }

    #[test]
    fn the_summary_names_the_version_and_machine() {
        let summary = system_summary(&std::env::temp_dir());
        assert!(summary.starts_with(&format!("FUNG {}\n", env!("CARGO_PKG_VERSION"))));
        for field in ["os: ", "memory: ", "graphics: ", "free space"] {
            assert!(summary.contains(field), "{field}");
        }
        #[cfg(windows)]
        assert!(summary.contains("os: windows 10."), "{summary}");
        if let Ok(user) = std::env::var("USERNAME") {
            assert!(!summary.contains(&format!("\\{user}")));
        }
    }
}
