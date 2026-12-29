//! The programs that run, and ending one of them (`control/processController.ts`).

use serde::Serialize;

use crate::Read;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Program {
    /// "notepad", without ".exe".
    pub name: String,
    pub process: u32,
    /// The seconds of work it has had. 0: Windows does not say it for this one.
    pub worked: f64,
    /// Its memory now, in bytes.
    pub memory: u64,
}

/// # Errors
/// Windows did not say. That is not "none runs".
pub fn all() -> Read<Vec<Program>> {
    here::all()
}

/// Ends one, when it is still the one with this name. `false`: it still runs.
///
/// # Errors
/// It is another one now, or Windows did not allow it.
pub fn end(process: u32, name: &str) -> Read<bool> {
    here::end(process, name)
}

/// Starts or stops a service, and waits a while until it is so.
///
/// # Errors
/// There is no such service, or Windows did not allow it.
pub fn service(name: &str, run: bool) -> Read<()> {
    here::service(name, run)
}

#[cfg(not(windows))]
mod here {
    use super::Program;
    use crate::{NotRead, Read};

    pub fn all() -> Read<Vec<Program>> {
        Err(NotRead::OnlyWindows)
    }
    pub fn end(_: u32, _: &str) -> Read<bool> {
        Err(NotRead::OnlyWindows)
    }
    pub fn service(_: &str, _: bool) -> Read<()> {
        Err(NotRead::OnlyWindows)
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod here {
    use std::ptr::null;
    use std::thread::sleep;
    use std::time::{Duration, Instant};

    use windows_sys::Win32::Foundation::{FILETIME, WAIT_OBJECT_0};
    use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows_sys::Win32::System::Services::{
        CloseServiceHandle, ControlService, OpenSCManagerW, OpenServiceW, QueryServiceStatus, SC_HANDLE,
        SC_MANAGER_CONNECT, SERVICE_CONTROL_STOP, SERVICE_QUERY_STATUS, SERVICE_RUNNING, SERVICE_START, SERVICE_STATUS,
        SERVICE_STOP, SERVICE_STOPPED, StartServiceW,
    };
    use windows_sys::Win32::System::Threading::{
        GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
        QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject,
    };

    use super::Program;
    use crate::holders;
    use crate::win::{Handle, done, fault, text, wide};
    use crate::{NotRead, Read};

    fn open(process: u32, rights: u32) -> std::io::Result<Handle> {
        // SAFETY: the handle is closed when it is dropped.
        Handle::of(unsafe { OpenProcess(rights, 0, process) }, "OpenProcess")
    }

    fn seconds(time: FILETIME) -> f64 {
        #[allow(clippy::cast_precision_loss)]
        let steps = ((u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)) as f64;
        steps / 1e7
    }

    fn numbers(process: u32) -> Option<(f64, u64)> {
        let one = open(process, PROCESS_QUERY_LIMITED_INFORMATION).ok()?;
        let (mut begun, mut ended, mut inside, mut own) = Default::default();
        let mut memory = PROCESS_MEMORY_COUNTERS::default();
        let long = u32::try_from(size_of::<PROCESS_MEMORY_COUNTERS>()).unwrap_or(0);
        // SAFETY: every place has the size its call is told.
        unsafe {
            GetProcessTimes(one.raw(), &raw mut begun, &raw mut ended, &raw mut inside, &raw mut own);
            K32GetProcessMemoryInfo(one.raw(), &raw mut memory, long);
        }
        Some((seconds(inside) + seconds(own), memory.WorkingSetSize as u64))
    }

    pub fn all() -> Read<Vec<Program>> {
        let mut all: Vec<Program> = holders::programs()?
            .into_iter()
            .filter(|(process, _)| *process > 0)
            .map(|(process, name)| {
                let (worked, memory) = numbers(process).unwrap_or_default();
                Program {
                    name,
                    process,
                    worked,
                    memory,
                }
            })
            .collect();
        all.sort_by_key(|one| (one.name.to_lowercase(), one.process));
        Ok(all)
    }

    pub fn end(process: u32, name: &str) -> Read<bool> {
        let rights = PROCESS_TERMINATE | PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION;
        let one = open(process, rights)?;
        // The handle holds the program, so its number cannot go to another one from here on.
        let mut path = [0_u16; 1024];
        let mut long = 1024;
        // SAFETY: the place has `long` signs, and the handle is open.
        unsafe {
            done(
                QueryFullProcessImageNameW(one.raw(), 0, path.as_mut_ptr(), &raw mut long),
                "QueryFullProcessImageNameW",
            )?;
        }
        let path = text(&path).to_lowercase();
        let file = path.rsplit('\\').next().unwrap_or_default();
        if file.strip_suffix(".exe").unwrap_or(file) != name.to_lowercase() {
            return Err(NotRead::Refused(format!("process {process} is another program now")));
        }
        // SAFETY: as before.
        unsafe {
            done(TerminateProcess(one.raw(), 1), "TerminateProcess")?;
            Ok(WaitForSingleObject(one.raw(), 1_500) == WAIT_OBJECT_0)
        }
    }

    struct Door(SC_HANDLE);

    impl Door {
        fn of(handle: SC_HANDLE, call: &str) -> std::io::Result<Self> {
            if handle.is_null() {
                Err(fault(call))
            } else {
                Ok(Self(handle))
            }
        }
    }

    impl Drop for Door {
        fn drop(&mut self) {
            // SAFETY: it is open, and nobody uses it after this.
            unsafe { CloseServiceHandle(self.0) };
        }
    }

    pub fn service(name: &str, run: bool) -> Read<()> {
        let (does, state) = if run {
            (SERVICE_START, SERVICE_RUNNING)
        } else {
            (SERVICE_STOP, SERVICE_STOPPED)
        };
        let wanted = wide(name);
        // SAFETY: the name ends with a zero, and both doors are closed when they are dropped.
        unsafe {
            let manager = Door::of(OpenSCManagerW(null(), null(), SC_MANAGER_CONNECT), "OpenSCManagerW")?;
            let one = OpenServiceW(manager.0, wanted.as_ptr(), does | SERVICE_QUERY_STATUS);
            let one = Door::of(one, "OpenServiceW")?;
            let mut now = SERVICE_STATUS::default();
            done(QueryServiceStatus(one.0, &raw mut now), "QueryServiceStatus")?;
            if now.dwCurrentState == state {
                return Ok(());
            }
            if run {
                done(StartServiceW(one.0, 0, null()), "StartServiceW")?;
            } else {
                done(
                    ControlService(one.0, SERVICE_CONTROL_STOP, &raw mut now),
                    "ControlService",
                )?;
            }
            let begun = Instant::now();
            while begun.elapsed() < Duration::from_secs(20) {
                done(QueryServiceStatus(one.0, &raw mut now), "QueryServiceStatus")?;
                if now.dwCurrentState == state {
                    return Ok(());
                }
                sleep(Duration::from_millis(200));
            }
        }
        let still = if run { "did not run" } else { "still ran" };
        Err(NotRead::Refused(format!("the service {still} after 20 seconds")))
    }
}
