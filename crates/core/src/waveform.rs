// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! A sound file's shape (#27): how far it goes above and below silence in each of a row of
//! buckets, for the preview to draw as a waveform.
//!
//! The samples come from whatever decoded the file (`--peaks` of a host process, as the video
//! host decodes frames): this only shapes them, so what the preview draws is the same wherever
//! the sound was decoded.

/// One bucket of a waveform: how far the sound reaches up and down, 0 (silence) to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bucket {
    /// The loudest sample above silence.
    pub up: f32,
    /// The loudest below it, as a distance from silence (so it draws upwards too).
    pub down: f32,
}

impl Bucket {
    /// Silence: a bucket nothing was played in.
    pub const SILENT: Self = Self { up: 0.0, down: 0.0 };
}

/// `samples` (one channel, -1 to 1) as `buckets` of peaks, in the order they are played. A
/// bucket nothing lands in is silent; with more buckets than samples, some are.
pub fn peaks(samples: &[f32], buckets: usize) -> Vec<Bucket> {
    if buckets == 0 {
        return Vec::new();
    }
    if samples.is_empty() {
        return vec![Bucket::SILENT; buckets];
    }
    let mut peaks = Vec::with_capacity(buckets);
    for bucket in 0..buckets {
        // The samples of this bucket, by its share of the whole: the last one takes the rest, so
        // none is lost to rounding.
        let from = bucket * samples.len() / buckets;
        let to = if bucket + 1 == buckets {
            samples.len()
        } else {
            (bucket + 1) * samples.len() / buckets
        };
        let Some(share) = samples.get(from..to).filter(|share| !share.is_empty()) else {
            peaks.push(Bucket::SILENT);
            continue;
        };
        let mut up = 0.0f32;
        let mut down = 0.0f32;
        for &sample in share {
            up = up.max(sample);
            down = down.max(-sample);
        }
        peaks.push(Bucket {
            up: up.clamp(0.0, 1.0),
            down: down.clamp(0.0, 1.0),
        });
    }
    peaks
}

/// `interleaved` samples of `channels` channels mixed down to one, as [`peaks`] takes them: a
/// file of several channels is drawn as the sound it is heard as.
pub fn mixed(interleaved: &[f32], channels: usize) -> Vec<f32> {
    if channels <= 1 {
        return interleaved.to_vec();
    }
    interleaved
        .chunks(channels)
        .map(|frame| frame.iter().sum::<f32>() / frame.len() as f32)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Silence draws nothing, and a loud sample reaches the top of its own bucket.
    #[test]
    fn peaks_follow_the_sound() {
        let silent = peaks(&[0.0; 100], 4);
        assert_eq!(silent, vec![Bucket::SILENT; 4]);
        let mut samples = vec![0.0f32; 100];
        samples[70] = 0.8;
        samples[71] = -0.5;
        let peaks = peaks(&samples, 4);
        assert_eq!(
            peaks[2],
            Bucket { up: 0.8, down: 0.5 },
            "the third quarter holds both"
        );
        assert_eq!(peaks[3], Bucket::SILENT, "the fourth is quiet");
        assert_eq!(peaks[0], Bucket::SILENT);
    }

    /// Nothing to draw is nothing; more buckets than samples leaves some silent; the last bucket
    /// keeps the rest of the samples.
    #[test]
    fn edges_of_a_row_of_buckets() {
        assert!(peaks(&[0.1, 0.2], 0).is_empty());
        assert_eq!(peaks(&[], 3), vec![Bucket::SILENT; 3]);
        // One sample among four buckets falls in the last, which keeps what is left over.
        let few = peaks(&[0.5], 4);
        assert_eq!(few[3], Bucket { up: 0.5, down: 0.0 });
        assert_eq!(few[0], Bucket::SILENT);
        // Every sample is in exactly one bucket: a loud last sample is drawn.
        let mut samples = vec![0.0f32; 7];
        samples[6] = 1.0;
        assert_eq!(peaks(&samples, 3)[2].up, 1.0);
    }

    /// Several channels are mixed down, so a sound only in the right channel still shows.
    #[test]
    fn channels_are_mixed_down() {
        let stereo = [0.0, 1.0, 1.0, 0.0];
        assert_eq!(mixed(&stereo, 2), vec![0.5, 0.5]);
        assert_eq!(mixed(&stereo, 1), stereo.to_vec());
    }
}
