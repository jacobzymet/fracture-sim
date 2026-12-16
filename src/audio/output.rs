//! Zero-dependency native stereo PCM output (44.1 kHz, 16-bit interleaved).
//! Falls back to silent operation when no audio output device is available.
use super::synth::{Mixer, SAMPLE_RATE};
use std::sync::{Arc, Mutex};

const CHANNELS: usize = 2;
const FRAMES: usize = 512;
const SAMPLES: usize = FRAMES * CHANNELS;

pub(super) struct Output {
    #[cfg(target_os = "windows")]
    _inner: win::Stream,
    #[cfg(target_os = "macos")]
    _inner: mac::Stream,
    #[cfg(target_os = "linux")]
    _inner: linux::Stream,
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    _unused: (),
}

impl Output {
    pub(super) fn start(mixer: Arc<Mutex<Mixer>>) -> Option<Self> {
        #[cfg(target_os = "windows")]
        {
            win::Stream::start(mixer).map(|_inner| Self { _inner })
        }
        #[cfg(target_os = "macos")]
        {
            mac::Stream::start(mixer).map(|_inner| Self { _inner })
        }
        #[cfg(target_os = "linux")]
        {
            linux::Stream::start(mixer).map(|_inner| Self { _inner })
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
        {
            let _ = mixer;
            None
        }
    }
}

#[cfg(target_os = "windows")]
mod win {
    use super::*;
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::ptr;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread::{self, JoinHandle};

    const WAVE_MAPPER: u32 = u32::MAX;
    const WAVE_FORMAT_PCM: u16 = 1;
    const CALLBACK_EVENT: u32 = 0x0005_0000;
    const WHDR_DONE: u32 = 0x0000_0001;
    const BUFFERS: usize = 4;

    #[repr(C, packed)]
    struct WaveFormatEx {
        w_format_tag: u16,
        n_channels: u16,
        n_samples_per_sec: u32,
        n_avg_bytes_per_sec: u32,
        n_block_align: u16,
        w_bits_per_sample: u16,
        cb_size: u16,
    }

    #[repr(C)]
    struct WaveHdr {
        lp_data: *mut u8,
        dw_buffer_length: u32,
        dw_bytes_recorded: u32,
        dw_user: usize,
        dw_flags: u32,
        dw_loops: u32,
        lp_next: *mut WaveHdr,
        reserved: usize,
    }

    #[link(name = "winmm")]
    unsafe extern "system" {
        fn waveOutOpen(
            phwo: *mut *mut c_void,
            u_device_id: u32,
            pwfx: *const WaveFormatEx,
            dw_callback: usize,
            dw_instance: usize,
            fdw_open: u32,
        ) -> u32;
        fn waveOutPrepareHeader(hwo: *mut c_void, pwh: *mut WaveHdr, cbwh: u32) -> u32;
        fn waveOutWrite(hwo: *mut c_void, pwh: *mut WaveHdr, cbwh: u32) -> u32;
        fn waveOutUnprepareHeader(hwo: *mut c_void, pwh: *mut WaveHdr, cbwh: u32) -> u32;
        fn waveOutReset(hwo: *mut c_void) -> u32;
        fn waveOutClose(hwo: *mut c_void) -> u32;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateEventW(
            attrs: *mut c_void,
            manual_reset: i32,
            initial_state: i32,
            name: *const u16,
        ) -> *mut c_void;
        fn SetEvent(handle: *mut c_void) -> i32;
        fn WaitForSingleObject(handle: *mut c_void, millis: u32) -> u32;
        fn CloseHandle(handle: *mut c_void) -> i32;
    }

    struct RawHandle(*mut c_void);
    // SAFETY: Win32 HWAVEOUT and Event handles are thread-safe kernel objects
    // transferred to and owned by the audio thread / Stream drop guard.
    unsafe impl Send for RawHandle {}

    pub(super) struct Stream {
        stop: Arc<AtomicBool>,
        wake: RawHandle,
        thread: Option<JoinHandle<()>>,
    }

    impl Stream {
        pub(super) fn start(mixer: Arc<Mutex<Mixer>>) -> Option<Self> {
            // SAFETY: null attrs/name creates a private auto-reset Win32 event.
            let event = unsafe { CreateEventW(ptr::null_mut(), 0, 0, ptr::null()) };
            if event.is_null() {
                return None;
            }
            let fmt = WaveFormatEx {
                w_format_tag: WAVE_FORMAT_PCM,
                n_channels: CHANNELS as u16,
                n_samples_per_sec: SAMPLE_RATE,
                n_avg_bytes_per_sec: SAMPLE_RATE * (CHANNELS * size_of::<i16>()) as u32,
                n_block_align: (CHANNELS * size_of::<i16>()) as u16,
                w_bits_per_sample: 16,
                cb_size: 0,
            };
            let mut hwo = ptr::null_mut();
            // SAFETY: fmt is valid for the duration of waveOutOpen; event stays
            // alive until after waveOutClose returns on the audio thread.
            let res = unsafe {
                waveOutOpen(
                    &mut hwo,
                    WAVE_MAPPER,
                    &fmt,
                    event as usize,
                    0,
                    CALLBACK_EVENT,
                )
            };
            if res != 0 || hwo.is_null() {
                // SAFETY: event was created above and never handed to a thread.
                unsafe {
                    CloseHandle(event);
                }
                return None;
            }
            let stop = Arc::new(AtomicBool::new(false));
            let stop_bg = Arc::clone(&stop);
            let hwo_bg = RawHandle(hwo);
            let evt_bg = RawHandle(event);
            let thread = thread::Builder::new()
                .name("fracture-audio".into())
                .spawn(move || run_winmm(hwo_bg, evt_bg, stop_bg, mixer))
                .ok()?;
            Some(Self {
                stop,
                wake: RawHandle(event),
                thread: Some(thread),
            })
        }
    }

    impl Drop for Stream {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Release);
            // SAFETY: wake handle remains valid until the joined thread exits
            // and closes it.
            unsafe {
                SetEvent(self.wake.0);
            }
            if let Some(handle) = self.thread.take() {
                let _ = handle.join();
            }
            // SAFETY: thread has joined and waveOutClose has finished; close event now.
            unsafe {
                CloseHandle(self.wake.0);
            }
        }
    }

    fn run_winmm(
        hwo: RawHandle,
        event: RawHandle,
        stop: Arc<AtomicBool>,
        mixer: Arc<Mutex<Mixer>>,
    ) {
        let mut pcms: Vec<Box<[i16; SAMPLES]>> =
            (0..BUFFERS).map(|_| Box::new([0i16; SAMPLES])).collect();
        let mut hdrs: Vec<Box<WaveHdr>> = pcms
            .iter_mut()
            .map(|buf| {
                Box::new(WaveHdr {
                    lp_data: buf.as_mut_ptr().cast::<u8>(),
                    dw_buffer_length: (SAMPLES * size_of::<i16>()) as u32,
                    dw_bytes_recorded: 0,
                    dw_user: 0,
                    dw_flags: 0,
                    dw_loops: 0,
                    lp_next: ptr::null_mut(),
                    reserved: 0,
                })
            })
            .collect();
        let hdr_size = size_of::<WaveHdr>() as u32;
        let mut prepared = [false; BUFFERS];
        for i in 0..BUFFERS {
            // SAFETY: each boxed WaveHdr and boxed PCM array has a stable heap
            // address for the entire lifetime of this function.
            let r = unsafe { waveOutPrepareHeader(hwo.0, hdrs[i].as_mut(), hdr_size) };
            if r == 0 {
                prepared[i] = true;
                let _ = unsafe { waveOutWrite(hwo.0, hdrs[i].as_mut(), hdr_size) };
            }
        }
        let mut scratch = vec![0.0_f32; SAMPLES];
        while !stop.load(Ordering::Acquire) {
            // SAFETY: event stays open until after this thread exits.
            unsafe {
                WaitForSingleObject(event.0, 35);
            }
            if stop.load(Ordering::Acquire) {
                break;
            }
            for i in 0..BUFFERS {
                if !prepared[i] {
                    continue;
                }
                // SAFETY: volatile read of dw_flags written by the driver.
                let flags = unsafe { ptr::read_volatile(&hdrs[i].dw_flags) };
                if (flags & WHDR_DONE) != 0 {
                    if let Ok(mut guard) = mixer.lock() {
                        guard.render_i16(pcms[i].as_mut_slice(), &mut scratch);
                    } else {
                        pcms[i].fill(0);
                    }
                    // SAFETY: header is prepared and marked done; resubmit it.
                    let _ = unsafe { waveOutWrite(hwo.0, hdrs[i].as_mut(), hdr_size) };
                }
            }
        }
        // SAFETY: reset marks all queued buffers done before unpreparing and closing.
        unsafe {
            waveOutReset(hwo.0);
            for i in 0..BUFFERS {
                if prepared[i] {
                    waveOutUnprepareHeader(hwo.0, hdrs[i].as_mut(), hdr_size);
                }
            }
            waveOutClose(hwo.0);
        }
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use super::*;
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::ptr;

    const BUFFERS: usize = 3;
    const FORMAT_LPCM: u32 = u32::from_be_bytes(*b"lpcm");
    const FLAG_SIGNED_INT: u32 = 1 << 2;
    const FLAG_PACKED: u32 = 1 << 3;

    #[repr(C)]
    struct AudioStreamBasicDescription {
        sample_rate: f64,
        format_id: u32,
        format_flags: u32,
        bytes_per_packet: u32,
        frames_per_packet: u32,
        bytes_per_frame: u32,
        channels_per_frame: u32,
        bits_per_channel: u32,
        reserved: u32,
    }

    #[repr(C)]
    struct AudioQueueBuffer {
        audio_data_bytes_capacity: u32,
        audio_data: *mut c_void,
        audio_data_byte_size: u32,
        user_data: *mut c_void,
        packet_description_capacity: u32,
        packet_descriptions: *mut c_void,
        packet_description_count: u32,
    }

    type AudioQueueRef = *mut c_void;
    type Callback = unsafe extern "C" fn(*mut c_void, AudioQueueRef, *mut AudioQueueBuffer);

    #[link(name = "AudioToolbox", kind = "framework")]
    unsafe extern "C" {
        fn AudioQueueNewOutput(
            format: *const AudioStreamBasicDescription,
            callback: Callback,
            user_data: *mut c_void,
            run_loop: *mut c_void,
            run_loop_mode: *mut c_void,
            flags: u32,
            out_queue: *mut AudioQueueRef,
        ) -> i32;
        fn AudioQueueAllocateBuffer(
            queue: AudioQueueRef,
            byte_size: u32,
            out_buffer: *mut *mut AudioQueueBuffer,
        ) -> i32;
        fn AudioQueueEnqueueBuffer(
            queue: AudioQueueRef,
            buffer: *mut AudioQueueBuffer,
            num_packet_descs: u32,
            packet_descs: *const c_void,
        ) -> i32;
        fn AudioQueueStart(queue: AudioQueueRef, start_time: *const c_void) -> i32;
        fn AudioQueueStop(queue: AudioQueueRef, immediate: u8) -> i32;
        fn AudioQueueDispose(queue: AudioQueueRef, immediate: u8) -> i32;
    }

    struct CallbackState {
        mixer: Arc<Mutex<Mixer>>,
        scratch: Vec<f32>,
    }

    unsafe extern "C" fn aq_callback(
        user_data: *mut c_void,
        queue: AudioQueueRef,
        buffer: *mut AudioQueueBuffer,
    ) {
        if user_data.is_null() || buffer.is_null() {
            return;
        }
        // SAFETY: CallbackState is owned by Stream and outlives AudioQueueStop.
        let state = unsafe { &mut *(user_data as *mut CallbackState) };
        let buf = unsafe { &mut *buffer };
        let samples = (buf.audio_data_bytes_capacity as usize / size_of::<i16>()).min(SAMPLES);
        let dst = unsafe { std::slice::from_raw_parts_mut(buf.audio_data.cast::<i16>(), samples) };
        if let Ok(mut guard) = state.mixer.lock() {
            guard.render_i16(dst, &mut state.scratch[..samples]);
        } else {
            dst.fill(0);
        }
        buf.audio_data_byte_size = (samples * size_of::<i16>()) as u32;
        unsafe {
            AudioQueueEnqueueBuffer(queue, buffer, 0, ptr::null());
        }
    }

    pub(super) struct Stream {
        queue: AudioQueueRef,
        state: *mut CallbackState,
    }

    // SAFETY: AudioQueueRef is thread-safe for Start/Stop/Dispose; Drop stops
    // synchronously before freeing CallbackState.
    unsafe impl Send for Stream {}

    impl Stream {
        pub(super) fn start(mixer: Arc<Mutex<Mixer>>) -> Option<Self> {
            let bytes_per_frame = (CHANNELS * size_of::<i16>()) as u32;
            let fmt = AudioStreamBasicDescription {
                sample_rate: SAMPLE_RATE as f64,
                format_id: FORMAT_LPCM,
                format_flags: FLAG_SIGNED_INT | FLAG_PACKED,
                bytes_per_packet: bytes_per_frame,
                frames_per_packet: 1,
                bytes_per_frame,
                channels_per_frame: CHANNELS as u32,
                bits_per_channel: 16,
                reserved: 0,
            };
            let state = Box::into_raw(Box::new(CallbackState {
                mixer,
                scratch: vec![0.; SAMPLES],
            }));
            let mut queue: AudioQueueRef = ptr::null_mut();
            // SAFETY: fmt is valid for the call; state lives until Drop frees it
            // after AudioQueueDispose.
            let status = unsafe {
                AudioQueueNewOutput(
                    &fmt,
                    aq_callback,
                    state.cast(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                    0,
                    &mut queue,
                )
            };
            if status != 0 || queue.is_null() {
                unsafe {
                    drop(Box::from_raw(state));
                }
                return None;
            }
            let byte_size = (SAMPLES * size_of::<i16>()) as u32;
            for _ in 0..BUFFERS {
                let mut buf: *mut AudioQueueBuffer = ptr::null_mut();
                let res = unsafe { AudioQueueAllocateBuffer(queue, byte_size, &mut buf) };
                if res != 0 || buf.is_null() {
                    unsafe {
                        AudioQueueDispose(queue, 1);
                        drop(Box::from_raw(state));
                    }
                    return None;
                }
                unsafe {
                    ptr::write_bytes((*buf).audio_data.cast::<u8>(), 0, byte_size as usize);
                    (*buf).audio_data_byte_size = byte_size;
                    AudioQueueEnqueueBuffer(queue, buf, 0, ptr::null());
                }
            }
            let started = unsafe { AudioQueueStart(queue, ptr::null()) };
            if started != 0 {
                unsafe {
                    AudioQueueDispose(queue, 1);
                    drop(Box::from_raw(state));
                }
                return None;
            }
            Some(Self { queue, state })
        }
    }

    impl Drop for Stream {
        fn drop(&mut self) {
            // SAFETY: immediate stop finishes any in-flight callback before
            // disposing the queue and reclaiming CallbackState.
            unsafe {
                AudioQueueStop(self.queue, 1);
                AudioQueueDispose(self.queue, 1);
                drop(Box::from_raw(self.state));
            }
        }
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use std::ffi::{c_char, c_int, c_uint, c_void};
    use std::ptr;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread::{self, JoinHandle};

    const RTLD_LAZY: c_int = 1;
    const SND_PCM_STREAM_PLAYBACK: c_int = 0;
    const SND_PCM_FORMAT_S16_LE: c_int = 2;
    const SND_PCM_ACCESS_RW_INTERLEAVED: c_int = 3;

    unsafe extern "C" {
        fn dlopen(filename: *const c_char, flags: c_int) -> *mut c_void;
        fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
        fn dlclose(handle: *mut c_void) -> c_int;
    }

    type SndOpen = unsafe extern "C" fn(*mut *mut c_void, *const c_char, c_int, c_int) -> c_int;
    type SndSetParams =
        unsafe extern "C" fn(*mut c_void, c_int, c_int, c_uint, c_uint, c_int, c_uint) -> c_int;
    type SndWriteI = unsafe extern "C" fn(*mut c_void, *const c_void, usize) -> isize;
    type SndRecover = unsafe extern "C" fn(*mut c_void, c_int, c_int) -> c_int;
    type SndClose = unsafe extern "C" fn(*mut c_void) -> c_int;

    struct Alsa {
        lib: *mut c_void,
        pcm: *mut c_void,
        writei: SndWriteI,
        recover: SndRecover,
        close: SndClose,
    }
    // SAFETY: Alsa handle is moved once into the dedicated audio thread.
    unsafe impl Send for Alsa {}

    pub(super) struct Stream {
        stop: Arc<AtomicBool>,
        thread: Option<JoinHandle<()>>,
    }

    impl Stream {
        pub(super) fn start(mixer: Arc<Mutex<Mixer>>) -> Option<Self> {
            // Load ALSA dynamically so builds never require libasound2-dev.
            let lib = unsafe { dlopen(c"libasound.so.2".as_ptr(), RTLD_LAZY) };
            if lib.is_null() {
                return None;
            }
            let load = |name: &std::ffi::CStr| -> Option<*mut c_void> {
                let ptr = unsafe { dlsym(lib, name.as_ptr()) };
                (!ptr.is_null()).then_some(ptr)
            };
            let (open, set_params, writei, recover, close) = match (
                load(c"snd_pcm_open"),
                load(c"snd_pcm_set_params"),
                load(c"snd_pcm_writei"),
                load(c"snd_pcm_recover"),
                load(c"snd_pcm_close"),
            ) {
                (Some(a), Some(b), Some(c), Some(d), Some(e)) => unsafe {
                    (
                        std::mem::transmute::<*mut c_void, SndOpen>(a),
                        std::mem::transmute::<*mut c_void, SndSetParams>(b),
                        std::mem::transmute::<*mut c_void, SndWriteI>(c),
                        std::mem::transmute::<*mut c_void, SndRecover>(d),
                        std::mem::transmute::<*mut c_void, SndClose>(e),
                    )
                },
                _ => {
                    unsafe {
                        dlclose(lib);
                    }
                    return None;
                }
            };
            let mut pcm = ptr::null_mut();
            let opened = unsafe { open(&mut pcm, c"default".as_ptr(), SND_PCM_STREAM_PLAYBACK, 0) };
            if opened < 0 || pcm.is_null() {
                unsafe {
                    dlclose(lib);
                }
                return None;
            }
            let configured = unsafe {
                set_params(
                    pcm,
                    SND_PCM_FORMAT_S16_LE,
                    SND_PCM_ACCESS_RW_INTERLEAVED,
                    CHANNELS as c_uint,
                    SAMPLE_RATE,
                    1,
                    30_000,
                )
            };
            if configured < 0 {
                unsafe {
                    close(pcm);
                    dlclose(lib);
                }
                return None;
            }
            let alsa = Alsa {
                lib,
                pcm,
                writei,
                recover,
                close,
            };
            let stop = Arc::new(AtomicBool::new(false));
            let stop_bg = Arc::clone(&stop);
            let thread = thread::Builder::new()
                .name("fracture-audio".into())
                .spawn(move || {
                    let mut pcm_buf = [0i16; SAMPLES];
                    let mut scratch = [0.0_f32; SAMPLES];
                    while !stop_bg.load(Ordering::Acquire) {
                        if let Ok(mut guard) = mixer.lock() {
                            guard.render_i16(&mut pcm_buf, &mut scratch);
                        } else {
                            pcm_buf.fill(0);
                        }
                        let mut written = 0usize;
                        while written < FRAMES && !stop_bg.load(Ordering::Acquire) {
                            let res = unsafe {
                                (alsa.writei)(
                                    alsa.pcm,
                                    pcm_buf[written * CHANNELS..].as_ptr().cast(),
                                    FRAMES - written,
                                )
                            };
                            if res < 0 {
                                let rec = unsafe { (alsa.recover)(alsa.pcm, res as c_int, 1) };
                                if rec < 0 {
                                    break;
                                }
                            } else {
                                written += res as usize;
                            }
                        }
                    }
                    unsafe {
                        (alsa.close)(alsa.pcm);
                        dlclose(alsa.lib);
                    }
                })
                .ok()?;
            Some(Self {
                stop,
                thread: Some(thread),
            })
        }
    }

    impl Drop for Stream {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Release);
            if let Some(handle) = self.thread.take() {
                let _ = handle.join();
            }
        }
    }
}
