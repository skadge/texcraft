//! A video file taken apart: which container it is, by its first bytes, its first video track and
//! its first sound track, and their packets with their times.

use std::io::Read;

use craft_media::{ByteSource, CodecParams, FileReader, isobmff, matroska};

use crate::{Problem, Source};

/// The largest picture taken: 4K cinema. A decoder keeps up to sixteen.
const MAX_PIXELS: u64 = 4096 * 2304;

/// One packet of a track, in the order it is decoded.
#[derive(Debug, Clone, Copy)]
pub struct Packet {
    /// When it is shown or heard, in seconds from the file's start.
    pub at: f64,
    /// Decoding can start at it.
    pub key: bool,
}

/// A track of a [`Movie`].
#[derive(Debug)]
pub struct Track {
    index: usize,
    pub params: CodecParams,
    pub packets: Vec<Packet>,
}

/// How the pictures of a track are shown.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Shown {
    /// Quarter turns clockwise (a phone held upright records on its side).
    pub turns: u8,
    /// Width over height of a pixel, when the container says.
    pub pixel: Option<(u32, u32)>,
}

enum Container {
    Mp4(Box<isobmff::Mp4File>),
    Matroska(Box<matroska::MkvFile>),
}

pub struct Movie {
    source: Box<dyn ByteSource + Send + Sync>,
    container: Container,
    pub video: Track,
    pub shown: Shown,
    pub sound: Option<Track>,
    /// Its end in seconds: the later of the pictures' and the sound's.
    pub end: f64,
}

impl std::fmt::Debug for Movie {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Movie").field("shown", &self.shown).field("end", &self.end).finish_non_exhaustive()
    }
}

/// What a file is, from its first bytes: `Ok` with whether it is Matroska.
fn is_matroska(head: &[u8]) -> Result<bool, Problem> {
    let kind = |at: usize| head.get(at..at + 4).unwrap_or_default();
    match (kind(0), kind(4)) {
        (b"\x1A\x45\xDF\xA3", _) => Ok(true),
        // The boxes an MP4 or QuickTime file may start with.
        (_, b"ftyp" | b"moov" | b"mdat" | b"wide" | b"free" | b"skip" | b"pnot") => Ok(false),
        (b"RIFF", _) if kind(8) == b"AVI " => Err(Problem::Unsupported("AVI".to_owned())),
        (b"OggS", _) => Err(Problem::Unsupported("Ogg".to_owned())),
        (b"FLV\x01", _) => Err(Problem::Unsupported("Flash Video".to_owned())),
        (b"\x30\x26\xB2\x75", _) => Err(Problem::Unsupported("Windows Media".to_owned())),
        (b"\x00\x00\x01\xBA" | b"\x00\x00\x01\xB3", _) => Err(Problem::Unsupported("MPEG".to_owned())),
        _ => Err(Problem::NotAVideo),
    }
}

fn io(e: &std::io::Error) -> Problem {
    if e.kind() == std::io::ErrorKind::NotFound { Problem::Missing } else { Problem::Unreadable(e.to_string()) }
}

impl Movie {
    pub fn open(source: Source) -> Result<Self, Problem> {
        let source: Box<dyn ByteSource + Send + Sync> = match source {
            Source::File(path) => Box::new(FileReader::open(&path).map_err(|e| io(&e))?),
            Source::Load(load) => Box::new(load().ok_or_else(|| Problem::Damaged("it could not be taken out of the PDF".to_owned()))?),
        };
        let mut head = [0; 12];
        let n = usize::try_from(source.len()).unwrap_or(usize::MAX).min(head.len());
        source.read_at(0, &mut head[..n]).map_err(|e| io(&e))?;
        let damaged = |e: String| Problem::Damaged(e);
        let (container, video, shown, sound) = if is_matroska(&head[..n])? {
            let file = matroska::open(&*source).map_err(|e| damaged(e.to_string()))?;
            let video = file.track_of_kind(matroska::TrackKind::Video).ok_or(Problem::NotAVideo)?;
            let info = file.tracks.get(video).and_then(|t| t.video.as_ref());
            let shown = Shown { turns: info.and_then(|v| v.display_rotation()).unwrap_or(0), pixel: info.map(|v| v.pixel_aspect()) };
            let sound = file.track_of_kind(matroska::TrackKind::Audio).and_then(|i| matroska_track(&file, i));
            let video = matroska_track(&file, video);
            (Container::Matroska(Box::new(file)), video, shown, sound)
        } else {
            let file = isobmff::open(&*source).map_err(|e| damaged(e.to_string()))?;
            let video = file.track_of_kind(isobmff::TrackKind::Video).ok_or(Problem::NotAVideo)?;
            let turns = file.tracks.get(video).and_then(isobmff::Track::display_rotation).unwrap_or(0);
            let sound = file.track_of_kind(isobmff::TrackKind::Audio).and_then(|i| mp4_track(&file, i));
            let video = mp4_track(&file, video);
            (Container::Mp4(Box::new(file)), video, Shown { turns, pixel: None }, sound)
        };
        let (video, video_end) = video.ok_or_else(|| damaged("it has no pictures".to_owned()))?;
        if let (Some(w), Some(h)) = (video.params.width, video.params.height) {
            check_size(w, h)?;
        }
        let (sound, sound_end) = sound.map_or((None, 0.0), |(t, end)| (Some(t), end));
        Ok(Self { source, container, video, shown, sound, end: video_end.max(sound_end) })
    }

    /// The bytes of packet `i` of `track`.
    pub fn read(&self, track: &Track, i: usize) -> Result<Vec<u8>, String> {
        match &self.container {
            Container::Mp4(f) => f.read_sample(&*self.source, track.index, i).map_err(|e| e.to_string()),
            Container::Matroska(f) => f.read_sample(&*self.source, track.index, i).map_err(|e| e.to_string()),
        }
    }
}

/// Refuses pictures no slide needs.
pub fn check_size(width: u32, height: u32) -> Result<(), Problem> {
    if u64::from(width) * u64::from(height) > MAX_PIXELS { Err(Problem::TooLarge(width, height)) } else { Ok(()) }
}

/// Track `i` and where it ends; none when it has no packets.
fn mp4_track(file: &isobmff::Mp4File, index: usize) -> Option<(Track, f64)> {
    let t = file.tracks.get(index)?;
    let scale = f64::from(t.timescale.max(1));
    let mut end: f64 = 0.0;
    let mut packets = Vec::with_capacity(t.samples.len());
    for s in &t.samples {
        let at = s.pts.saturating_add(t.edit_offset) as f64 / scale;
        end = end.max(at + f64::from(s.duration) / scale);
        packets.push(Packet { at, key: s.is_sync });
    }
    (!packets.is_empty()).then(|| (Track { index, params: t.codec_params(), packets }, end))
}

fn matroska_track(file: &matroska::MkvFile, index: usize) -> Option<(Track, f64)> {
    let t = file.tracks.get(index)?;
    // Encrypted, or compressed as a whole: read as a track of an unknown codec.
    let params = if t.frames_readable() { t.codec_params() } else { CodecParams::new(craft_media::CodecId::Unknown) };
    let delay = t.codec_delay_ns as f64 / 1e9;
    let mut packets = Vec::with_capacity(t.samples.len());
    let (mut last, mut before, mut end): (f64, f64, f64) = (0.0, 0.0, 0.0);
    for s in &t.samples {
        let at = t.ticks_to_ns(s.pts) as f64 / 1e9 - delay;
        let long = t.ticks_to_ns(i64::try_from(s.duration).unwrap_or(0)) as f64 / 1e9;
        end = end.max(at + long);
        if at > last {
            (before, last) = (last, at);
        }
        packets.push(Packet { at, key: s.keyframe });
    }
    // Without durations, the last packet lasts as long as the one before it.
    let end = if end > last { end } else { last + (last - before).clamp(0.0, 1.0) };
    (!packets.is_empty()).then_some((Track { index, params, packets }, end))
}

impl Track {
    /// The packet to decode from for what is shown at `at`: the last key packet not after it, or
    /// the first one.
    pub fn key_before(&self, at: f64) -> usize {
        self.packets.iter().rposition(|p| p.key && p.at <= at + 1e-4).unwrap_or(0)
    }

    /// How long a picture stays, as most do.
    pub fn usual_gap(&self) -> f64 {
        let (first, last) = self.packets.iter().fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p.at), b.max(p.at)));
        if self.packets.len() < 2 { 0.04 } else { ((last - first) / (self.packets.len() - 1) as f64).clamp(0.001, 1.0) }
    }
}

/// Whether the file at `path` starts as a video does, of a kind played or not.
pub fn looks_like_a_video(path: &std::path::Path) -> bool {
    // A pipe or a device is not opened: that could wait for ever.
    if !std::fs::metadata(path).is_ok_and(|m| m.is_file()) {
        return false;
    }
    let mut head = Vec::new();
    let read = std::fs::File::open(path).and_then(|f| f.take(12).read_to_end(&mut head));
    read.is_ok() && !matches!(is_matroska(&head), Err(Problem::NotAVideo))
}
