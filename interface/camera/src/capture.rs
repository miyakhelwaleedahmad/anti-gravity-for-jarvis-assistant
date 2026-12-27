//! The camera itself, through Windows' Media Foundation. It is on from
//! `Camera::open` until the `Camera` is dropped.

use crate::picture::Picture;

/// Why there is no picture, in words for the owner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoPicture {
    /// Windows knows no camera.
    NoCamera,
    /// Windows' privacy settings keep programs from the camera.
    NotAllowed,
    /// Another program is using it.
    InUse,
    /// Anything else, with Windows' own words.
    Failed(String),
}

impl std::fmt::Display for NoPicture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoCamera => write!(f, "Windows finds no camera."),
            Self::NotAllowed => write!(
                f,
                "Windows does not let programs use the camera. In Settings, Privacy, Camera, turn on \"Allow desktop apps to access your camera\"."
            ),
            Self::InUse => write!(f, "Another program is using the camera. Close it and try again."),
            Self::Failed(why) => write!(f, "The camera did not work: {why}"),
        }
    }
}

#[cfg(windows)]
pub use on_windows::{Camera, names};

#[cfg(not(windows))]
pub use elsewhere::{Camera, names};

/// JARVIS runs on Windows. Here the rest can still be built and tested.
#[cfg(not(windows))]
mod elsewhere {
    use super::{NoPicture, Picture};

    pub enum Camera {}

    pub fn names() -> Result<Vec<String>, NoPicture> {
        Ok(Vec::new())
    }

    impl Camera {
        pub fn open(_which: usize) -> Result<Self, NoPicture> {
            Err(NoPicture::NoCamera)
        }

        pub fn picture(&mut self) -> Result<Picture, NoPicture> {
            match *self {}
        }
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod on_windows {
    use windows::Win32::Media::MediaFoundation::{
        IMFActivate, IMFAttributes, IMFMediaSource, IMFSourceReader, MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME,
        MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE, MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
        MF_E_HW_MFT_FAILED_START_STREAMING, MF_E_VIDEO_RECORDING_DEVICE_INVALIDATED,
        MF_E_VIDEO_RECORDING_DEVICE_PREEMPTED, MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE,
        MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, MF_SOURCE_READER_FIRST_VIDEO_STREAM, MF_SOURCE_READERF_ENDOFSTREAM,
        MF_SOURCE_READERF_ERROR, MF_VERSION, MFCreateAttributes, MFCreateMediaType,
        MFCreateSourceReaderFromMediaSource, MFEnumDeviceSources, MFMediaType_Video, MFSTARTUP_LITE, MFShutdown,
        MFStartup, MFVideoFormat_RGB32,
    };
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize};
    use windows::core::{Error, HRESULT, PWSTR};

    use super::{NoPicture, Picture};

    const STREAM: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
    /// E_ACCESSDENIED: the camera is switched off in Windows' privacy settings.
    const NO_ACCESS: HRESULT = HRESULT(0x8007_0005_u32 as i32);
    /// Empty answers in a row before the camera counts as broken; each waits for the camera.
    const EMPTY_ANSWERS: usize = 100;

    fn why(e: &Error) -> NoPicture {
        match e.code() {
            NO_ACCESS => NoPicture::NotAllowed,
            MF_E_HW_MFT_FAILED_START_STREAMING | MF_E_VIDEO_RECORDING_DEVICE_PREEMPTED => NoPicture::InUse,
            MF_E_VIDEO_RECORDING_DEVICE_INVALIDATED => NoPicture::Failed("it was unplugged".into()),
            _ => NoPicture::Failed(e.to_string()),
        }
    }

    /// Media Foundation, started for this thread's work and ended after it.
    struct Started;

    impl Started {
        fn new() -> Result<Self, NoPicture> {
            // SAFETY: both are ended once each, in `drop` or right here.
            unsafe {
                CoInitializeEx(None, COINIT_MULTITHREADED).ok().map_err(|e| why(&e))?;
                if let Err(e) = MFStartup(MF_VERSION, MFSTARTUP_LITE) {
                    CoUninitialize();
                    return Err(why(&e));
                }
            }
            Ok(Self)
        }
    }

    impl Drop for Started {
        fn drop(&mut self) {
            // SAFETY: `new` started both, and everything made with them is gone.
            unsafe {
                let _ = MFShutdown();
                CoUninitialize();
            }
        }
    }

    fn attributes() -> windows::core::Result<IMFAttributes> {
        let mut made = None;
        // SAFETY: `made` is a valid place for the answer.
        unsafe { MFCreateAttributes(&raw mut made, 1)? };
        made.ok_or_else(Error::empty)
    }

    fn cameras() -> windows::core::Result<Vec<IMFActivate>> {
        let wanted = attributes()?;
        let mut list: *mut Option<IMFActivate> = std::ptr::null_mut();
        let mut count = 0;
        // SAFETY: Windows fills a list of `count` entries that belongs to us:
        // each entry is taken out once, then the list itself is freed.
        unsafe {
            wanted.SetGUID(
                &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
                &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
            )?;
            MFEnumDeviceSources(&wanted, &raw mut list, &raw mut count)?;
            if list.is_null() {
                return Ok(Vec::new());
            }
            let found = (0..count as usize).filter_map(|n| list.add(n).read()).collect();
            CoTaskMemFree(Some(list.cast()));
            Ok(found)
        }
    }

    fn name(camera: &IMFActivate) -> String {
        let mut text = PWSTR::null();
        let mut length = 0;
        // SAFETY: on success `text` is a text of our own, freed once.
        unsafe {
            if camera
                .GetAllocatedString(&MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME, &raw mut text, &raw mut length)
                .is_err()
            {
                return "camera".into();
            }
            let name = text.to_string().unwrap_or_else(|_| "camera".into());
            CoTaskMemFree(Some(text.0.cast()));
            name
        }
    }

    /// The cameras Windows knows. Asking does not turn one on.
    pub fn names() -> Result<Vec<String>, NoPicture> {
        let _started = Started::new()?;
        Ok(cameras().map_err(|e| why(&e))?.iter().map(name).collect())
    }

    /// The fields are dropped in this order: first the camera, Media Foundation last.
    pub struct Camera {
        reader: IMFSourceReader,
        _source: Source,
        _started: Started,
    }

    /// Turns the camera off when it is dropped.
    struct Source(IMFMediaSource);

    impl Drop for Source {
        fn drop(&mut self) {
            // SAFETY: a valid source; it is not used after this.
            let _ = unsafe { self.0.Shutdown() };
        }
    }

    impl Camera {
        /// Turns on the camera with this number in `names()`.
        pub fn open(which: usize) -> Result<Self, NoPicture> {
            let started = Started::new()?;
            let mut all = cameras().map_err(|e| why(&e))?;
            if which >= all.len() {
                return Err(NoPicture::NoCamera);
            }
            let chosen = all.swap_remove(which);
            // SAFETY: a valid activation object; the source it makes is shut down by `Source`.
            let source = Source(unsafe { chosen.ActivateObject::<IMFMediaSource>() }.map_err(|e| why(&e))?);
            let reader = reader(&source.0).map_err(|e| why(&e))?;
            Ok(Self {
                reader,
                _source: source,
                _started: started,
            })
        }

        /// The next picture. Waits for the camera.
        pub fn picture(&mut self) -> Result<Picture, NoPicture> {
            for _ in 0..EMPTY_ANSWERS {
                let mut flags = 0;
                let mut sample = None;
                // SAFETY: both places are valid; without a callback the call waits and answers itself.
                unsafe {
                    self.reader
                        .ReadSample(STREAM, 0, None, Some(&raw mut flags), None, Some(&raw mut sample))
                }
                .map_err(|e| why(&e))?;
                if flags & (MF_SOURCE_READERF_ERROR.0 | MF_SOURCE_READERF_ENDOFSTREAM.0) as u32 != 0 {
                    return Err(NoPicture::Failed("it stopped sending pictures".into()));
                }
                // Windows may answer without a picture while the camera starts.
                let Some(sample) = sample else { continue };
                // Asked each time: Windows may change the size while it runs.
                let (width, height, stride) = self.size().map_err(|e| why(&e))?;
                // SAFETY: the buffer is locked while its bytes are read, and `length` is Windows' own.
                return unsafe {
                    let buffer = sample.ConvertToContiguousBuffer().map_err(|e| why(&e))?;
                    let mut bytes = std::ptr::null_mut();
                    let mut length = 0;
                    buffer
                        .Lock(&raw mut bytes, None, Some(&raw mut length))
                        .map_err(|e| why(&e))?;
                    let picture = if bytes.is_null() {
                        None
                    } else {
                        Picture::from_bgrx(
                            std::slice::from_raw_parts(bytes, length as usize),
                            width,
                            height,
                            stride,
                        )
                    };
                    let _ = buffer.Unlock();
                    picture.ok_or_else(|| NoPicture::Failed("a picture was not whole".into()))
                };
            }
            Err(NoPicture::Failed("it is on but sends no picture".into()))
        }

        fn size(&self) -> windows::core::Result<(usize, usize, isize)> {
            // SAFETY: only reads from valid objects.
            unsafe {
                let kind = self.reader.GetCurrentMediaType(STREAM)?;
                let size = kind.GetUINT64(&MF_MT_FRAME_SIZE)?;
                let (width, height) = ((size >> 32) as usize, (size & 0xffff_ffff) as usize);
                // Kept by Windows as a number without a sign; without one the lines follow each other from the top.
                let stride = kind
                    .GetUINT32(&MF_MT_DEFAULT_STRIDE)
                    .map_or(width as isize * 4, |s| s.cast_signed() as isize);
                Ok((width, height, stride))
            }
        }
    }

    /// Reads the camera's pictures; Windows turns every form a camera sends into plain points.
    fn reader(source: &IMFMediaSource) -> windows::core::Result<IMFSourceReader> {
        let how = attributes()?;
        // SAFETY: valid objects, used as Media Foundation asks.
        unsafe {
            how.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)?;
            let reader = MFCreateSourceReaderFromMediaSource(source, &how)?;
            let kind = MFCreateMediaType()?;
            kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            kind.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
            reader.SetCurrentMediaType(STREAM, None, &kind)?;
            Ok(reader)
        }
    }
}
