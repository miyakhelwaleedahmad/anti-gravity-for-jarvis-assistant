//! A program and everything it starts, held together (`system/windowsJob.ts`,
//! `system/processContainer.ts`). Windows ends them all when the cage is
//! dropped, also when JARVIS crashes: a job object, of which JARVIS has the only
//! handle. It has no name, so nobody else can open it, and no program inherits it.
//!
//! Not in it: a program that something else starts for it (a Windows service, a
//! scheduled task).

use std::io;
use std::process::Command;

/// One program in a cage. JARVIS keeps a handle on exactly this one, so its
/// number cannot go to another program meanwhile.
#[derive(Debug)]
pub struct Held {
    pub process: u32,
    here: here::Held,
}

impl Held {
    /// # Errors
    /// The system did not say.
    pub fn has_ended(&self) -> io::Result<bool> {
        self.here.has_ended()
    }
}

#[derive(Debug)]
pub struct Cage(here::Cage);

impl Cage {
    /// # Errors
    /// Windows makes none.
    pub fn new() -> io::Result<Self> {
        here::Cage::new().map(Self)
    }

    /// Before the start of the program: it has no window, and waits until it is in the cage.
    pub fn prepare(command: &mut Command) {
        here::prepare(command);
    }

    /// Puts the program in, and lets it run. It was started from a command that
    /// was prepared, and its `Child` is still there: so `process` is this one.
    ///
    /// # Errors
    /// It is not in the cage, and has not begun.
    pub fn hold(&mut self, process: u32) -> io::Result<()> {
        self.0.hold(process)
    }

    /// The programs in it now.
    ///
    /// # Errors
    /// The system did not say.
    pub fn programs(&self) -> io::Result<Vec<u32>> {
        self.0.programs()
    }

    /// A handle on each program in it. One that has just ended is left out.
    ///
    /// # Errors
    /// The system did not say, or lets nobody near one of them.
    pub fn take_hold(&self) -> io::Result<Vec<Held>> {
        let all = self.programs()?;
        let held = all.into_iter().map(|process| {
            let here = self.0.held(process)?;
            Ok(here.map(|here| Held { process, here }))
        });
        held.filter_map(Result::transpose).collect()
    }

    /// Ends every program in it.
    ///
    /// # Errors
    /// The system did not do it.
    pub fn end(&self) -> io::Result<()> {
        self.0.end()
    }

    /// Lets what is still in it run on without the cage.
    ///
    /// # Errors
    /// The system did not do it: they end with the cage.
    pub fn open(self) -> io::Result<()> {
        self.0.open()
    }
}

/// Only for the tests: a group of processes stands in for the job. A program
/// that leaves its group gets out, which no program can do on Windows.
#[cfg(not(windows))]
mod here {
    use std::os::unix::process::CommandExt as _;
    use std::process::{Command, Stdio};
    use std::{fs, io};

    #[derive(Debug)]
    pub struct Held {
        process: u32,
        since: String,
    }

    /// Its group, and when it began. Nothing for one that has ended.
    fn look(process: u32) -> Option<(u32, String)> {
        let line = fs::read_to_string(format!("/proc/{process}/stat")).ok()?;
        let parts: Vec<&str> = line.rsplit_once(") ")?.1.split(' ').collect();
        (!matches!(parts[0], "Z" | "X")).then(|| (parts[2].parse().unwrap_or(0), parts[19].to_owned()))
    }

    impl Held {
        #[allow(clippy::unnecessary_wraps, reason = "Windows can refuse")]
        pub fn has_ended(&self) -> io::Result<bool> {
            Ok(look(self.process).is_none_or(|(_, since)| since != self.since))
        }
    }

    #[derive(Debug)]
    pub struct Cage {
        group: Option<u32>,
    }

    pub fn prepare(command: &mut Command) {
        command.process_group(0);
    }

    impl Cage {
        #[allow(clippy::unnecessary_wraps, reason = "Windows can refuse")]
        pub fn new() -> io::Result<Self> {
            Ok(Self { group: None })
        }

        #[allow(clippy::unnecessary_wraps, reason = "Windows can refuse")]
        pub fn hold(&mut self, process: u32) -> io::Result<()> {
            self.group = Some(process);
            Ok(())
        }

        pub fn programs(&self) -> io::Result<Vec<u32>> {
            let all = fs::read_dir("/proc")?.flatten();
            let all = all.filter_map(|entry| entry.file_name().to_str()?.parse().ok());
            Ok(all
                .filter(|process| look(*process).is_some_and(|(group, _)| Some(group) == self.group))
                .collect())
        }

        #[allow(clippy::unnecessary_wraps, reason = "Windows can refuse")]
        pub fn held(&self, process: u32) -> io::Result<Option<Held>> {
            let there = look(process).filter(|(group, _)| Some(*group) == self.group);
            Ok(there.map(|(_, since)| Held { process, since }))
        }

        pub fn end(&self) -> io::Result<()> {
            if let Some(group) = self.group.filter(|_| self.programs().is_ok_and(|all| !all.is_empty())) {
                let mut kill = Command::new("kill");
                kill.args(["-KILL", "--", &format!("-{group}")]);
                kill.stdout(Stdio::null()).stderr(Stdio::null()).status()?;
            }
            Ok(())
        }

        #[allow(clippy::unnecessary_wraps, reason = "Windows can refuse")]
        pub fn open(mut self) -> io::Result<()> {
            self.group = None;
            Ok(())
        }
    }

    impl Drop for Cage {
        fn drop(&mut self) {
            let _ = self.end();
        }
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod here {
    use std::io;
    use std::os::windows::process::CommandExt as _;
    use std::process::Command;
    use std::ptr::{null, null_mut};

    use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_MORE_DATA, WAIT_OBJECT_0, WAIT_TIMEOUT};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
    };
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectBasicProcessIdList, JobObjectExtendedLimitInformation,
        QueryInformationJobObject, SetInformationJobObject, TerminateJobObject,
    };
    use windows_sys::Win32::System::Threading::{
        CREATE_NO_WINDOW, CREATE_SUSPENDED, OpenProcess, OpenThread, PROCESS_SET_QUOTA, PROCESS_SYNCHRONIZE,
        PROCESS_TERMINATE, ResumeThread, THREAD_SUSPEND_RESUME, WaitForSingleObject,
    };

    use crate::win::{Handle, done, fault};

    #[derive(Debug)]
    pub struct Held(Handle);

    impl Held {
        pub fn has_ended(&self) -> io::Result<bool> {
            // SAFETY: the handle is open, and it does not wait.
            match unsafe { WaitForSingleObject(self.0.raw(), 0) } {
                WAIT_OBJECT_0 => Ok(true),
                WAIT_TIMEOUT => Ok(false),
                _ => Err(fault("WaitForSingleObject")),
            }
        }
    }

    #[derive(Debug)]
    pub struct Cage(Handle);

    pub fn prepare(command: &mut Command) {
        command.creation_flags(CREATE_NO_WINDOW | CREATE_SUSPENDED);
    }

    /// Lets a program begin that was started asleep.
    fn wake(process: u32) -> io::Result<()> {
        // SAFETY: the picture of all threads is closed with `all`.
        let all = Handle::of(
            unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) },
            "CreateToolhelp32Snapshot",
        )?;
        let mut one = THREADENTRY32 {
            dwSize: u32::try_from(size_of::<THREADENTRY32>()).unwrap_or(0),
            ..Default::default()
        };
        let mut woken = false;
        // SAFETY: `one` says how long it is.
        let mut more = unsafe { Thread32First(all.raw(), &raw mut one) };
        while more != 0 {
            if one.th32OwnerProcessID == process {
                // SAFETY: the handle is closed at the end of this block.
                unsafe {
                    let thread = Handle::of(OpenThread(THREAD_SUSPEND_RESUME, 0, one.th32ThreadID), "OpenThread")?;
                    if ResumeThread(thread.raw()) == u32::MAX {
                        return Err(fault("ResumeThread"));
                    }
                }
                woken = true;
            }
            // SAFETY: as before.
            more = unsafe { Thread32Next(all.raw(), &raw mut one) };
        }
        if woken {
            Ok(())
        } else {
            Err(io::Error::other("the program has no thread to begin with"))
        }
    }

    impl Cage {
        pub fn new() -> io::Result<Self> {
            // SAFETY: no name, and nobody inherits it.
            let cage = Self(Handle::of(
                unsafe { CreateJobObjectW(null(), null()) },
                "CreateJobObjectW",
            )?);
            cage.set(JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE)?;
            Ok(cage)
        }

        /// No flag lets a program out, so none can leave.
        fn set(&self, flags: u32) -> io::Result<()> {
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags = flags;
            let long = u32::try_from(size_of_val(&limits)).unwrap_or(0);
            let place = (&raw const limits).cast();
            // SAFETY: `place` has `long` bytes.
            let set = unsafe { SetInformationJobObject(self.0.raw(), JobObjectExtendedLimitInformation, place, long) };
            done(set, "SetInformationJobObject")
        }

        /// Asked while a handle on it is open: its number cannot be another program's then.
        fn has(&self, process: u32) -> io::Result<bool> {
            Ok(self.programs()?.contains(&process))
        }

        pub fn hold(&mut self, process: u32) -> io::Result<()> {
            let rights = PROCESS_SET_QUOTA | PROCESS_TERMINATE;
            // SAFETY: the handle is closed at the end.
            let it = Handle::of(unsafe { OpenProcess(rights, 0, process) }, "OpenProcess")?;
            // SAFETY: both handles are open.
            done(
                unsafe { AssignProcessToJobObject(self.0.raw(), it.raw()) },
                "AssignProcessToJobObject",
            )?;
            if !self.has(process)? {
                return Err(io::Error::other("Windows says that the program is not in its job"));
            }
            wake(process)
        }

        pub fn programs(&self) -> io::Result<Vec<u32>> {
            // Two numbers of four bytes, then one of eight for each program.
            let mut room = 64;
            loop {
                let mut list = vec![0_u64; 1 + room];
                let long = u32::try_from(list.len() * 8).unwrap_or(u32::MAX);
                let place = list.as_mut_ptr().cast();
                // SAFETY: `place` has `long` bytes.
                let read = unsafe {
                    QueryInformationJobObject(self.0.raw(), JobObjectBasicProcessIdList, place, long, null_mut())
                };
                let why = io::Error::last_os_error();
                let (all, listed) = (list[0] & 0xFFFF_FFFF, list[0] >> 32);
                let too_many = read == 0 && why.raw_os_error() == Some(ERROR_MORE_DATA.cast_signed());
                if (too_many || (read != 0 && listed < all)) && room < 65_536 {
                    room *= 4;
                    continue;
                }
                if read == 0 {
                    return Err(io::Error::new(
                        why.kind(),
                        format!("QueryInformationJobObject failed: {why}"),
                    ));
                }
                let listed = usize::try_from(listed).unwrap_or(0).min(room);
                return Ok(list[1..=listed]
                    .iter()
                    .filter_map(|id| u32::try_from(*id).ok())
                    .collect());
            }
        }

        pub fn held(&self, process: u32) -> io::Result<Option<Held>> {
            // SAFETY: the handle is closed when it is dropped.
            let it = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, process) };
            if it.is_null() {
                let why = fault("OpenProcess");
                let refused = io::Error::last_os_error().raw_os_error() == Some(ERROR_ACCESS_DENIED.cast_signed());
                // It has ended since the list was read.
                return if refused { Err(why) } else { Ok(None) };
            }
            let it = Handle::of(it, "OpenProcess")?;
            // Its number can have gone to another program.
            Ok(self.has(process)?.then_some(Held(it)))
        }

        pub fn end(&self) -> io::Result<()> {
            // SAFETY: the handle is open.
            done(unsafe { TerminateJobObject(self.0.raw(), 1) }, "TerminateJobObject")
        }

        pub fn open(self) -> io::Result<()> {
            self.set(0)
        }
    }
}
