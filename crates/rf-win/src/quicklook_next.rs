//! One-way preview requests to QuickLook Next. Call only from a worker.

use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_IO_PENDING, ERROR_PIPE_BUSY, HANDLE};
use windows::Win32::Storage::FileSystem::{FILE_FLAG_OVERLAPPED, SECURITY_IDENTIFICATION, WriteFile};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, GetOverlappedResultEx, OVERLAPPED};
use windows::Win32::System::Threading::{CreateEventW, GetCurrentProcessId};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::core::PCWSTR;

const MAX_LINE: usize = 131_072;
const RETRY: Duration = Duration::from_millis(25);
const PIPE_WAIT: Duration = Duration::from_millis(200);
const START_WAIT: Duration = Duration::from_secs(6);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Toggle,
    Switch,
}

fn path_text(path: &Path) -> Option<&str> {
    let text = path.to_str()?;
    (path.is_absolute() && !text.contains(['|', '\0', '\r', '\n'])).then_some(text)
}

/// Only the explicitly chosen executable can be started; a bare filename is never searched for.
pub fn valid_executable(path: &Path) -> bool {
    path_text(path).is_some()
        && path.file_name().and_then(|s| s.to_str()).is_some_and(|s| s.eq_ignore_ascii_case("QuickLook.Next.App.exe"))
}

fn line(action: Action, path: &Path) -> Option<String> {
    let path = path_text(path)?;
    let verb = match action {
        Action::Toggle => "Toggle",
        Action::Switch => "Switch",
    };
    (verb.len() + path.len() + 2 <= MAX_LINE).then(|| format!("{verb}|{path}\n"))
}

fn pipe_in_session(sid: &str, session: u32) -> String {
    format!(r"\\.\pipe\QuickLook.Next.Preview.v1.{sid}.{session}")
}

fn pipe() -> Option<String> {
    let sid = crate::dock::startuser::current_sid()?;
    let mut session = 0;
    // Unlike the single-instance pipe, this protocol has no fallback session on a lookup failure.
    unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut session) }.ok()?;
    Some(pipe_in_session(&sid, session))
}

fn open(pipe: &str) -> io::Result<File> {
    // A listener only needs to identify us, not issue requests under our token.
    OpenOptions::new().write(true).custom_flags(FILE_FLAG_OVERLAPPED.0).security_qos_flags(SECURITY_IDENTIFICATION.0).open(pipe)
}

fn write_line(pipe: &File, line: &str) -> windows::core::Result<bool> {
    let handle = HANDLE(pipe.as_raw_handle());
    let event = unsafe { CreateEventW(None, true, false, PCWSTR::null())? };
    let _event = unsafe { OwnedHandle::from_raw_handle(event.0) };
    let mut pending = OVERLAPPED { hEvent: event, ..Default::default() };
    let mut written = 0;
    // The receiver may stop reading with a large line in flight. Bound the write as well as the connects.
    unsafe {
        if let Err(e) = WriteFile(handle, Some(line.as_bytes()), None, Some(&mut pending))
            && e.code() != ERROR_IO_PENDING.to_hresult()
        {
            return Err(e);
        }
        if let Err(e) = GetOverlappedResultEx(handle, &pending, &mut written, 400, false) {
            let _ = CancelIoEx(handle, Some(&pending));
            // Cancellation is asynchronous; keep the event, OVERLAPPED and buffer alive until completion.
            let _ = GetOverlappedResult(handle, &pending, &mut written, true);
            return Err(e);
        }
    }
    Ok(written as usize == line.len())
}

/// True means the whole line was written, not that a preview opened. Once connected, never resend (even after a write error).
/// `current` lets the caller discard a superseded selection while waiting for a listener.
pub fn send(action: Action, path: &Path, exe: &Path, current: impl Fn() -> bool) -> bool {
    let (Some(line), Some(pipe)) = (line(action, path), pipe()) else { return false };
    let mut until = Instant::now() + PIPE_WAIT;
    let mut saw_busy = false;
    let mut started = false;
    while current() {
        match open(&pipe) {
            Ok(file) => return current() && write_line(&file, &line).unwrap_or(false),
            Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY.0 as i32) => saw_busy = true,
            Err(e) if e.raw_os_error() == Some(ERROR_FILE_NOT_FOUND.0 as i32) => {
                // Let a listener between connections come back before treating it as absent. Switch only ever connects.
                if Instant::now() >= until && action == Action::Toggle && !saw_busy && !started && valid_executable(exe) && current() {
                    match std::process::Command::new(exe).current_dir(exe.parent().unwrap()).arg("--external-preview").spawn() {
                        Ok(_) => {
                            started = true;
                            until = Instant::now() + START_WAIT;
                        }
                        Err(e) => {
                            log::warn!("QuickLook Next could not start {}: {e}", exe.display());
                            return false;
                        }
                    }
                }
            }
            Err(_) => return false,
        }
        if Instant::now() >= until {
            return false;
        }
        std::thread::sleep(RETRY);
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;

    #[test]
    fn next_wire_format_and_session() {
        let path = Path::new(r"C:\A folder\örnek.pdf");
        assert_eq!(line(Action::Toggle, path).unwrap().as_bytes(), "Toggle|C:\\A folder\\örnek.pdf\n".as_bytes());
        assert_eq!(line(Action::Switch, path).unwrap(), "Switch|C:\\A folder\\örnek.pdf\n");
        assert_eq!(pipe_in_session("S-1-5-21-456", 123), r"\\.\pipe\QuickLook.Next.Preview.v1.S-1-5-21-456.123");
        assert!(pipe().unwrap().starts_with(r"\\.\pipe\QuickLook.Next.Preview.v1.S-1-"));
    }

    #[test]
    fn invalid_and_oversized_lines_are_not_sent() {
        for path in ["", "relative", r"C:relative", r"\rooted", "C:\\a|b", "C:\\a\0b", "C:\\a\rb", "C:\\a\nb"] {
            assert!(line(Action::Toggle, Path::new(path)).is_none(), "{path:?}");
        }
        let mut wide: Vec<_> = r"C:\a".encode_utf16().collect();
        wide.push(0xD800);
        assert!(line(Action::Toggle, Path::new(&OsString::from_wide(&wide))).is_none());
        let mut path = format!("C:\\{}x", "ä".repeat((MAX_LINE - 12) / 2));
        assert_eq!(line(Action::Toggle, Path::new(&path)).unwrap().len(), MAX_LINE);
        path.push('x');
        assert!(line(Action::Toggle, Path::new(&path)).is_none());
    }

    #[test]
    fn the_pipe_receives_one_line_followed_by_eof() {
        use std::io::Read;
        use windows::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_INBOUND};
        use windows::Win32::System::Pipes::{CreateNamedPipeW, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT};

        // Never connect to an installed previewer during a test.
        let name = format!(r"\\.\pipe\rustyfiles-next-test-{}", std::process::id());
        let wide = crate::wide::wide(&name);
        let server = unsafe {
            CreateNamedPipeW(
                PCWSTR(wide.as_ptr()), PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_TYPE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS, 1, 0, 4096, 0, None,
            )
        };
        assert!(!server.is_invalid(), "{}", io::Error::last_os_error());
        let mut server = unsafe { File::from_raw_handle(server.0) };
        let client = open(&name).unwrap();
        let request = line(Action::Toggle, Path::new(r"C:\çizim.png")).unwrap();
        assert!(write_line(&client, &request).unwrap());
        drop(client);
        let mut received = Vec::new();
        server.read_to_end(&mut received).unwrap();
        assert_eq!(received, request.as_bytes());
    }

    #[test]
    fn only_an_explicit_next_executable_can_be_started() {
        assert!(valid_executable(Path::new(r"D:\QuickLook Next\App\QuickLook.Next.App.exe")));
        assert!(!valid_executable(Path::new("QuickLook.Next.App.exe")));
        assert!(!valid_executable(Path::new(r"D:\QuickLook.exe")));
    }
}
