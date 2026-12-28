//! What a file is, by its first bytes: its name is not to be trusted.

use crate::Problem;

/// Whether a video that starts with `head` is in a Matroska file (WebM is one), or in an MP4 one;
/// else what it is.
pub fn is_matroska(head: &[u8]) -> Result<bool, Problem> {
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

/// Whether a file that starts with `head` (12 bytes are enough) is a video, of a kind played here or
/// not.
pub fn is_video(head: &[u8]) -> bool {
    !matches!(is_matroska(head), Err(Problem::NotAVideo))
}
