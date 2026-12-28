//! The thread that decodes pictures ahead of the clock.

use std::time::{Duration, Instant};

use craft_video::frame::VideoFrame;
use craft_video::{TrackDecoder, TrackDecoderOptions, VideoError};

use crate::movie::{Movie, Shown, check_size};
use crate::state::Shared;
use crate::{Frame, Problem};

/// Decoding threads: 1080p at 60 pictures a second with room to spare, for half the memory of the
/// decoders' own choice (one per core up to sixteen).
const THREADS: usize = 4;
/// The largest picture given out; larger ones are reduced by a whole number.
const MAX_WIDTH: u32 = 2560;
const MAX_HEIGHT: u32 = 1600;
/// How far behind the clock decoding may be before it jumps to a later key picture, in seconds.
const BEHIND: f64 = 1.0;
/// Packets in a row that may fail before the file is called damaged.
const BAD_PACKETS: usize = 60;

fn problem(e: VideoError, codec: &str) -> Problem {
    match e {
        VideoError::Unsupported(what) => Problem::Unsupported(format!("{codec} ({what})")),
        e => Problem::Damaged(e.to_string()),
    }
}

/// One pass from a position on, until its end or the next seek.
struct Pass<'a> {
    shared: &'a Shared,
    movie: &'a Movie,
    epoch: u64,
    /// The part played, in the file's seconds.
    part: (f64, f64),
    /// The position of the part's start in this repeat.
    turn: f64,
    /// Pictures that end before it are decoded for the others only.
    from: f64,
    gap: f64,
    /// When a picture was last given out.
    given: Instant,
}

enum Next {
    /// More packets are wanted.
    More,
    /// The part's end is reached.
    End,
    /// Another position was asked for, or the player is gone.
    Stop,
}

pub fn run(shared: &Shared, movie: &Movie) -> Result<(), Problem> {
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get().min(THREADS));
    let codec = movie.video.params.codec.name();
    let mut decoder = TrackDecoder::with_options(&movie.video.params, TrackDecoderOptions { threads: Some(threads), draft: false })
        .map_err(|e| problem(e, codec))?;
    let mut done = None;
    loop {
        let next =
            shared.wait(Duration::from_secs(5), |s| s.part.filter(|_| done != Some(s.epoch)).map(|part| (s.epoch, part, s.from(), s.options.repeat)));
        let Some((epoch, part, from, repeat)) = next else { return Ok(()) };
        let length = part.1 - part.0;
        let turn = if repeat { (from / length).floor() * length } else { 0.0 };
        let mut pass = Pass { shared, movie, epoch, part, turn, from, gap: movie.video.usual_gap(), given: Instant::now() };
        while pass.play(&mut decoder)? {
            if !repeat {
                shared.frames_done(epoch);
                break;
            }
            pass.turn += length;
        }
        done = Some(epoch);
    }
}

impl Pass<'_> {
    /// Decodes the part once; `false` when it was left before its end.
    fn play(&mut self, decoder: &mut TrackDecoder) -> Result<bool, Problem> {
        let codec = self.movie.video.params.codec.name();
        let track = &self.movie.video;
        let mut i = track.key_before(self.part.0 + (self.from - self.turn).max(0.0));
        decoder.reset().map_err(|e| problem(e, codec))?;
        let (mut bad, mut any) = (0, false);
        while let Some(packet) = track.packets.get(i) {
            let decoded = self
                .movie
                .read(track, i)
                .map_err(Problem::Damaged)
                .and_then(|bytes| decoder.decode(&bytes, micros(packet.at)).map_err(|e| problem(e, codec)));
            i += 1;
            match decoded {
                Ok(frames) => {
                    if !frames.is_empty() {
                        (bad, any) = (0, true);
                    }
                    match self.give(frames)? {
                        Next::More => {}
                        Next::End => return Ok(true),
                        Next::Stop => return Ok(false),
                    }
                }
                // A damaged packet costs the pictures up to the next good one.
                Err(e) => {
                    bad += 1;
                    if matches!(e, Problem::Unsupported(_)) || bad > BAD_PACKETS {
                        return Err(e);
                    }
                    self.shared.drop_frame();
                }
            }
            // Far behind: go on from the last key picture before the clock.
            let now = self.now() - self.turn + self.part.0;
            if track.packets.get(i).is_some_and(|p| p.at < now - BEHIND) {
                let later = track.key_before(now);
                if later > i {
                    i = later;
                    decoder.reset().map_err(|e| problem(e, codec))?;
                }
            }
        }
        let rest = decoder.flush().map_err(|e| problem(e, codec))?;
        any |= !rest.is_empty();
        if !any {
            return Err(Problem::Damaged("none of its pictures can be decoded".to_owned()));
        }
        Ok(!matches!(self.give(rest)?, Next::Stop))
    }

    fn now(&self) -> f64 {
        self.shared.lock().position(Instant::now())
    }

    fn give(&mut self, frames: Vec<VideoFrame>) -> Result<Next, Problem> {
        for frame in frames {
            let in_file = frame.pts.unwrap_or(0) as f64 / 1e6;
            if in_file >= self.part.1 - 1e-4 {
                return Ok(Next::End);
            }
            let at = in_file - self.part.0 + self.turn;
            // Before what is shown at the position asked for, unless it is the last picture.
            let early = at + self.gap <= self.from + 1e-4 || in_file + self.gap <= self.part.0 + 1e-4;
            if early && in_file + 1.5 * self.gap < self.part.1 {
                continue;
            }
            match self.shared.room_for_frame(self.epoch) {
                Some(true) => {}
                Some(false) | None => return Ok(Next::Stop),
            }
            // Too late to be seen; one now and then still shows that it goes on.
            if at + self.gap < self.now() && self.given.elapsed() < Duration::from_millis(250) {
                self.shared.drop_frame();
                continue;
            }
            self.given = Instant::now();
            let picture = picture(frame, self.movie.shown)?;
            self.shared.push_frame(self.epoch, at.max(self.turn), picture);
        }
        Ok(Next::More)
    }
}

fn micros(seconds: f64) -> i64 {
    (seconds * 1e6).round() as i64
}

/// A decoded picture as it is drawn: RGBA, upright, of a size a slide needs.
fn picture(frame: VideoFrame, shown: Shown) -> Result<Frame, Problem> {
    let damaged = |e: String| Problem::Damaged(e);
    let frame = craft_media_source::compositor_frame(frame, craft_time::Tick(0)).map_err(|e| damaged(e.to_string()))?;
    let (width, height) = (frame.width, frame.height);
    check_size(width, height)?;
    let rgba = frame.to_rgba8().map_err(|e| damaged(e.to_string()))?;
    // The file's word on the shape of a pixel, else the video stream's.
    let (pw, ph) = shown.pixel.filter(|&(w, h)| w > 0 && h > 0).unwrap_or(frame.par);
    let pixel = pw.max(1) as f32 / ph.max(1) as f32;
    let aspect = width.max(1) as f32 * pixel / height.max(1) as f32;
    let by = width.div_ceil(MAX_WIDTH).max(height.div_ceil(MAX_HEIGHT)).max(1);
    let (width, height, rgba) = if by > 1 { reduced(width, height, &rgba, by) } else { (width, height, rgba) };
    let (width, height, rgba) = turned(width, height, rgba, shown.turns);
    let aspect = if shown.turns % 2 == 1 { 1.0 / aspect } else { aspect };
    Ok(Frame { width, height, rgba, aspect })
}

/// Every `by` × `by` pixels averaged to one.
fn reduced(width: u32, height: u32, rgba: &[u8], by: u32) -> (u32, u32, Vec<u8>) {
    let (w, h, n) = (width as usize, (height / by) as usize, by as usize);
    let out_w = w / n;
    let mut out = Vec::with_capacity(out_w * h * 4);
    for y in 0..h {
        for x in 0..out_w {
            let mut sum = [0u32; 4];
            for row in y * n..(y + 1) * n {
                let at = (row * w + x * n) * 4;
                for pixel in rgba.get(at..at + n * 4).unwrap_or_default().chunks_exact(4) {
                    for (s, v) in sum.iter_mut().zip(pixel) {
                        *s += u32::from(*v);
                    }
                }
            }
            out.extend(sum.map(|s| (s / (by * by)) as u8));
        }
    }
    (out_w as u32, h as u32, out)
}

/// The picture after `turns` quarter turns clockwise.
fn turned(width: u32, height: u32, rgba: Vec<u8>, turns: u8) -> (u32, u32, Vec<u8>) {
    let (w, h) = (width as usize, height as usize);
    let turns = turns % 4;
    if turns == 0 {
        return (width, height, rgba);
    }
    let (out_w, out_h) = if turns == 2 { (w, h) } else { (h, w) };
    let mut out = Vec::with_capacity(rgba.len());
    for y in 0..out_h {
        for x in 0..out_w {
            let (from_x, from_y) = match turns {
                1 => (y, h - 1 - x),
                2 => (w - 1 - x, h - 1 - y),
                _ => (w - 1 - y, x),
            };
            let at = (from_y * w + from_x) * 4;
            out.extend_from_slice(rgba.get(at..at + 4).unwrap_or(&[0, 0, 0, 255]));
        }
    }
    (out_w as u32, out_h as u32, out)
}
