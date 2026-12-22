//! Frequency bands of what the computer is playing, for the equalizer of the sound effect. The
//! samples are analyzed in memory and thrown away: nothing is recorded or stored.

pub const BANDS: usize = 16;
/// Samples per analysis: about 85 ms at 48 kHz, enough to tell the bass bands apart.
pub const WINDOW: usize = 4096;

const LOWEST: f32 = 40.0;
const HIGHEST: f32 = 16_000.0;

/// Edge `i` of the bands, in Hz: each band is the same musical interval wide.
fn edge(i: usize) -> f32 {
    LOWEST * (HIGHEST / LOWEST).powf(i as f32 / BANDS as f32)
}

/// Loudest amplitude of each band, bass first. A full-scale tone at 1 kHz gives 1; treble is
/// raised 3 dB per octave, because music has less of it.
pub fn bands(samples: &[f32], rate: f32) -> [f32; BANDS] {
    if samples.len() < WINDOW || rate <= 0.0 {
        return [0.0; BANDS];
    }
    let samples = &samples[samples.len() - WINDOW..];
    let mut re: Vec<f32> = samples
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let turn = std::f32::consts::TAU * i as f32 / WINDOW as f32;
            s * (0.5 - 0.5 * turn.cos())
        })
        .collect();
    let mut im = vec![0.0; WINDOW];
    fft(&mut re, &mut im);
    let bin = rate / WINDOW as f32;
    std::array::from_fn(|i| {
        let (low, high) = (edge(i), edge(i + 1));
        let first = (low / bin).round() as usize;
        let last = ((high / bin).round() as usize).max(first + 1);
        let peak = (first..last.min(WINDOW / 2))
            .map(|k| re[k].hypot(im[k]))
            .fold(0.0, f32::max);
        // The window halves the amplitude, and the other half is in the mirrored bins.
        peak * 4.0 / WINDOW as f32 * ((low * high).sqrt() / 1000.0).sqrt()
    })
}

/// In-place radix-2 FFT; the length is a power of two.
fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let half = len / 2;
        for k in 0..half {
            let (sin, cos) = (-std::f32::consts::TAU * k as f32 / len as f32).sin_cos();
            for a in (k..n).step_by(len) {
                let b = a + half;
                let (x, y) = (re[b] * cos - im[b] * sin, re[b] * sin + im[b] * cos);
                (re[b], im[b]) = (re[a] - x, im[a] - y);
                (re[a], im[a]) = (re[a] + x, im[a] + y);
            }
        }
        len *= 2;
    }
}

#[cfg(windows)]
pub use capture::Capture;

#[cfg(windows)]
mod capture {
    use windows::core::Result;
    use windows::Win32::Media::Audio::{
        IAudioCaptureClient, IAudioClient, IMMDevice, AUDCLNT_BUFFERFLAGS_SILENT,
        AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, WAVEFORMATEX, WAVEFORMATEXTENSIBLE,
    };
    use windows::Win32::System::Com::{CoTaskMemFree, CLSCTX_ALL};

    const FORMAT_FLOAT: u16 = 3;
    const FORMAT_EXTENSIBLE: u16 = 0xFFFE;
    /// 200 ms, in units of 100 ns: room for several reads.
    const BUFFER: i64 = 2_000_000;

    /// What an output device is playing (WASAPI loopback). Use it on the thread that opened it.
    pub struct Capture {
        client: IAudioClient,
        reader: IAudioCaptureClient,
        channels: usize,
        pub rate: f32,
    }

    /// Whether the samples are 32-bit floats, which Windows uses in every shared mode mix.
    ///
    /// # Safety
    /// `format` points to a format returned by Windows, with the extra bytes it declares.
    unsafe fn is_float(format: *const WAVEFORMATEX) -> bool {
        let f = format.read_unaligned();
        let tag = if f.wFormatTag == FORMAT_EXTENSIBLE && f.cbSize >= 22 {
            let sub = format.cast::<WAVEFORMATEXTENSIBLE>().read_unaligned();
            let guid = sub.SubFormat;
            guid.data1 as u16
        } else {
            f.wFormatTag
        };
        tag == FORMAT_FLOAT && f.wBitsPerSample == 32
    }

    impl Capture {
        /// COM must be initialized on this thread. `Ok(None)`: a format this cannot read.
        pub fn open(device: &IMMDevice) -> Result<Option<Self>> {
            // SAFETY: plain COM calls; the format is copied before it is freed, once.
            unsafe {
                let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
                let format = client.GetMixFormat()?;
                let (float, info) = (is_float(format), format.read_unaligned());
                let started = if float {
                    client.Initialize(
                        AUDCLNT_SHAREMODE_SHARED,
                        AUDCLNT_STREAMFLAGS_LOOPBACK,
                        BUFFER,
                        0,
                        format,
                        None,
                    )
                } else {
                    Ok(())
                };
                CoTaskMemFree(Some(format.cast()));
                started?;
                if !float {
                    return Ok(None);
                }
                let reader: IAudioCaptureClient = client.GetService()?;
                client.Start()?;
                Ok(Some(Self {
                    client,
                    reader,
                    channels: usize::from(info.nChannels).max(1),
                    rate: info.nSamplesPerSec as f32,
                }))
            }
        }

        /// Appends what played since the last call, mixed to mono. Nothing playing adds nothing.
        pub fn read(&mut self, out: &mut Vec<f32>) -> Result<()> {
            // SAFETY: the buffer is valid until ReleaseBuffer, with `frames` × `channels` floats.
            unsafe {
                while self.reader.GetNextPacketSize()? > 0 {
                    let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0u32, 0u32);
                    self.reader
                        .GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
                    let n = frames as usize;
                    if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                        out.resize(out.len() + n, 0.0);
                    } else {
                        let all = std::slice::from_raw_parts(data.cast::<f32>(), n * self.channels);
                        out.extend(
                            all.chunks_exact(self.channels)
                                .map(|c| c.iter().sum::<f32>() / self.channels as f32),
                        );
                    }
                    self.reader.ReleaseBuffer(frames)?;
                }
            }
            Ok(())
        }
    }

    impl Drop for Capture {
        fn drop(&mut self) {
            // SAFETY: the client is alive and was started.
            let _ = unsafe { self.client.Stop() };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f32, amplitude: f32) -> Vec<f32> {
        (0..WINDOW)
            .map(|i| amplitude * (std::f32::consts::TAU * hz * i as f32 / 48_000.0).sin())
            .collect()
    }

    #[test]
    fn each_tone_lights_its_own_band() {
        for i in 0..BANDS {
            let hz = (edge(i) * edge(i + 1)).sqrt();
            let b = bands(&tone(hz, 0.5), 48_000.0);
            let loudest = (0..BANDS).max_by(|&x, &y| b[x].total_cmp(&b[y])).unwrap();
            assert_eq!(loudest, i, "{hz} Hz: {b:?}");
            for (k, v) in b.iter().enumerate().filter(|(k, _)| k.abs_diff(i) > 1) {
                assert!(*v < b[i] * 0.2, "{hz} Hz leaks into band {k}: {b:?}");
            }
        }
    }

    #[test]
    fn a_tone_keeps_its_amplitude_and_silence_is_zero() {
        // A whole number of cycles in the window, so nothing falls between two bins.
        let b = bands(&tone(85.0 * 48_000.0 / WINDOW as f32, 0.5), 48_000.0);
        let loudest = b.iter().copied().fold(0.0, f32::max);
        assert!((0.4..0.6).contains(&loudest), "{b:?}");
        assert_eq!(bands(&[0.0; WINDOW], 48_000.0), [0.0; BANDS]);
        assert_eq!(bands(&[0.5; 10], 48_000.0), [0.0; BANDS], "too short");
    }

    #[test]
    fn bands_above_what_the_device_plays_stay_dark() {
        // 16 kHz headsets: nothing above 8 kHz exists.
        let b = bands(&tone(1000.0, 0.5), 16_000.0);
        assert_eq!(b[BANDS - 1], 0.0);
    }
}
