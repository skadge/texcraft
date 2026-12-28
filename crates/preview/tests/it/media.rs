//! The videos of a page, in the three ways a document places them.

use std::sync::Arc;

use texcraft_preview::{Document, Media, MediaFile, MediaOptions, Placed};

use crate::media_sample::{launch, media_objects, movie, rich_media};
use crate::sample::pdf;

/// The only video of a page with `annot`, and its document.
fn one(annot: String) -> Result<(Document, Media), texcraft_preview::Error> {
    let doc = Document::open(Arc::new(pdf(&media_objects(&[&[annot]], &[1], b"the file"))))?;
    let mut media = doc.media(0);
    assert_eq!(media.len(), 1, "{media:?}");
    let it = media.remove(0);
    // The annotations' place, from the top of a page 180 points high.
    assert_eq!(it.rect, [40.0, 20.0, 200.0, 140.0]);
    Ok((doc, it))
}

#[test]
fn a_movie_has_the_options_of_its_activation() {
    let (_, it) = one(movie("clips/a.mp4", "/Start [256 128] /Duration [384 128] /Mode /Repeat", true)).unwrap();
    assert_eq!((it.placed, it.name.as_str()), (Placed::Movie, "a.mp4"));
    assert_eq!(it.file, MediaFile::Path("clips/a.mp4".to_owned()));
    assert_eq!(it.options, MediaOptions { autostart: true, repeat: true, start: Some(2.0), stop: Some(5.0), ..MediaOptions::default() });
    let (_, silent) = one(movie("a.mp4", "/Volume 0", false)).unwrap();
    assert_eq!(silent.options, MediaOptions { muted: true, ..MediaOptions::default() });
}

#[test]
fn a_launch_link_has_the_options_after_its_question_mark() {
    let (_, it) = one(launch("run:a b.mp4?autostart&loop&noprogress&start=1.5&stop=4")).unwrap();
    assert_eq!((it.placed, &it.file), (Placed::Launch, &MediaFile::Path("a b.mp4".to_owned())));
    assert_eq!(
        it.options,
        MediaOptions { autostart: true, repeat: true, no_progress: true, start: Some(1.5), stop: Some(4.0), ..MediaOptions::default() }
    );
    assert!(one(launch("run:a.mp4?start=22&autostart&noaudio")).unwrap().1.options.muted, "asked to be silent");
    assert_eq!(one(launch("https://example.com/a.mp4")).unwrap().1.file, MediaFile::Web("https://example.com/a.mp4".to_owned()));
}

#[test]
fn a_video_inside_the_pdf_is_taken_out_of_it() {
    let (doc, it) = one(rich_media("source=clip.mp4&autoPlay=true&loop=true&volume=0")).unwrap();
    assert_eq!(it.options, MediaOptions { autostart: true, repeat: true, muted: true, ..MediaOptions::default() });
    let MediaFile::Embedded(file) = it.file else { panic!("{it:?}") };
    assert_eq!(doc.embedded(file).as_deref(), Some(b"the file".as_slice()));
    // Named, but not there.
    assert_eq!(one(rich_media("source=other.mp4")).unwrap().1.file, MediaFile::NotEmbedded("other.mp4".to_owned()));
}
