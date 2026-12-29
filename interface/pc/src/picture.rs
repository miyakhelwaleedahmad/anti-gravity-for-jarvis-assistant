//! A picture of the screens, or of the window in front, as a PNG
//! (`control/desktop.ps1`). Windows makes the picture and the PNG.

use std::path::Path;

use crate::Read;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Of {
    /// All screens as they stand beside each other.
    Screens,
    WindowInFront,
}

/// Saves it, and tells how wide and how high it is.
///
/// # Errors
/// There is nothing to see, or the file could not be written.
pub fn save(of: Of, file: &Path) -> Read<(u32, u32)> {
    here::save(of, file)
}

#[cfg(not(windows))]
mod here {
    use std::path::Path;

    use super::Of;
    use crate::{NotRead, Read};

    pub fn save(_: Of, _: &Path) -> Read<(u32, u32)> {
        Err(NotRead::OnlyWindows)
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod here {
    use std::path::Path;
    use std::ptr::{null, null_mut};

    use windows::Win32::Foundation::GENERIC_WRITE;
    use windows::Win32::Graphics::Imaging::{
        CLSID_WICImagingFactory, GUID_ContainerFormatPng, GUID_WICPixelFormat24bppBGR, IWICImagingFactory,
        WICBitmapEncoderNoCache,
    };
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
    use windows::core::HSTRING;
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
    use windows_sys::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CAPTUREBLT, CreateCompatibleBitmap, CreateCompatibleDC,
        DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, HDC, ReleaseDC, SRCCOPY, SelectObject,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetSystemMetrics, GetWindowRect, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN,
        SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
    };

    use super::Of;
    use crate::win::{Com, done, fault, in_true_pixels};
    use crate::{NotRead, Read};

    struct Place {
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    }

    fn place(of: Of) -> Read<Place> {
        // SAFETY: each only asks for numbers, and the rectangle has the size that is told.
        unsafe {
            if of == Of::Screens {
                return Ok(Place {
                    x: GetSystemMetrics(SM_XVIRTUALSCREEN),
                    y: GetSystemMetrics(SM_YVIRTUALSCREEN),
                    width: GetSystemMetrics(SM_CXVIRTUALSCREEN),
                    height: GetSystemMetrics(SM_CYVIRTUALSCREEN),
                });
            }
            let window = GetForegroundWindow();
            if window.is_null() {
                return Err(NotRead::Refused("There is no window in front.".into()));
            }
            let mut frame = RECT::default();
            let long = u32::try_from(size_of::<RECT>()).unwrap_or(0);
            // Without the clear edge that Windows 10 draws around a window.
            let of_frame = DWMWA_EXTENDED_FRAME_BOUNDS as u32;
            if DwmGetWindowAttribute(window, of_frame, (&raw mut frame).cast(), long) != 0 {
                done(GetWindowRect(window, &raw mut frame), "GetWindowRect")?;
            }
            Ok(Place {
                x: frame.left,
                y: frame.top,
                width: frame.right - frame.left,
                height: frame.bottom - frame.top,
            })
        }
    }

    /// Something of GDI, given back when it is dropped.
    struct Back<F: FnMut()>(F);

    impl<F: FnMut()> Drop for Back<F> {
        fn drop(&mut self) {
            (self.0)();
        }
    }

    /// Blue, green and red of each point, line by line from the top. Each line has a multiple of four bytes.
    fn points(place: &Place) -> Read<(Vec<u8>, usize)> {
        let (width, height) = (place.width, place.height);
        let line = (usize::try_from(width).unwrap_or(0) * 3).next_multiple_of(4);
        let mut points = vec![0_u8; line * usize::try_from(height).unwrap_or(0)];
        // SAFETY: everything that is made here is given back in the other order, and
        // `points` has the size that the head says.
        unsafe {
            let screen: HDC = GetDC(null_mut());
            if screen.is_null() {
                return Err(fault("GetDC").into());
            }
            let _screen = Back(|| _ = ReleaseDC(null_mut(), screen));
            let copy = CreateCompatibleDC(screen);
            let _copy = Back(|| _ = DeleteDC(copy));
            let picture = CreateCompatibleBitmap(screen, width, height);
            if picture.is_null() {
                return Err(fault("CreateCompatibleBitmap").into());
            }
            let _picture = Back(|| _ = DeleteObject(picture));
            let before = SelectObject(copy, picture);
            let done_so = BitBlt(
                copy,
                0,
                0,
                width,
                height,
                screen,
                place.x,
                place.y,
                SRCCOPY | CAPTUREBLT,
            );
            let done_so = done(done_so, "BitBlt");
            SelectObject(copy, before);
            done_so?;
            let mut head = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: u32::try_from(size_of::<BITMAPINFOHEADER>()).unwrap_or(0),
                    biWidth: width,
                    biHeight: -height,
                    biPlanes: 1,
                    biBitCount: 24,
                    biCompression: BI_RGB,
                    ..Default::default()
                },
                ..Default::default()
            };
            let lines = height.cast_unsigned();
            let at = points.as_mut_ptr().cast();
            let read = GetDIBits(copy, picture, 0, lines, at, &raw mut head, DIB_RGB_COLORS);
            done(read, "GetDIBits")?;
        }
        Ok((points, line))
    }

    fn write(points: &[u8], line: usize, place: &Place, file: &Path) -> windows::core::Result<()> {
        let _com = Com::here();
        let (width, height) = (place.width.cast_unsigned(), place.height.cast_unsigned());
        // SAFETY: Windows counts who uses each object, and `points` has `height` lines of `line` bytes.
        unsafe {
            let maker: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let to = maker.CreateStream()?;
            to.InitializeFromFilename(&HSTRING::from(file.as_os_str()), GENERIC_WRITE.0)?;
            let png = maker.CreateEncoder(&GUID_ContainerFormatPng, null())?;
            png.Initialize(&to, WICBitmapEncoderNoCache)?;
            let mut page = None;
            png.CreateNewFrame(&raw mut page, null_mut())?;
            let Some(page) = page else {
                return Err(windows::core::Error::empty());
            };
            page.Initialize(None)?;
            page.SetSize(width, height)?;
            let mut kind = GUID_WICPixelFormat24bppBGR;
            page.SetPixelFormat(&raw mut kind)?;
            page.WritePixels(height, u32::try_from(line).unwrap_or(0), points)?;
            page.Commit()?;
            png.Commit()
        }
    }

    pub fn save(of: Of, file: &Path) -> Read<(u32, u32)> {
        let (place, points, line) = in_true_pixels(|| {
            let place = place(of)?;
            if place.width <= 0 || place.height <= 0 {
                return Err(NotRead::Refused("There is nothing to see.".into()));
            }
            let (points, line) = points(&place)?;
            Ok((place, points, line))
        })?;
        write(&points, line, &place, file)
            .map_err(|e| NotRead::Refused(format!("the picture could not be written: {}", e.message())))?;
        Ok((place.width.cast_unsigned(), place.height.cast_unsigned()))
    }
}
