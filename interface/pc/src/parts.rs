//! What the PC has: graphics cards, screens, sound, cameras, installed programs
//! and services (`perception/windows_probe.ps1`).

use crate::Read;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Graphics {
    pub name: String,
    pub driver: String,
    pub memory: Option<u64>,
    /// Of the screen it shows now.
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub refresh: Option<u32>,
    pub works: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Screen {
    pub name: String,
    pub is_main: bool,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// Something that is plugged in or built in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    pub name: String,
    pub maker: String,
    pub kind: Kind,
    /// Windows reports no problem with it.
    pub works: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A sound card.
    Sound,
    /// A microphone or a loudspeaker.
    SoundEnd,
    Camera,
    /// A scanner, or an older camera.
    Image,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct App {
    pub name: String,
    pub version: String,
    pub publisher: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Service {
    pub name: String,
    pub display: String,
    /// "Running"
    pub status: &'static str,
    /// "Automatic"
    pub start: &'static str,
}

/// # Errors
/// Windows did not say.
pub fn graphics() -> Read<Vec<Graphics>> {
    here::graphics()
}

/// # Errors
/// Windows did not say.
pub fn screens() -> Read<Vec<Screen>> {
    here::screens()
}

/// # Errors
/// Windows did not say.
pub fn devices(kinds: &[Kind]) -> Read<Vec<Device>> {
    here::devices(kinds)
}

/// The installed programs, by name.
///
/// # Errors
/// Only off Windows.
pub fn apps() -> Read<Vec<App>> {
    here::apps()
}

/// # Errors
/// Windows did not say.
pub fn services() -> Read<Vec<Service>> {
    here::services()
}

#[cfg(not(windows))]
mod here {
    use super::{App, Device, Graphics, Kind, Screen, Service};
    use crate::{NotRead, Read};

    pub fn graphics() -> Read<Vec<Graphics>> {
        Err(NotRead::OnlyWindows)
    }
    pub fn screens() -> Read<Vec<Screen>> {
        Err(NotRead::OnlyWindows)
    }
    pub fn devices(_: &[Kind]) -> Read<Vec<Device>> {
        Err(NotRead::OnlyWindows)
    }
    pub fn apps() -> Read<Vec<App>> {
        Err(NotRead::OnlyWindows)
    }
    pub fn services() -> Read<Vec<Service>> {
        Err(NotRead::OnlyWindows)
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod here {
    use std::collections::HashSet;
    use std::ptr::{null, null_mut};

    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
        CM_Get_DevNode_Status, DIGCF_PRESENT, HDEVINFO, SETUP_DI_REGISTRY_PROPERTY, SP_DEVINFO_DATA, SPDRP_DEVICEDESC,
        SPDRP_DRIVER, SPDRP_FRIENDLYNAME, SPDRP_MFG, SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInfo,
        SetupDiGetClassDevsW, SetupDiGetDeviceRegistryPropertyW,
    };
    use windows_sys::Win32::Foundation::{ERROR_MORE_DATA, LPARAM, RECT};
    use windows_sys::Win32::Graphics::Gdi::{
        DEVMODEW, DISPLAY_DEVICE_ATTACHED_TO_DESKTOP, DISPLAY_DEVICEW, ENUM_CURRENT_SETTINGS, EnumDisplayDevicesW,
        EnumDisplayMonitors, EnumDisplaySettingsW, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW,
    };
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    use windows_sys::Win32::System::Services::{
        CloseServiceHandle, ENUM_SERVICE_STATUS_PROCESSW, EnumServicesStatusExW, OpenSCManagerW, OpenServiceW,
        QUERY_SERVICE_CONFIGW, QueryServiceConfigW, SC_ENUM_PROCESS_INFO, SC_HANDLE, SC_MANAGER_ENUMERATE_SERVICE,
        SERVICE_QUERY_CONFIG, SERVICE_STATE_ALL, SERVICE_WIN32,
    };
    use windows_sys::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext};
    use windows_sys::Win32::UI::WindowsAndMessaging::MONITORINFOF_PRIMARY;
    use windows_sys::core::{BOOL, GUID};

    use super::{App, Device, Graphics, Kind, Screen, Service};
    use crate::Read;
    use crate::win::{done, fault, keys_in, number_of, text, text_at, text_of, wide};

    // ── Devices ──────────────────────────────────────────────────────────────

    const GRAPHICS: GUID = GUID::from_u128(0x4d36e968_e325_11ce_bfc1_08002be10318);

    fn class(kind: Kind) -> GUID {
        GUID::from_u128(match kind {
            Kind::Sound => 0x4d36e96c_e325_11ce_bfc1_08002be10318,
            Kind::SoundEnd => 0xc166523c_fe0c_4a94_a586_f1a80cfbbf3e,
            Kind::Camera => 0xca3e7ab9_b4c3_4ae6_8251_579ef933890f,
            Kind::Image => 0x6bdd1fc6_810f_11d0_bec7_08002be2092f,
        })
    }

    struct List(HDEVINFO);

    impl Drop for List {
        fn drop(&mut self) {
            // SAFETY: it is open, and nobody uses it after this.
            unsafe { SetupDiDestroyDeviceInfoList(self.0) };
        }
    }

    impl List {
        fn text(&self, device: &SP_DEVINFO_DATA, what: SETUP_DI_REGISTRY_PROPERTY) -> String {
            let mut place = [0_u16; 512];
            let at = place.as_mut_ptr().cast();
            // SAFETY: the place has 1024 bytes, and the last sign stays a zero.
            unsafe { SetupDiGetDeviceRegistryPropertyW(self.0, device, what, null_mut(), at, 1022, null_mut()) };
            text(&place)
        }
    }

    /// What `see` makes of every device of a class that is there now.
    fn each<T>(class: &GUID, mut see: impl FnMut(&List, &SP_DEVINFO_DATA, bool) -> T) -> Read<Vec<T>> {
        // SAFETY: the list is closed with `all`.
        let all = unsafe { SetupDiGetClassDevsW(class, null(), null_mut(), DIGCF_PRESENT) };
        if all == -1 {
            return Err(fault("SetupDiGetClassDevsW").into());
        }
        let all = List(all);
        let mut seen = Vec::new();
        for at in 0.. {
            let mut one = SP_DEVINFO_DATA {
                cbSize: u32::try_from(size_of::<SP_DEVINFO_DATA>()).unwrap_or(0),
                ..Default::default()
            };
            let (mut status, mut problem) = (0, 0);
            // SAFETY: `one` says how long it is.
            let works = unsafe {
                if SetupDiEnumDeviceInfo(all.0, at, &raw mut one) == 0 {
                    break;
                }
                CM_Get_DevNode_Status(&raw mut status, &raw mut problem, one.DevInst, 0) == 0 && problem == 0
            };
            seen.push(see(&all, &one, works));
        }
        Ok(seen)
    }

    pub fn devices(kinds: &[Kind]) -> Read<Vec<Device>> {
        let mut all = Vec::new();
        for kind in kinds {
            all.extend(each(&class(*kind), |list, one, works| {
                let friendly = list.text(one, SPDRP_FRIENDLYNAME);
                Device {
                    name: if friendly.is_empty() {
                        list.text(one, SPDRP_DEVICEDESC)
                    } else {
                        friendly
                    },
                    maker: list.text(one, SPDRP_MFG),
                    kind: *kind,
                    works,
                }
            })?);
        }
        Ok(all)
    }

    /// What each graphics card shows now, by the card's name.
    fn shown() -> Vec<(String, DEVMODEW)> {
        let mut all = Vec::new();
        for at in 0.. {
            let mut one = DISPLAY_DEVICEW {
                cb: u32::try_from(size_of::<DISPLAY_DEVICEW>()).unwrap_or(0),
                ..Default::default()
            };
            let mut mode = DEVMODEW {
                dmSize: u16::try_from(size_of::<DEVMODEW>()).unwrap_or(0),
                ..Default::default()
            };
            // SAFETY: both places say how long they are.
            unsafe {
                if EnumDisplayDevicesW(null(), at, &raw mut one, 0) == 0 {
                    break;
                }
                if one.StateFlags & DISPLAY_DEVICE_ATTACHED_TO_DESKTOP != 0
                    && EnumDisplaySettingsW(one.DeviceName.as_ptr(), ENUM_CURRENT_SETTINGS, &raw mut mode) != 0
                {
                    all.push((text(&one.DeviceString), mode));
                }
            }
        }
        all
    }

    pub fn graphics() -> Read<Vec<Graphics>> {
        let shown = shown();
        each(&GRAPHICS, |list, one, works| {
            let name = list.text(one, SPDRP_DEVICEDESC);
            let path = format!(
                r"SYSTEM\CurrentControlSet\Control\Class\{}",
                list.text(one, SPDRP_DRIVER)
            );
            let number = |name| number_of(HKEY_LOCAL_MACHINE, &path, name).filter(|n| *n > 0);
            let mode = shown.iter().find(|(card, _)| *card == name).map(|(_, mode)| mode);
            Graphics {
                driver: text_of(HKEY_LOCAL_MACHINE, &path, "DriverVersion").unwrap_or_default(),
                // The first says more than 4 GB, the second cannot.
                memory: number("HardwareInformation.qwMemorySize").or_else(|| number("HardwareInformation.MemorySize")),
                width: mode.map(|mode| mode.dmPelsWidth),
                height: mode.map(|mode| mode.dmPelsHeight),
                refresh: mode.map(|mode| mode.dmDisplayFrequency),
                name,
                works,
            }
        })
    }

    // ── Screens ──────────────────────────────────────────────────────────────

    unsafe extern "system" fn keep(screen: HMONITOR, _: HDC, _: *mut RECT, all: LPARAM) -> BOOL {
        // SAFETY: `screens` gives its own list, which lives until every screen was told.
        unsafe { (*(all as *mut Vec<HMONITOR>)).push(screen) };
        1
    }

    pub fn screens() -> Read<Vec<Screen>> {
        let mut all: Vec<HMONITOR> = Vec::new();
        let mut screens = Vec::new();
        // SAFETY: `keep` is called only while this call runs, and this thread sees
        // the screens as before afterwards. In between it sees real points, and
        // not those of a larger writing.
        unsafe {
            let before = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let told = done(
                EnumDisplayMonitors(null_mut(), null(), Some(keep), &raw mut all as LPARAM),
                "EnumDisplayMonitors",
            );
            for screen in all {
                let mut about = MONITORINFOEXW::default();
                about.monitorInfo.cbSize = u32::try_from(size_of::<MONITORINFOEXW>()).unwrap_or(0);
                if GetMonitorInfoW(screen, (&raw mut about).cast()) != 0 {
                    let place = about.monitorInfo.rcMonitor;
                    screens.push(Screen {
                        name: text(&about.szDevice),
                        is_main: about.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
                        x: place.left,
                        y: place.top,
                        width: place.right - place.left,
                        height: place.bottom - place.top,
                    });
                }
            }
            if !before.is_null() {
                SetThreadDpiAwarenessContext(before);
            }
            told?;
        }
        Ok(screens)
    }

    // ── Programs ─────────────────────────────────────────────────────────────

    #[allow(clippy::unnecessary_wraps, reason = "elsewhere it is not told")]
    pub fn apps() -> Read<Vec<App>> {
        let places = [
            (
                HKEY_LOCAL_MACHINE,
                r"Software\Microsoft\Windows\CurrentVersion\Uninstall",
            ),
            (
                HKEY_LOCAL_MACHINE,
                r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
            ),
            (
                HKEY_CURRENT_USER,
                r"Software\Microsoft\Windows\CurrentVersion\Uninstall",
            ),
        ];
        let mut seen = HashSet::new();
        let mut all = Vec::new();
        for (root, place) in places {
            for key in keys_in(root, place) {
                let path = format!(r"{place}\{key}");
                let word = |name| text_of(root, &path, name).unwrap_or_default();
                let name = word("DisplayName");
                if name.is_empty() || number_of(root, &path, "SystemComponent") == Some(1) {
                    continue;
                }
                let version = word("DisplayVersion");
                if seen.insert(format!("{name}|{version}").to_lowercase()) {
                    let publisher = word("Publisher");
                    all.push(App {
                        name,
                        version,
                        publisher,
                    });
                }
            }
        }
        all.sort_by_key(|app| app.name.to_lowercase());
        Ok(all)
    }

    // ── Services ─────────────────────────────────────────────────────────────

    struct Door(SC_HANDLE);

    impl Drop for Door {
        fn drop(&mut self) {
            // SAFETY: it is open, and nobody uses it after this.
            unsafe { CloseServiceHandle(self.0) };
        }
    }

    fn start(manager: &Door, name: &str) -> &'static str {
        let name = wide(name);
        // In steps of eight bytes; Windows needs at most 8 KB for it.
        let mut place = [0_u64; 1024];
        let config = place.as_mut_ptr().cast::<QUERY_SERVICE_CONFIGW>();
        let mut needs = 0;
        // SAFETY: the place has 8192 bytes.
        unsafe {
            let service = OpenServiceW(manager.0, name.as_ptr(), SERVICE_QUERY_CONFIG);
            if service.is_null() {
                return "";
            }
            let service = Door(service);
            if QueryServiceConfigW(service.0, config, 8192, &raw mut needs) == 0 {
                return "";
            }
            match (*config).dwStartType {
                0 => "Boot",
                1 => "System",
                2 => "Automatic",
                3 => "Manual",
                4 => "Disabled",
                _ => "",
            }
        }
    }

    pub fn services() -> Read<Vec<Service>> {
        // SAFETY: this PC, and the usual list.
        let manager = unsafe { OpenSCManagerW(null(), null(), SC_MANAGER_ENUMERATE_SERVICE) };
        if manager.is_null() {
            return Err(fault("OpenSCManagerW").into());
        }
        let manager = Door(manager);
        let mut all = Vec::new();
        let mut from = 0;
        loop {
            let mut place = vec![0_u64; 32 * 1024];
            let at = place.as_mut_ptr().cast::<u8>();
            let long = u32::try_from(place.len() * 8).unwrap_or(0);
            let (mut needs, mut n) = (0, 0);
            // SAFETY: the place has `long` bytes, and its texts are read while it lives.
            unsafe {
                let read = EnumServicesStatusExW(
                    manager.0,
                    SC_ENUM_PROCESS_INFO,
                    SERVICE_WIN32,
                    SERVICE_STATE_ALL,
                    at,
                    long,
                    &raw mut needs,
                    &raw mut n,
                    &raw mut from,
                    null(),
                );
                let why = fault("EnumServicesStatusExW");
                let more =
                    read == 0 && std::io::Error::last_os_error().raw_os_error() == Some(ERROR_MORE_DATA.cast_signed());
                if read == 0 && !more {
                    return Err(why.into());
                }
                let rows = at.cast::<ENUM_SERVICE_STATUS_PROCESSW>();
                for row in std::slice::from_raw_parts(rows, n as usize) {
                    let name = text_at(row.lpServiceName);
                    all.push(Service {
                        display: text_at(row.lpDisplayName),
                        status: match row.ServiceStatusProcess.dwCurrentState {
                            1 => "Stopped",
                            2 => "StartPending",
                            3 => "StopPending",
                            4 => "Running",
                            5 => "ContinuePending",
                            6 => "PausePending",
                            7 => "Paused",
                            _ => "",
                        },
                        start: start(&manager, &name),
                        name,
                    });
                }
                if !more || n == 0 {
                    return Ok(all);
                }
            }
        }
    }
}
