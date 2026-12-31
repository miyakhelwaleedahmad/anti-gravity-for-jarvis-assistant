//! The microphone, with what the PC itself plays taken out of it: JARVIS then does
//! not hear his own voice. Windows has a part for it, made for calls (the "Voice
//! Capture DSP"). The sound stays in memory and on this PC.

use std::time::Duration;

use crate::Read;

/// Samples a second: one channel, 16 bits.
pub const RATE: u32 = 16_000;

/// What is taken out of the sound of the microphone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Without {
    /// Steady noise only.
    Noise,
    /// Whatever the loudspeaker plays, too. Windows gives sound in this way only while
    /// something plays.
    Echo,
}

/// Belongs to the thread that made it. The microphone is taken until it is dropped.
pub struct Microphone(here::Part);

impl Microphone {
    /// Takes the usual microphone of this PC, and the usual loudspeaker for `Echo`.
    ///
    /// # Errors
    /// There is no microphone, or Windows does not let JARVIS use it.
    pub fn open(without: Without) -> Read<Self> {
        here::Part::on_the_devices(without).map(Self)
    }

    /// What was heard since the last call, after waiting so long.
    ///
    /// # Errors
    /// The microphone is gone.
    pub fn hear(&self, wait: Duration) -> Read<Vec<i16>> {
        std::thread::sleep(wait);
        self.0.take()
    }
}

/// The same for two sounds that are there already: what the microphone heard, and what
/// was played at that time. Both have [`RATE`]. For checks without a microphone.
///
/// # Errors
/// Windows does not have the part, or refuses.
pub fn without_echo(heard: &[i16], played: &[i16]) -> Read<Vec<i16>> {
    here::Part::on_sounds()?.clean(heard, played)
}

/// How loud a sound is: 0 for silence, 1 for the most there is.
#[must_use]
pub fn loudness(sound: &[i16]) -> f64 {
    if sound.is_empty() {
        return 0.0;
    }
    let all: f64 = sound.iter().map(|one| (f64::from(*one) / 32_768.0).powi(2)).sum();
    (all / sound.len() as f64).sqrt()
}

#[cfg(not(windows))]
mod here {
    use super::Without;
    use crate::{NotRead, Read};

    pub struct Part;

    impl Part {
        pub fn on_the_devices(_: Without) -> Read<Self> {
            Err(NotRead::OnlyWindows)
        }

        pub fn on_sounds() -> Read<Self> {
            Err(NotRead::OnlyWindows)
        }

        pub fn take(&self) -> Read<Vec<i16>> {
            Err(NotRead::OnlyWindows)
        }

        pub fn clean(&self, _: &[i16], _: &[i16]) -> Read<Vec<i16>> {
            Err(NotRead::OnlyWindows)
        }
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod here {
    use std::cell::UnsafeCell;
    use std::ffi::c_void;
    use std::mem::ManuallyDrop;
    use std::ptr::null_mut;
    use std::sync::Arc;
    use std::sync::atomic::AtomicU32;
    use std::sync::atomic::Ordering::Relaxed;

    use windows::Win32::Foundation::{E_NOINTERFACE, E_POINTER, PROPERTYKEY, S_OK};
    use windows::Win32::Media::Audio::{WAVE_FORMAT_PCM, WAVEFORMATEX};
    use windows::Win32::Media::DxMediaObjects::{
        DMO_INPUT_DATA_BUFFERF_TIME, DMO_INPUT_DATA_BUFFERF_TIMELENGTH, DMO_MEDIA_TYPE, DMO_OUTPUT_DATA_BUFFER,
        DMO_OUTPUT_DATA_BUFFERF_INCOMPLETE, IMediaBuffer, IMediaBuffer_Vtbl, IMediaObject,
    };
    use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
    use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
    use windows::core::{GUID, HRESULT, IUnknown, IUnknown_Vtbl, Interface};

    use super::{RATE, Without};
    use crate::win::Com;
    use crate::{NotRead, Read};

    // From Windows' `wmcodecdsp.h` and `uuids.h`; the package does not have them, or
    // only with a very large part besides.
    const VOICE_CAPTURE: GUID = GUID::from_u128(0x745057c7_f353_4f2d_a7ee_58434477730e);
    const AUDIO: GUID = GUID::from_u128(0x73647561_0000_0010_8000_00aa00389b71);
    const PCM: GUID = GUID::from_u128(0x00000001_0000_0010_8000_00aa00389b71);
    const WAVE: GUID = GUID::from_u128(0x05589f81_c356_11ce_bf01_00aa0055595a);
    const SYSTEM_MODE: PROPERTYKEY = setting(2);
    const SOURCE_MODE: PROPERTYKEY = setting(3);
    const OWN_CHOICE: PROPERTYKEY = setting(5);
    const NOISE_AWAY: PROPERTYKEY = setting(8);
    const CENTER_CLIP: PROPERTYKEY = setting(12);
    const NOISE_FILL: PROPERTYKEY = setting(13);
    const ONLY_NOISE: i32 = 5;
    const ONLY_ECHO: i32 = 0;
    /// Nothing plays now, so there is no echo to take out.
    const NOTHING_PLAYS: HRESULT = HRESULT(0x87CC_000A_u32.cast_signed());

    const fn setting(pid: u32) -> PROPERTYKEY {
        PROPERTYKEY {
            fmtid: GUID::from_u128(0x6f52c567_0360_4bd2_9617_ccbf1421c939),
            pid,
        }
    }

    fn no(e: windows::core::Error) -> NotRead {
        NotRead::Refused(format!("{} {}", e.message(), e.code()).trim().to_owned())
    }

    /// Room for samples that Windows writes into, or reads. It is one of Windows' own
    /// objects: first the list of its functions, and it lives while somebody counts it.
    #[repr(C)]
    struct Room {
        functions: &'static IMediaBuffer_Vtbl,
        samples: UnsafeCell<Box<[i16]>>,
        bytes: AtomicU32,
    }

    // SAFETY: Windows may count it on its own threads. The samples are touched only by
    // whoever has it at that time: we before and after a call, Windows during it.
    unsafe impl Send for Room {}
    unsafe impl Sync for Room {}

    static FUNCTIONS: IMediaBuffer_Vtbl = IMediaBuffer_Vtbl {
        base__: IUnknown_Vtbl {
            QueryInterface: Room::as_what,
            AddRef: Room::one_more,
            Release: Room::one_less,
        },
        SetLength: Room::set_length,
        GetMaxLength: Room::most,
        GetBufferAndLength: Room::place,
    };

    // SAFETY, for each of these: Windows calls them only with an object it holds, so
    // `this` points at a living `Room` that `Arc` made, and with places it may be
    // given, or null where that is looked at.
    impl Room {
        unsafe extern "system" fn as_what(this: *mut c_void, kind: *const GUID, to: *mut *mut c_void) -> HRESULT {
            if kind.is_null() || to.is_null() {
                return E_POINTER;
            }
            unsafe {
                if [IUnknown::IID, IMediaBuffer::IID].contains(&*kind) {
                    Self::one_more(this);
                    *to = this;
                    S_OK
                } else {
                    *to = null_mut();
                    E_NOINTERFACE
                }
            }
        }

        unsafe extern "system" fn one_more(this: *mut c_void) -> u32 {
            unsafe { Arc::increment_strong_count(this.cast::<Self>().cast_const()) };
            1
        }

        unsafe extern "system" fn one_less(this: *mut c_void) -> u32 {
            let one = unsafe { Arc::from_raw(this.cast::<Self>().cast_const()) };
            u32::try_from(Arc::strong_count(&one) - 1).unwrap_or(u32::MAX)
        }

        unsafe extern "system" fn set_length(this: *mut c_void, bytes: u32) -> HRESULT {
            unsafe { &*this.cast::<Self>() }.bytes.store(bytes, Relaxed);
            S_OK
        }

        unsafe extern "system" fn most(this: *mut c_void, bytes: *mut u32) -> HRESULT {
            if bytes.is_null() {
                return E_POINTER;
            }
            unsafe {
                let samples = &*(*this.cast::<Self>()).samples.get();
                *bytes = u32::try_from(size_of_val(&**samples)).unwrap_or(u32::MAX);
            }
            S_OK
        }

        unsafe extern "system" fn place(this: *mut c_void, place: *mut *mut u8, bytes: *mut u32) -> HRESULT {
            if place.is_null() && bytes.is_null() {
                return E_POINTER;
            }
            unsafe {
                let room = &*this.cast::<Self>();
                if !place.is_null() {
                    *place = (*room.samples.get()).as_mut_ptr().cast();
                }
                if !bytes.is_null() {
                    *bytes = room.bytes.load(Relaxed);
                }
            }
            S_OK
        }

        fn of(samples: Box<[i16]>, bytes: usize) -> IMediaBuffer {
            let room = Arc::new(Self {
                functions: &FUNCTIONS,
                samples: UnsafeCell::new(samples),
                bytes: AtomicU32::new(u32::try_from(bytes).unwrap_or_default()),
            });
            // SAFETY: it begins with its functions, as such an object must, and the one
            // count of the `Arc` goes over to it.
            unsafe { IMediaBuffer::from_raw(Arc::into_raw(room).cast_mut().cast()) }
        }

        /// One second to write into.
        fn empty() -> IMediaBuffer {
            Self::of(vec![0; RATE as usize].into(), 0)
        }

        fn full(samples: &[i16]) -> IMediaBuffer {
            Self::of(samples.into(), size_of_val(samples))
        }
    }

    pub struct Part {
        part: IMediaObject,
        _com: Com,
    }

    /// Works with the format of all our sounds.
    fn with_format<T>(work: impl FnOnce(&DMO_MEDIA_TYPE) -> T) -> T {
        let mut wave = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16,
            nChannels: 1,
            nSamplesPerSec: RATE,
            nAvgBytesPerSec: RATE * 2,
            nBlockAlign: 2,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        work(&DMO_MEDIA_TYPE {
            majortype: AUDIO,
            subtype: PCM,
            bFixedSizeSamples: true.into(),
            bTemporalCompression: false.into(),
            lSampleSize: 0,
            formattype: WAVE,
            pUnk: ManuallyDrop::new(None),
            cbFormat: size_of::<WAVEFORMATEX>() as u32,
            pbFormat: (&raw mut wave).cast(),
        })
    }

    impl Part {
        pub fn on_the_devices(without: Without) -> Read<Self> {
            let mode = match without {
                Without::Noise => ONLY_NOISE,
                Without::Echo => ONLY_ECHO,
            };
            Self::new(mode, true)
        }

        pub fn on_sounds() -> Read<Self> {
            Self::new(ONLY_ECHO, false)
        }

        fn new(mode: i32, devices: bool) -> Read<Self> {
            let com = Com::here();
            // SAFETY: COM is ready on this thread. Each setting has the kind that Windows
            // documents for it, and the formats outlive the calls that copy them.
            unsafe {
                let part: IMediaObject = CoCreateInstance(&VOICE_CAPTURE, None, CLSCTX_INPROC_SERVER).map_err(no)?;
                let settings: IPropertyStore = part.cast().map_err(no)?;
                settings.SetValue(&SYSTEM_MODE, &PROPVARIANT::from(mode)).map_err(no)?;
                settings
                    .SetValue(&SOURCE_MODE, &PROPVARIANT::from(devices))
                    .map_err(no)?;
                if mode == ONLY_ECHO {
                    // Windows' usual way takes the owner's words away with the echo while
                    // both speak: measured, "Jarvis, stop" was found in 2 of 81 tries, and
                    // without these steps in most of them (`tests/echo.rs`).
                    let steps = [
                        (OWN_CHOICE, PROPVARIANT::from(true)),
                        (CENTER_CLIP, PROPVARIANT::from(false)),
                        (NOISE_FILL, PROPVARIANT::from(false)),
                        (NOISE_AWAY, PROPVARIANT::from(0)),
                    ];
                    for (step, value) in &steps {
                        settings.SetValue(step, value).map_err(no)?;
                    }
                }
                with_format(|format| {
                    if !devices {
                        // What the microphone heard, and what was played.
                        part.SetInputType(0, Some(format), 0)?;
                        part.SetInputType(1, Some(format), 0)?;
                    }
                    part.SetOutputType(0, Some(format), 0)
                })
                .map_err(no)?;
                match part.AllocateStreamingResources() {
                    // It comes in a moment; until then there is no sound to take.
                    Err(e) if e.code() == NOTHING_PLAYS => {}
                    done => done.map_err(no)?,
                }
                Ok(Self { part, _com: com })
            }
        }

        /// All that is ready.
        pub fn take(&self) -> Read<Vec<i16>> {
            let mut all = Vec::new();
            loop {
                let mut out = [DMO_OUTPUT_DATA_BUFFER {
                    pBuffer: ManuallyDrop::new(Some(Room::empty())),
                    ..Default::default()
                }];
                let mut status = 0;
                // SAFETY: the room outlives the call; Windows writes one status for it.
                let done = unsafe { self.part.ProcessOutput(0, &mut out, &raw mut status) };
                // Let go in every case.
                let room = ManuallyDrop::into_inner(std::mem::take(&mut out[0].pBuffer));
                match done {
                    Err(e) if e.code() == NOTHING_PLAYS => return Ok(all),
                    done => done.map_err(no)?,
                }
                if let Some(room) = room {
                    let (mut place, mut bytes) = (null_mut(), 0);
                    // SAFETY: our own object: the place holds as many bytes as it says, and
                    // they are samples that lie as samples must.
                    unsafe {
                        room.GetBufferAndLength(Some(&raw mut place), Some(&raw mut bytes))
                            .map_err(no)?;
                        let count = (bytes as usize / 2).min(RATE as usize);
                        all.extend_from_slice(std::slice::from_raw_parts(place.cast::<i16>(), count));
                    }
                }
                if out[0].dwStatus & DMO_OUTPUT_DATA_BUFFERF_INCOMPLETE.0.cast_unsigned() == 0 {
                    return Ok(all);
                }
            }
        }

        pub fn clean(&self, heard: &[i16], played: &[i16]) -> Read<Vec<i16>> {
            /// 10 ms.
            const PIECE: usize = RATE as usize / 100;
            /// In Windows' steps of 100 ns.
            const LONG: i64 = 100_000;
            let flags = (DMO_INPUT_DATA_BUFFERF_TIME.0 | DMO_INPUT_DATA_BUFFERF_TIMELENGTH.0).cast_unsigned();
            let mut all = Vec::with_capacity(heard.len());
            for (i, piece) in heard.chunks_exact(PIECE).enumerate() {
                let silence = [0; PIECE];
                let at = i * PIECE;
                let played = played.get(at..at + PIECE).unwrap_or(&silence);
                let time = i64::try_from(i).unwrap_or_default() * LONG;
                for (stream, sound) in [(0, piece), (1, played)] {
                    // SAFETY: the object holds its own copy of the samples.
                    unsafe {
                        self.part
                            .ProcessInput(stream, &Room::full(sound), flags, time, LONG)
                            .map_err(no)?;
                    }
                }
                all.extend(self.take()?);
            }
            Ok(all)
        }
    }
}
