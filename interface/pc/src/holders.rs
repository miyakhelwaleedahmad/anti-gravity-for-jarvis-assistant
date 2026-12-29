//! Which programs run, and which program listens on which port.

use std::collections::HashMap;
use std::net::IpAddr;

use crate::Read;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listener {
    pub port: u16,
    pub address: IpAddr,
    /// 0 when the system does not say.
    pub process: u32,
}

/// Every port somebody listens on.
///
/// # Errors
/// The system did not say. That is not "nobody listens".
pub fn listeners() -> Read<Vec<Listener>> {
    here::listeners()
}

/// The names of the programs that run, by process: "notepad", without ".exe".
///
/// # Errors
/// The system did not say.
pub fn programs() -> Read<HashMap<u32, String>> {
    here::programs()
}

/// Off Windows only for the tests of the project servers.
#[cfg(not(windows))]
mod here {
    use std::collections::HashMap;
    use std::fs;
    use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

    use super::Listener;
    use crate::Read;

    fn processes() -> std::io::Result<impl Iterator<Item = u32>> {
        let all = fs::read_dir("/proc")?.flatten();
        Ok(all.filter_map(|entry| entry.file_name().to_str()?.parse().ok()))
    }

    pub fn programs() -> Read<HashMap<u32, String>> {
        let name = |process: u32| fs::read_to_string(format!("/proc/{process}/comm")).ok();
        Ok(processes()?
            .filter_map(|process| Some((process, name(process)?.trim().to_owned())))
            .collect())
    }

    /// "0100007F" is 127.0.0.1: groups of four bytes, each written from behind.
    fn address(hex: &str) -> Option<IpAddr> {
        let groups = hex.as_bytes().chunks(8);
        let groups: Vec<u32> = groups
            .map(|group| u32::from_str_radix(std::str::from_utf8(group).ok()?, 16).ok())
            .collect::<Option<_>>()?;
        let bytes: Vec<u8> = groups.iter().flat_map(|group| group.to_le_bytes()).collect();
        if let Ok(four) = <[u8; 4]>::try_from(bytes.as_slice()) {
            return Some(Ipv4Addr::from(four).into());
        }
        <[u8; 16]>::try_from(bytes.as_slice())
            .ok()
            .map(|all| Ipv6Addr::from(all).into())
    }

    pub fn listeners() -> Read<Vec<Listener>> {
        let mut holders = HashMap::new();
        for process in processes()? {
            for open in fs::read_dir(format!("/proc/{process}/fd"))
                .into_iter()
                .flatten()
                .flatten()
            {
                let to = fs::read_link(open.path()).unwrap_or_default();
                let socket = to
                    .to_str()
                    .and_then(|to| to.strip_prefix("socket:[")?.strip_suffix(']'));
                if let Some(socket) = socket {
                    holders.insert(socket.to_owned(), process);
                }
            }
        }
        let mut all = Vec::new();
        for table in ["/proc/net/tcp", "/proc/net/tcp6"] {
            for line in fs::read_to_string(table).unwrap_or_default().lines().skip(1) {
                let parts: Vec<&str> = line.split_whitespace().collect();
                let (Some(at), Some(&"0A"), Some(socket)) = (parts.get(1), parts.get(3), parts.get(9)) else {
                    continue;
                };
                let Some((host, port)) = at.split_once(':') else {
                    continue;
                };
                if let (Some(address), Ok(port)) = (address(host), u16::from_str_radix(port, 16)) {
                    let process = holders.get(*socket).copied().unwrap_or(0);
                    all.push(Listener { port, address, process });
                }
            }
        }
        Ok(all)
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod here {
    use std::collections::HashMap;
    use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

    use windows_sys::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS};
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GetExtendedTcpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCP6TABLE_OWNER_PID, MIB_TCPROW_OWNER_PID,
        MIB_TCPTABLE_OWNER_PID, TCP_TABLE_OWNER_PID_LISTENER,
    };
    use windows_sys::Win32::Networking::WinSock::{AF_INET, AF_INET6};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
    };

    use super::Listener;
    use crate::win::{Handle, text};
    use crate::{NotRead, Read};

    pub fn programs() -> Read<HashMap<u32, String>> {
        // SAFETY: the picture of all processes is closed with `all`.
        let all = Handle::of(
            unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) },
            "CreateToolhelp32Snapshot",
        )?;
        let mut one = PROCESSENTRY32W {
            dwSize: u32::try_from(size_of::<PROCESSENTRY32W>()).unwrap_or(0),
            ..Default::default()
        };
        let mut programs = HashMap::new();
        // SAFETY: `one` says how long it is.
        let mut more = unsafe { Process32FirstW(all.raw(), &raw mut one) };
        while more != 0 {
            let file = text(&one.szExeFile);
            let cut = file.len().saturating_sub(4);
            let is_exe = file.get(cut..).is_some_and(|end| end.eq_ignore_ascii_case(".exe"));
            programs.insert(one.th32ProcessID, if is_exe { file[..cut].to_owned() } else { file });
            // SAFETY: as before.
            more = unsafe { Process32NextW(all.raw(), &raw mut one) };
        }
        Ok(programs)
    }

    /// The table of one kind of address, in steps of eight bytes.
    fn table(kind: u16) -> Read<Vec<u64>> {
        let mut size = 16 * 1024;
        for _ in 0..8 {
            let mut place = vec![0_u64; size as usize / 8 + 1];
            let at = place.as_mut_ptr().cast();
            let (kind, which) = (u32::from(kind), TCP_TABLE_OWNER_PID_LISTENER);
            // SAFETY: `place` has at least `size` bytes.
            match unsafe { GetExtendedTcpTable(at, &raw mut size, 0, kind, which, 0) } {
                ERROR_SUCCESS => return Ok(place),
                // It grew meanwhile.
                ERROR_INSUFFICIENT_BUFFER => size += 4096,
                code => {
                    let why = std::io::Error::from_raw_os_error(code.cast_signed());
                    return Err(NotRead::Refused(format!("GetExtendedTcpTable failed: {why}")));
                }
            }
        }
        Err(NotRead::Refused("the list of ports did not stop growing".into()))
    }

    /// Windows keeps a port in the first two bytes, the larger one first.
    fn port(raw: u32) -> u16 {
        let bytes = raw.to_le_bytes();
        u16::from_be_bytes([bytes[0], bytes[1]])
    }

    pub fn listeners() -> Read<Vec<Listener>> {
        let (four, six) = (table(AF_INET)?, table(AF_INET6)?);
        let mut all = Vec::new();
        // SAFETY: Windows filled both tables, and each says how many rows it has.
        unsafe {
            let table = four.as_ptr().cast::<MIB_TCPTABLE_OWNER_PID>();
            let rows = (&raw const (*table).table).cast::<MIB_TCPROW_OWNER_PID>();
            for row in std::slice::from_raw_parts(rows, (*table).dwNumEntries as usize) {
                all.push(Listener {
                    port: port(row.dwLocalPort),
                    address: IpAddr::V4(Ipv4Addr::from(u32::from_be(row.dwLocalAddr))),
                    process: row.dwOwningPid,
                });
            }
            let table = six.as_ptr().cast::<MIB_TCP6TABLE_OWNER_PID>();
            let rows = (&raw const (*table).table).cast::<MIB_TCP6ROW_OWNER_PID>();
            for row in std::slice::from_raw_parts(rows, (*table).dwNumEntries as usize) {
                all.push(Listener {
                    port: port(row.dwLocalPort),
                    address: IpAddr::V6(Ipv6Addr::from(row.ucLocalAddr)),
                    process: row.dwOwningPid,
                });
            }
        }
        Ok(all)
    }
}
