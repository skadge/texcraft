//! The thread that decodes the sound ahead of the clock and keeps the output device.

use std::sync::Arc;
use std::time::{Duration, Instant};

use craft_audio::{AudioBuffer, Speaker, TrackDecoder};
use craft_audio_dsp::resample::StreamResampler;

use crate::Speakers;
use crate::movie::{Movie, Track};
use crate::state::{Shared, State};

/// A device stays open this long after a pause or a mute, so that going on is quick.
const KEEP_OPEN: Duration = Duration::from_secs(3);
/// Packets closer than this to where the last one ended follow it without a seam, in seconds.
const SEAM: f64 = 0.02;

/// The output device, open while sound is wanted.
struct Device<'a> {
    shared: &'a Arc<Shared>,
    speakers: &'a dyn Speakers,
    rate: u32,
    open: Option<Box<dyn std::any::Any>>,
    unwanted: Option<Instant>,
    /// It could not be opened; asked again at the next play.
    refused: bool,
}

impl Device<'_> {
    /// Waits like [`Shared::wait`], opening and closing the device as it is wanted.
    fn attend<T>(&mut self, mut ready: impl FnMut(&mut State) -> Option<T>) -> Option<T> {
        enum Do<T> {
            Open,
            Close,
            Ready(T),
        }
        loop {
            let (open, refused) = (self.open.is_some(), self.refused);
            let unwanted = &mut self.unwanted;
            let mut asks = refused;
            let next = self.shared.wait(Duration::from_millis(50), |s| {
                let wanted = s.wants_device();
                // A refusal stands until the next play.
                asks &= wanted;
                if wanted && !open && !asks {
                    return Some(Do::Open);
                }
                if wanted || !open {
                    *unwanted = None;
                } else if unwanted.get_or_insert_with(Instant::now).elapsed() > KEEP_OPEN {
                    return Some(Do::Close);
                }
                ready(s).map(Do::Ready)
            })?;
            self.refused = asks;
            match next {
                Do::Ready(t) => return Some(t),
                Do::Close => self.open = None,
                Do::Open => {
                    let its = Arc::clone(self.shared);
                    match self.speakers.open(self.rate, Box::new(move |out, latency| its.fill(out, latency))) {
                        Ok(device) => {
                            self.open = Some(device);
                            self.shared.lock().no_sound = None;
                        }
                        Err(why) => {
                            self.refused = true;
                            self.shared.without_sound(why, true);
                        }
                    }
                }
            }
        }
    }
}

/// The sound given out since a seek.
struct Given {
    epoch: u64,
    rate: u32,
    out_rate: u32,
    resampler: Option<StreamResampler>,
    /// Frames since the position asked for, at the track's rate and at the device's.
    frames: i64,
    out_frames: i64,
    /// What the resampler has yet to read, up to `frames`.
    pending: Vec<[f32; 2]>,
}

/// One time through the part played, all in seconds.
struct Turn {
    /// The part, in the file's time.
    part: (f64, f64),
    /// The position of its start in this repeat.
    at: f64,
    /// The position asked for.
    from: f64,
}

pub fn run(shared: &Arc<Shared>, movie: &Movie, speakers: &dyn Speakers) {
    let Some(track) = &movie.sound else { return };
    let first: Vec<Vec<u8>> = (0..track.packets.len().min(8)).filter_map(|i| movie.read(track, i).ok()).collect();
    let lookahead: Vec<&[u8]> = first.iter().map(Vec::as_slice).collect();
    let mut decoder = match TrackDecoder::new(&track.params, &lookahead) {
        Ok(d) => d,
        Err(e) => return shared.without_sound(e.to_string(), false),
    };
    let rate = decoder.sample_rate();
    if !(1_000..=384_000).contains(&rate) {
        return shared.without_sound(format!("unsupported sample rate: {rate} Hz"), false);
    }
    let out_rate = speakers.rate(rate);
    let mut device = Device { shared, speakers, rate: out_rate, open: None, unwanted: None, refused: false };
    let mut done = None;
    loop {
        let next = device.attend(|s| s.part.filter(|_| done != Some(s.epoch)).map(|part| (s.epoch, part, s.from(), s.options.repeat)));
        let Some((epoch, part, from, repeat)) = next else { return };
        let resampler = (out_rate != rate).then(|| StreamResampler::new(rate, out_rate));
        let mut given = Given { epoch, rate, out_rate, resampler, frames: 0, out_frames: 0, pending: Vec::new() };
        let length = part.1 - part.0;
        let mut turn = Turn { part, at: if repeat { (from / length).floor() * length } else { 0.0 }, from };
        while given.play(&mut device, &mut decoder, movie, track, &turn).is_some() {
            let end = ((turn.at + length - from) * f64::from(rate)).round() as i64;
            // A repeat starts where the pictures' does.
            if !repeat || given.silence(&mut device, end).is_none() {
                break;
            }
            turn.at += length;
        }
        let mut s = shared.lock();
        if s.epoch == epoch {
            s.sound_done = true;
        }
        drop(s);
        done = Some(epoch);
    }
}

impl Given {
    /// Gives out the sound of one turn; `None` when another position is asked for.
    fn play(&mut self, device: &mut Device<'_>, decoder: &mut TrackDecoder, movie: &Movie, track: &Track, turn: &Turn) -> Option<()> {
        let rate = f64::from(self.rate);
        let frame = |in_file: f64| ((in_file - turn.part.0 + turn.at - turn.from) * rate).round() as i64;
        let end = frame(turn.part.1);
        let from = turn.part.0 + (turn.from - turn.at).max(0.0);
        // A codec needs some sound before the first it gets right.
        let before = f64::from(u32::try_from(decoder.preroll()).unwrap_or(u32::MAX)) / rate;
        let mut i = track.key_before(from - before).saturating_sub(1);
        decoder.reset();
        let mut cursor: Option<i64> = None;
        while let Some(packet) = track.packets.get(i).filter(|p| p.at < turn.part.1) {
            let bytes = movie.read(track, i).unwrap_or_default();
            i += 1;
            let sound = decoder.decode(&bytes).or_else(|_| decoder.conceal(Some(&bytes))).unwrap_or_default();
            if sound.frames() == 0 || sound.sample_rate != self.rate {
                continue;
            }
            let at = frame(packet.at);
            let start = cursor.filter(|c| (c - at).abs() as f64 <= SEAM * rate).unwrap_or(at);
            let samples = stereo(&sound, &decoder.layout().speakers());
            cursor = Some(start + samples.len() as i64);
            self.silence(device, start.min(end))?;
            let skip = usize::try_from(self.frames - start).unwrap_or(0).min(samples.len());
            let room = usize::try_from(end - self.frames).unwrap_or(0);
            let wanted = samples.get(skip..).unwrap_or_default();
            self.push(device, wanted.get(..room).unwrap_or(wanted))?;
        }
        Some(())
    }

    /// Silence up to frame `until`.
    fn silence(&mut self, device: &mut Device<'_>, until: i64) -> Option<()> {
        while self.frames < until {
            let n = usize::try_from(until - self.frames).unwrap_or(0).min(4096);
            self.push(device, &vec![[0.0; 2]; n])?;
        }
        Some(())
    }

    /// Adds `samples` once there is room, at the device's rate.
    fn push(&mut self, device: &mut Device<'_>, samples: &[[f32; 2]]) -> Option<()> {
        let epoch = self.epoch;
        for part in samples.chunks(4096) {
            let current = device.attend(|s| if s.epoch != epoch { Some(false) } else { (!s.sound_full()).then_some(true) })?;
            if !current {
                return None;
            }
            self.frames += part.len() as i64;
            let Some(resampler) = &mut self.resampler else {
                device.shared.push_sound(epoch, self.out_rate, part);
                continue;
            };
            self.pending.extend(part);
            let first = self.frames - self.pending.len() as i64;
            // As much as the source frames so far decide; the last is the one it interpolates to.
            let until = (self.frames - 1).max(0) * i64::from(self.out_rate) / i64::from(self.rate);
            let n = usize::try_from(until - self.out_frames).unwrap_or(0);
            let (pending, mut read) = (&self.pending, 0);
            let out = resampler.process(self.out_frames, n, |start, frames| {
                let frame = |i: usize| usize::try_from(start - first + i as i64).ok().and_then(|at| pending.get(at)).copied().unwrap_or_default();
                read = usize::try_from(start - first + frames as i64).unwrap_or(0);
                (0..2).map(|c| (0..frames).map(|i| frame(i).get(c).copied().unwrap_or(0.0)).collect()).collect()
            });
            self.pending.drain(..read.min(self.pending.len()));
            let (left, right) = (out.first().map_or(&[][..], Vec::as_slice), out.get(1).map_or(&[][..], Vec::as_slice));
            let out: Vec<[f32; 2]> = left.iter().zip(right).map(|(l, r)| [*l, *r]).collect();
            self.out_frames += out.len() as i64;
            device.shared.push_sound(epoch, self.out_rate, &out);
        }
        Some(())
    }
}

/// `sound` for two speakers: the ones at the sides on their side, those in the middle on both, each
/// at half the power (as ITU-R BS.775 has it); the bass effects are left out.
fn stereo(sound: &AudioBuffer, speakers: &[Speaker]) -> Vec<[f32; 2]> {
    use Speaker::{
        BackCenter, BackLeft, BackRight, FrontCenter, FrontLeft, FrontRight, Lfe, SideLeft, SideRight, TopBackLeft, TopBackRight, TopFrontLeft,
        TopFrontRight,
    };
    let mut out = vec![[0.0_f32; 2]; sound.frames()];
    let half = std::f32::consts::FRAC_1_SQRT_2;
    for (i, channel) in sound.channels.iter().enumerate() {
        let [left, right] = match (sound.channels.len(), speakers.get(i)) {
            (1, _) => [1.0, 1.0],
            (_, Some(FrontLeft)) => [1.0, 0.0],
            (_, Some(FrontRight)) => [0.0, 1.0],
            (_, Some(BackLeft | SideLeft | TopFrontLeft | TopBackLeft)) => [half, 0.0],
            (_, Some(BackRight | SideRight | TopFrontRight | TopBackRight)) => [0.0, half],
            (_, Some(FrontCenter | BackCenter)) => [half, half],
            (_, Some(Lfe)) => [0.0, 0.0],
            (2, None) => [if i == 0 { 1.0 } else { 0.0 }, if i == 1 { 1.0 } else { 0.0 }],
            _ => [half, half],
        };
        for (o, v) in out.iter_mut().zip(channel) {
            let v = if v.is_finite() { *v } else { 0.0 };
            *o = [o[0] + left * v, o[1] + right * v];
        }
    }
    for o in &mut out {
        *o = o.map(|v| v.clamp(-1.0, 1.0));
    }
    out
}
