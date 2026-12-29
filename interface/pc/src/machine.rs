//! How the machine is doing: Windows itself, the processor, memory, disks and
//! network addresses (`perception/systemProbe.ts`). No name of the PC, no
//! number of a network card.

use serde::Serialize;

use crate::Read;

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Processor {
    pub model: String,
    pub cores: u32,
    pub usage_percent: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Memory {
    #[serde(rename = "totalGB")]
    pub total_gb: f64,
    #[serde(rename = "freeGB")]
    pub free_gb: f64,
    #[serde(rename = "usedPercent")]
    pub used_percent: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Disk {
    pub mount: String,
    #[serde(flatten)]
    pub room: Memory,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Address {
    pub name: String,
    pub ipv4: String,
    /// Reached only from this PC.
    pub internal: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Machine {
    pub platform: &'static str,
    pub release: String,
    pub version: String,
    pub arch: &'static str,
    pub cpu: Processor,
    pub memory: Memory,
    pub uptime_hours: f64,
    pub disks: Vec<Disk>,
    pub network: Vec<Address>,
}

/// What the processor did since the PC was started. Two of them make a load.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counted {
    pub busy: u64,
    pub idle: u64,
}

impl Counted {
    /// How busy it was from `before` to this one, in percent.
    pub fn since(self, before: Self) -> f64 {
        let (busy, idle) = (
            self.busy.saturating_sub(before.busy),
            self.idle.saturating_sub(before.idle),
        );
        if busy + idle == 0 {
            return 0.0;
        }
        tenth(100.0 * busy as f64 / (busy + idle) as f64)
    }
}

/// With one digit behind the dot.
#[allow(clippy::cast_precision_loss)]
pub fn tenth(n: f64) -> f64 {
    (n * 10.0).round() / 10.0
}

const GB: f64 = 1024.0 * 1024.0 * 1024.0;

impl Memory {
    #[allow(clippy::cast_precision_loss)]
    pub fn of(total: u64, free: u64) -> Self {
        let (total, free) = (total as f64, free as f64);
        Self {
            total_gb: tenth(total / GB),
            free_gb: tenth(free / GB),
            used_percent: if total > 0.0 {
                tenth(100.0 * (1.0 - free / total))
            } else {
                0.0
            },
        }
    }
}

/// # Errors
/// Windows did not say.
pub fn counted() -> Read<Counted> {
    here::counted()
}

/// `load`: from two countings.
///
/// # Errors
/// Windows did not say.
pub fn machine(load: f64) -> Read<Machine> {
    here::machine(load)
}

#[cfg(not(windows))]
mod here {
    use super::{Counted, Machine};
    use crate::{NotRead, Read};

    pub fn counted() -> Read<Counted> {
        Err(NotRead::OnlyWindows)
    }

    pub fn machine(_: f64) -> Read<Machine> {
        Err(NotRead::OnlyWindows)
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod here {
    use std::net::Ipv4Addr;
    use std::ptr::{null, null_mut};

    use windows_sys::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, ERROR_SUCCESS, FILETIME};
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST, GetAdaptersAddresses,
        IF_TYPE_SOFTWARE_LOOPBACK, IP_ADAPTER_ADDRESSES_LH,
    };
    use windows_sys::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};
    use windows_sys::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetLogicalDrives};
    use windows_sys::Win32::System::Registry::HKEY_LOCAL_MACHINE;
    use windows_sys::Win32::System::SystemInformation::{GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX};
    use windows_sys::Win32::System::Threading::{ALL_PROCESSOR_GROUPS, GetActiveProcessorCount, GetSystemTimes};

    use super::{Address, Counted, Disk, Machine, Memory, Processor, tenth};
    use crate::Read;
    use crate::win::{done, number_of, text_at, text_of, wide};

    pub fn counted() -> Read<Counted> {
        let [mut idle, mut kernel, mut user] = [FILETIME::default(); 3];
        // SAFETY: three places for three times.
        done(
            unsafe { GetSystemTimes(&raw mut idle, &raw mut kernel, &raw mut user) },
            "GetSystemTimes",
        )?;
        let time = |t: FILETIME| (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime);
        // Windows counts its rest as a part of its own work.
        let (idle, all) = (time(idle), time(kernel) + time(user));
        Ok(Counted {
            busy: all.saturating_sub(idle),
            idle,
        })
    }

    pub fn machine(load: f64) -> Read<Machine> {
        const SELF: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
        const FIRST_CORE: &str = r"HARDWARE\DESCRIPTION\System\CentralProcessor\0";
        let number = |name| number_of(HKEY_LOCAL_MACHINE, SELF, name);
        let text = |path, name| text_of(HKEY_LOCAL_MACHINE, path, name).map(|text| text.trim().to_owned());
        let build = text(SELF, "CurrentBuildNumber").unwrap_or_default();
        let version = text(SELF, "ProductName").unwrap_or_default();
        let is_11 = build.parse().is_ok_and(|build: u32| build >= 22_000);
        let mut memory = MEMORYSTATUSEX {
            dwLength: u32::try_from(size_of::<MEMORYSTATUSEX>()).unwrap_or(0),
            ..Default::default()
        };
        // SAFETY: the place says how long it is.
        done(unsafe { GlobalMemoryStatusEx(&raw mut memory) }, "GlobalMemoryStatusEx")?;
        // SAFETY: both only count.
        let (cores, up) = unsafe { (GetActiveProcessorCount(ALL_PROCESSOR_GROUPS), GetTickCount64()) };
        #[allow(clippy::cast_precision_loss)]
        let hours = up as f64 / 3_600_000.0;
        Ok(Machine {
            platform: "win32",
            release: format!(
                "{}.{}.{build}",
                number("CurrentMajorVersionNumber").unwrap_or(10),
                number("CurrentMinorVersionNumber").unwrap_or(0)
            ),
            // The registry of Windows 11 still says "Windows 10".
            version: if is_11 {
                version.replace("Windows 10", "Windows 11")
            } else {
                version
            },
            arch: if cfg!(target_arch = "x86_64") {
                "x64"
            } else {
                std::env::consts::ARCH
            },
            cpu: Processor {
                model: text(FIRST_CORE, "ProcessorNameString").unwrap_or_else(|| "unknown".into()),
                cores,
                usage_percent: load,
            },
            memory: Memory::of(memory.ullTotalPhys, memory.ullAvailPhys),
            uptime_hours: tenth(hours),
            disks: disks(),
            network: network(),
        })
    }

    /// C: to Z:, those that hold something. A: and B: can make Windows wait.
    fn disks() -> Vec<Disk> {
        // SAFETY: it only says which letters there are.
        let there = unsafe { GetLogicalDrives() };
        let letters = ('C'..='Z').zip(2..).filter(|(_, bit)| there & (1 << bit) != 0);
        let disk = |(letter, _)| {
            let mount = format!(r"{letter}:\");
            let (mut free, mut total) = (0, 0);
            let path = wide(&mount);
            // SAFETY: the path ends with a zero.
            let read = unsafe { GetDiskFreeSpaceExW(path.as_ptr(), &raw mut free, &raw mut total, null_mut()) };
            // Nothing in it, like a reader without a card.
            (read != 0 && total > 0).then(|| Disk {
                mount,
                room: Memory::of(total, free),
            })
        };
        letters.filter_map(disk).collect()
    }

    fn network() -> Vec<Address> {
        let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
        let mut size: u32 = 16 * 1024;
        let mut all = Vec::new();
        for _ in 0..4 {
            // In steps of eight bytes, as the lists in it need.
            let mut place = vec![0_u64; size as usize / 8 + 1];
            let first = place.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
            // SAFETY: `place` has at least `size` bytes.
            let read = unsafe { GetAdaptersAddresses(u32::from(AF_INET), flags, null(), first, &raw mut size) };
            if read == ERROR_BUFFER_OVERFLOW {
                continue;
            }
            if read != ERROR_SUCCESS {
                break;
            }
            // SAFETY: Windows made two lists in `place`, each ending with null.
            unsafe {
                let mut card = first.cast_const();
                while let Some(this) = card.as_ref() {
                    let name = text_at(this.FriendlyName);
                    let mut next = this.FirstUnicastAddress.cast_const();
                    while let Some(address) = next.as_ref() {
                        let socket = address.Address.lpSockaddr;
                        if (*socket).sa_family == AF_INET {
                            let four = (*socket.cast::<SOCKADDR_IN>()).sin_addr.S_un.S_addr;
                            all.push(Address {
                                name: name.clone(),
                                ipv4: Ipv4Addr::from(u32::from_be(four)).to_string(),
                                internal: this.IfType == IF_TYPE_SOFTWARE_LOOPBACK,
                            });
                        }
                        next = address.Next;
                    }
                    card = this.Next;
                }
            }
            break;
        }
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_load_is_what_happened_between_two_looks() {
        let before = Counted { busy: 100, idle: 900 };
        assert!((Counted { busy: 130, idle: 960 }.since(before) - 33.3).abs() < 1e-9);
        assert!(before.since(before).abs() < 1e-9, "no time went by");
        let half = Memory::of(12 << 30, 6 << 30);
        assert!((half.total_gb - 12.0).abs() < 1e-9 && (half.used_percent - 50.0).abs() < 1e-9);
    }
}
