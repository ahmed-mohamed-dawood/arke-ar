//! An audio file's shape, for the preview's waveform (#27): the loudest sample in each of a fixed
//! number of slices of the sound, which is what a waveform is.
//!
//! Two kinds of file are read here, and both without a decoder, because both are samples already:
//! WAV (RIFF) and AIFF, in their uncompressed forms (8, 16, 24 and 32-bit integers, and 32 or
//! 64-bit floats for WAV). Compressed audio (MP3, M4A/AAC, OGG, FLAC) is decoded by the system
//! (Media Foundation, through the platform layer) and handed here as samples too, so the shape is
//! worked out in one place.
//!
//! Nothing here touches the disk or a window: the caller reads the file and draws the result.

/// Most samples read from a file: a preview's shape needs a few thousand slices, not every sample
/// of an hour-long recording (and a bucket takes the loudest of its samples, so a short file and a
/// long one look the same).
pub const MAX_SAMPLES: usize = 32 * 1024 * 1024;

/// A sound's shape: for each of `buckets` equal slices, the loudest sample in it, from 0 (silence)
/// to 1 (the loudest a sample can be).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Waveform {
    /// One value per slice, left to right.
    pub peaks: Vec<f32>,
    /// Samples per second, when the file says (48000, 44100, ...).
    pub rate: Option<u32>,
    /// Channels in the file (1 mono, 2 stereo), when it says.
    pub channels: Option<u16>,
    /// The sound's length in seconds, when it can be told.
    pub seconds: Option<f64>,
}

impl Waveform {
    /// Whether there is a shape to draw (an empty or silent file has none worth a picture).
    pub fn is_empty(&self) -> bool {
        self.peaks.is_empty()
    }
}

/// How a file's samples are stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SampleFormat {
    /// Unsigned 8-bit, silence at 128.
    U8,
    /// Signed 16-bit, little-endian.
    S16Le,
    /// Signed 24-bit, little-endian.
    S24Le,
    /// Signed 32-bit, little-endian.
    S32Le,
    /// 32-bit float.
    F32,
    /// 64-bit float.
    F64,
    /// Signed 8-bit.
    S8,
    /// Signed 16-bit, big-endian (AIFF).
    S16Be,
    /// Signed 24-bit, big-endian.
    S24Be,
    /// Signed 32-bit, big-endian.
    S32Be,
}

impl SampleFormat {
    /// Bytes per sample.
    pub const fn width(self) -> usize {
        match self {
            Self::U8 | Self::S8 => 1,
            Self::S16Le | Self::S16Be => 2,
            Self::S24Le | Self::S24Be => 3,
            Self::S32Le | Self::S32Be | Self::F32 => 4,
            Self::F64 => 8,
        }
    }
}

/// The shape of `samples`, interleaved, in `format`, in `buckets` slices. `None` when there are no
/// samples or the format doesn't fit them.
pub fn peaks(
    samples: &[u8],
    format: SampleFormat,
    channels: u16,
    buckets: usize,
) -> Option<Vec<f32>> {
    let width = format.width();
    let channels = channels.max(1) as usize;
    let frames = samples.len() / (width * channels);
    if frames == 0 || buckets == 0 {
        return None;
    }
    let mut peaks = vec![0f32; buckets];
    for frame in 0..frames {
        let at = frame * width * channels;
        // A frame's loudness is its loudest channel, so a sound on one side of a stereo file
        // still shows.
        let mut loudest = 0f32;
        for channel in 0..channels {
            let start = at + channel * width;
            let Some(sample) = samples.get(start..start + width) else {
                continue;
            };
            loudest = loudest.max(amplitude(sample, format));
        }
        let bucket = frame * buckets / frames;
        if let Some(peak) = peaks.get_mut(bucket) {
            *peak = peak.max(loudest);
        }
    }
    Some(peaks)
}

/// One sample's amplitude, from 0 to 1.
fn amplitude(sample: &[u8], format: SampleFormat) -> f32 {
    let value = match format {
        SampleFormat::U8 => (f32::from(sample[0]) - 128.) / 128.,
        SampleFormat::S8 => f32::from(sample[0].cast_signed()) / 128.,
        SampleFormat::S16Le => f32::from(i16::from_le_bytes([sample[0], sample[1]])) / 32768.,
        SampleFormat::S16Be => f32::from(i16::from_be_bytes([sample[0], sample[1]])) / 32768.,
        SampleFormat::S24Le => {
            let value = i32::from_le_bytes([0, sample[0], sample[1], sample[2]]) >> 8;
            value as f32 / 8_388_608.
        }
        SampleFormat::S24Be => {
            let value = i32::from_be_bytes([sample[0], sample[1], sample[2], 0]) >> 8;
            value as f32 / 8_388_608.
        }
        SampleFormat::S32Le => {
            i32::from_le_bytes([sample[0], sample[1], sample[2], sample[3]]) as f32 / 2_147_483_648.
        }
        SampleFormat::S32Be => {
            i32::from_be_bytes([sample[0], sample[1], sample[2], sample[3]]) as f32 / 2_147_483_648.
        }
        SampleFormat::F32 => f32::from_le_bytes([sample[0], sample[1], sample[2], sample[3]]),
        SampleFormat::F64 => f64::from_le_bytes([
            sample[0], sample[1], sample[2], sample[3], sample[4], sample[5], sample[6], sample[7],
        ]) as f32,
    };
    value.abs().clamp(0., 1.)
}

/// The shape of a WAV (RIFF) file's sound, `buckets` slices wide. `None` when the file isn't a WAV
/// or its sound is in a form not read here (a compressed WAV).
pub fn wav(bytes: &[u8], buckets: usize) -> Option<Waveform> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return None;
    }
    let mut format = None;
    let mut channels = 1u16;
    let mut rate = None;
    let mut data: &[u8] = &[];
    let mut at = 12;
    while at + 8 <= bytes.len() {
        let id = &bytes[at..at + 4];
        let size = u32::from_le_bytes([bytes[at + 4], bytes[at + 5], bytes[at + 6], bytes[at + 7]])
            as usize;
        let body = bytes.get(at + 8..(at + 8 + size).min(bytes.len()))?;
        match id {
            b"fmt " => {
                if body.len() < 16 {
                    return None;
                }
                // 1 = PCM, 3 = IEEE float, 0xFFFE = extensible (its real form follows).
                let tag = u16::from_le_bytes([body[0], body[1]]);
                channels = u16::from_le_bytes([body[2], body[3]]).max(1);
                rate = Some(u32::from_le_bytes([body[4], body[5], body[6], body[7]]));
                let width = u16::from_le_bytes([body[14], body[15]]);
                let float = if tag == 0xFFFE && body.len() >= 26 {
                    u16::from_le_bytes([body[24], body[25]]) == 3
                } else {
                    tag == 3
                };
                format = match (float, width) {
                    (false, 8) => Some(SampleFormat::U8),
                    (false, 16) => Some(SampleFormat::S16Le),
                    (false, 24) => Some(SampleFormat::S24Le),
                    (false, 32) => Some(SampleFormat::S32Le),
                    (true, 32) => Some(SampleFormat::F32),
                    (true, 64) => Some(SampleFormat::F64),
                    _ => None,
                };
            }
            b"data" => {
                data = &body[..body.len().min(MAX_SAMPLES)];
                // The sound's own chunk is the one the format describes: take it and stop.
                break;
            }
            _ => {}
        }
        at += 8 + size + (size & 1);
    }
    let format = format?;
    let peaks = peaks(data, format, channels, buckets)?;
    let frames = data.len() / (format.width() * usize::from(channels));
    let seconds = rate
        .filter(|r| *r > 0)
        .map(|r| frames as f64 / f64::from(r));
    Some(Waveform {
        peaks,
        rate,
        channels: Some(channels),
        seconds,
    })
}

/// The shape of an AIFF file's sound (uncompressed, big-endian samples), `buckets` slices wide.
/// AIFC files (compressed) are not read.
pub fn aiff(bytes: &[u8], buckets: usize) -> Option<Waveform> {
    if bytes.len() < 12 || &bytes[0..4] != b"FORM" {
        return None;
    }
    let kind = &bytes[8..12];
    if kind != b"AIFF" && kind != b"AIFC" {
        return None;
    }
    let mut channels = 1u16;
    let mut rate = None;
    let mut bits = 0u16;
    let mut compressed = false;
    let mut data: &[u8] = &[];
    let mut at = 12;
    while at + 8 <= bytes.len() {
        let id = &bytes[at..at + 4];
        let size = u32::from_be_bytes([bytes[at + 4], bytes[at + 5], bytes[at + 6], bytes[at + 7]])
            as usize;
        let body = bytes.get(at + 8..(at + 8 + size).min(bytes.len()))?;
        match id {
            b"COMM" => {
                if body.len() < 18 {
                    return None;
                }
                channels = u16::from_be_bytes([body[0], body[1]]).max(1);
                bits = u16::from_be_bytes([body[6], body[7]]);
                rate = Some(aiff_rate(&body[8..18])?);
                // AIFC names its compression; "NONE" and "sowt" are plain samples.
                if kind == b"AIFC" && body.len() >= 22 {
                    let name = &body[18..22];
                    compressed = name != b"NONE" && name != b"sowt";
                }
            }
            b"SSND" => {
                // Eight bytes of offset and block size come before the samples.
                if body.len() < 8 {
                    return None;
                }
                let offset = u32::from_be_bytes([body[0], body[1], body[2], body[3]]) as usize;
                let start = 8 + offset;
                if start >= body.len() {
                    return None;
                }
                data = &body[start..body.len().min(start + MAX_SAMPLES)];
                break;
            }
            _ => {}
        }
        at += 8 + size + (size & 1);
    }
    if compressed {
        return None;
    }
    let format = match bits {
        8 => SampleFormat::S8,
        16 => SampleFormat::S16Be,
        24 => SampleFormat::S24Be,
        32 => SampleFormat::S32Be,
        _ => return None,
    };
    let peaks = peaks(data, format, channels, buckets)?;
    let frames = data.len() / (format.width() * usize::from(channels));
    let seconds = rate
        .filter(|r| *r > 0)
        .map(|r| frames as f64 / f64::from(r));
    Some(Waveform {
        peaks,
        rate,
        channels: Some(channels),
        seconds,
    })
}

/// An AIFF sample rate: an 80-bit IEEE 754 extended number, which is how that format writes it.
fn aiff_rate(bytes: &[u8]) -> Option<u32> {
    if bytes.len() < 10 {
        return None;
    }
    let exponent = u16::from_be_bytes([bytes[0], bytes[1]]) & 0x7FFF;
    let mantissa = u64::from_be_bytes([
        bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7], bytes[8], bytes[9],
    ]);
    if exponent == 0 && mantissa == 0 {
        return Some(0);
    }
    let value = (mantissa as f64) * 2f64.powi(i32::from(exponent) - 16383 - 63);
    (value.is_finite() && value >= 0.).then(|| value.round() as u32)
}

/// The shape of a file's sound, by its kind: WAV or AIFF. `None` for anything else, which the
/// platform decodes into samples instead.
pub fn from_bytes(bytes: &[u8], buckets: usize) -> Option<Waveform> {
    wav(bytes, buckets).or_else(|| aiff(bytes, buckets))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A WAV file holding `samples` as 16-bit mono at 8000 Hz.
    fn wav_16(samples: &[i16]) -> Vec<u8> {
        let mut data = Vec::new();
        for sample in samples {
            data.extend_from_slice(&sample.to_le_bytes());
        }
        riff(&data, 1, 16, 8000)
    }

    /// A WAV file with a `fmt ` chunk and a `data` chunk of `data`.
    fn riff(data: &[u8], channels: u16, bits: u16, rate: u32) -> Vec<u8> {
        let mut out = b"RIFF".to_vec();
        out.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
        out.extend_from_slice(b"WAVE");
        out.extend_from_slice(b"fmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&channels.to_le_bytes());
        out.extend_from_slice(&rate.to_le_bytes());
        out.extend_from_slice(&(rate * u32::from(channels) * u32::from(bits) / 8).to_le_bytes());
        out.extend_from_slice(&(channels * bits / 8).to_le_bytes());
        out.extend_from_slice(&bits.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(data);
        out
    }

    #[test]
    fn a_silent_file_has_a_flat_shape() {
        let wave = wav(&wav_16(&[0; 800]), 8).expect("a wav");
        assert_eq!(wave.peaks.len(), 8);
        assert!(wave.peaks.iter().all(|peak| *peak == 0.));
        assert_eq!(wave.rate, Some(8000));
        assert_eq!(wave.channels, Some(1));
        assert_eq!(wave.seconds, Some(0.1));
    }

    #[test]
    fn a_loud_half_shows_half_way() {
        // 800 samples at 8000 Hz: 0.1 s, the first half quiet and the second at half scale.
        let mut samples = vec![0i16; 400];
        samples.extend(std::iter::repeat_n(16384i16, 400));
        let wave = wav(&wav_16(&samples), 2).expect("a wav");
        assert_eq!(wave.peaks.len(), 2);
        assert!(wave.peaks[0] < 0.01, "{}", wave.peaks[0]);
        assert!((wave.peaks[1] - 0.5).abs() < 0.01, "{}", wave.peaks[1]);
    }

    #[test]
    fn a_full_scale_sample_is_one() {
        let wave = wav(&wav_16(&[i16::MIN, 0, i16::MAX]), 1).expect("a wav");
        assert!((wave.peaks[0] - 1.).abs() < 0.001);
    }

    #[test]
    fn the_loudest_channel_is_the_frame() {
        // Stereo: the left channel loud, the right silent.
        let mut data = Vec::new();
        for _ in 0..100 {
            data.extend_from_slice(&20000i16.to_le_bytes());
            data.extend_from_slice(&0i16.to_le_bytes());
        }
        let wave = wav(&riff(&data, 2, 16, 44100), 1).expect("a wav");
        assert_eq!(wave.channels, Some(2));
        assert!(wave.peaks[0] > 0.5, "{}", wave.peaks[0]);
    }

    #[test]
    fn eight_bit_samples_are_unsigned() {
        // Silence is 128 in 8-bit WAV: two silent samples, then the loudest and the quietest.
        let data = vec![128u8, 128, 255, 0];
        let wave = wav(&riff(&data, 1, 8, 8000), 2).expect("a wav");
        assert!(wave.peaks[0] < 0.01);
        assert!((wave.peaks[1] - 1.).abs() < 0.01);
    }

    #[test]
    fn a_file_that_is_not_a_wav_has_no_shape() {
        assert!(wav(b"not a wave file at all", 4).is_none());
        assert!(from_bytes(b"ID3\x04\x00\x00\x00\x00\x00\x00", 4).is_none());
    }

    #[test]
    fn an_aiff_rate_reads_as_its_number() {
        // 44100 in 80-bit extended: exponent 0x400E, mantissa 0xAC44000000000000.
        let bytes = [0x40u8, 0x0E, 0xAC, 0x44, 0, 0, 0, 0, 0, 0];
        assert_eq!(aiff_rate(&bytes), Some(44100));
    }

    #[test]
    fn an_aiff_file_is_read() {
        let samples: Vec<i16> = std::iter::repeat_n(12000i16, 200).collect();
        let mut data = Vec::new();
        for sample in &samples {
            data.extend_from_slice(&sample.to_be_bytes());
        }
        let mut out = b"FORM".to_vec();
        out.extend_from_slice(&(4 + 26 + 8 + 8 + data.len() as u32).to_be_bytes());
        out.extend_from_slice(b"AIFF");
        out.extend_from_slice(b"COMM");
        out.extend_from_slice(&18u32.to_be_bytes());
        out.extend_from_slice(&1u16.to_be_bytes()); // channels
        out.extend_from_slice(&200u32.to_be_bytes()); // frames
        out.extend_from_slice(&16u16.to_be_bytes()); // bits
        out.extend_from_slice(&[0x40, 0x0E, 0xAC, 0x44, 0, 0, 0, 0, 0, 0]);
        out.extend_from_slice(b"SSND");
        out.extend_from_slice(&((8 + data.len()) as u32).to_be_bytes());
        out.extend_from_slice(&0u32.to_be_bytes());
        out.extend_from_slice(&0u32.to_be_bytes());
        out.extend_from_slice(&data);
        let wave = aiff(&out, 4).expect("an aiff");
        assert_eq!(wave.peaks.len(), 4);
        assert!(wave.peaks.iter().all(|peak| *peak > 0.3));
        assert_eq!(wave.rate, Some(44100));
    }
}
