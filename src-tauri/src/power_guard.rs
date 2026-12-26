//! Keeps the PC awake while a recording is running (CAP-01).
//!
//! A power request is owned by the process, not by a thread, so it survives
//! the hand-over from the command that starts a capture to the coordinator
//! that runs it. Windows drops the request by itself if FUNG dies.
//!
//! It blocks idle sleep only. Closing the lid, the power button and a manual
//! Sleep still win, and on battery a Modern Standby PC may end the request.

#[derive(Debug)]
pub(crate) struct AwakeHold {
    #[cfg(windows)]
    _request: PowerRequest,
}

impl AwakeHold {
    /// `None` means Windows refused the request. The caller records anyway:
    /// a recording that might be cut short by sleep is better than none.
    #[cfg(windows)]
    pub(crate) fn acquire() -> Option<Self> {
        match PowerRequest::new("FUNG is recording a meeting") {
            Ok(request) => Some(Self { _request: request }),
            Err(error) => {
                crate::logging::log_line!("[power] recording without a sleep block: {error}");
                None
            }
        }
    }

    #[cfg(not(windows))]
    pub(crate) fn acquire() -> Option<Self> {
        None
    }
}

#[cfg(windows)]
#[derive(Debug)]
struct PowerRequest {
    /// Closing the handle ends the request.
    _handle: std::os::windows::io::OwnedHandle,
}

#[cfg(windows)]
impl PowerRequest {
    fn new(reason: &str) -> std::io::Result<Self> {
        use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
        use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
        use windows_sys::Win32::System::Power::{
            PowerCreateRequest, PowerRequestExecutionRequired, PowerRequestSystemRequired,
            PowerSetRequest,
        };
        use windows_sys::Win32::System::SystemServices::POWER_REQUEST_CONTEXT_VERSION;
        use windows_sys::Win32::System::Threading::{
            POWER_REQUEST_CONTEXT_SIMPLE_STRING, REASON_CONTEXT, REASON_CONTEXT_0,
        };

        let mut reason: Vec<u16> = reason.encode_utf16().chain(Some(0)).collect();
        let context = REASON_CONTEXT {
            Version: POWER_REQUEST_CONTEXT_VERSION,
            Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING,
            Reason: REASON_CONTEXT_0 {
                SimpleReasonString: reason.as_mut_ptr(),
            },
        };
        // SAFETY: `context` and the NUL-terminated string it points to outlive
        // the call, and Windows copies the reason.
        let raw = unsafe { PowerCreateRequest(&context) };
        if raw.is_null() || raw == INVALID_HANDLE_VALUE {
            return Err(std::io::Error::last_os_error());
        }
        // SAFETY: a valid handle that nothing else owns. Closing it also
        // clears every request set on it.
        let handle = unsafe { OwnedHandle::from_raw_handle(raw) };
        // SAFETY: the handle is valid for both calls.
        if unsafe { PowerSetRequest(handle.as_raw_handle(), PowerRequestSystemRequired) } == 0 {
            return Err(std::io::Error::last_os_error());
        }
        // Modern Standby needs this one as well. Older power models reject
        // it, and the request above is then enough on its own.
        // SAFETY: as above.
        unsafe { PowerSetRequest(handle.as_raw_handle(), PowerRequestExecutionRequired) };
        Ok(Self { _handle: handle })
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    /// The execution state Windows reports for the whole system, which needs
    /// no administrator rights to read.
    fn system_required() -> bool {
        use windows_sys::Win32::System::Power::{
            CallNtPowerInformation, SystemExecutionState, ES_SYSTEM_REQUIRED,
        };
        let mut state = 0u32;
        // SAFETY: the output buffer is a writable u32 of the stated size.
        let status = unsafe {
            CallNtPowerInformation(
                SystemExecutionState,
                std::ptr::null(),
                0,
                (&mut state as *mut u32).cast(),
                std::mem::size_of::<u32>() as u32,
            )
        };
        assert_eq!(status, 0, "Windows did not report its execution state");
        state & ES_SYSTEM_REQUIRED != 0
    }

    #[test]
    fn windows_reports_the_system_as_required_while_the_hold_exists() {
        let hold = AwakeHold::acquire().expect("Windows accepts a power request");
        assert!(system_required());
        // Another program may hold its own request, so the state after the
        // drop says nothing about this one.
        drop(hold);
    }
}
