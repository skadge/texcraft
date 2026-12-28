//! PDFs with videos made by hand, as the objects [`super::sample::pdf`] writes. The app's tests use
//! them too.

/// The objects of a PDF with one page per item of `annots`: 320 × 180 points, with these annotations on it. Page
/// `i` is an overlay of slide `slides[i]`, by its label. `file` is inside the PDF as object 3, for
/// annotations to refer to.
pub fn media_objects(annots: &[&[String]], slides: &[usize], file: &[u8]) -> Vec<String> {
    let kids: Vec<String> = (0..annots.len()).map(|i| format!("{} 0 R", 4 + i)).collect();
    let labels: Vec<String> = slides.iter().enumerate().map(|(i, s)| format!("{i} << /P ({s}) >>")).collect();
    let hex: String = file.iter().map(|b| format!("{b:02x}")).collect();
    let mut objects = vec![
        format!("<< /Type /Catalog /Pages 2 0 R /PageLabels << /Nums [{}] >> >>", labels.join(" ")),
        format!("<< /Type /Pages /Kids [{}] /Count {} /MediaBox [0 0 320 180] >>", kids.join(" "), kids.len()),
        format!("<< /Type /EmbeddedFile /Filter /ASCIIHexDecode /Length {} >>\nstream\n{hex}>\nendstream", hex.len() + 2),
    ];
    objects.extend(annots.iter().map(|a| format!("<< /Type /Page /Parent 2 0 R /Annots [{}] >>", a.join(" "))));
    objects
}

/// A Movie annotation as beamer's `\movie` writes it, on the page from (40, 40) to (200, 160)
/// points from its bottom left, and the one that plays it when the page opens if `autostart`.
/// `how` is what its activation dictionary holds.
pub fn movie(file: &str, how: &str, autostart: bool) -> String {
    let played = "<< /Type /Annot /Subtype /Widget /FT /Btn /Rect [0 0 0 0] /AA << /PO << /S /Movie /Operation /Play /T (it) >> >> >>";
    format!(
        "<< /Type /Annot /Subtype /Movie /Rect [40 40 200 160] /T (it) /Movie << /F ({file}) >> /A << {how} >> >> {}",
        if autostart { played } else { "" }
    )
}

/// A link that launches `file`, at the same place.
pub fn launch(file: &str) -> String {
    format!("<< /Type /Annot /Subtype /Link /Rect [40 40 200 160] /A << /S /Launch /F ({file}) >> >>")
}

/// A RichMedia annotation as `\includemedia` writes it, at the same place, with the file inside the
/// PDF as `clip.mp4`, the player's variables `asked`, active from when the page opens.
pub fn rich_media(asked: &str) -> String {
    format!(
        "<< /Type /Annot /Subtype /RichMedia /Rect [40 40 200 160] /RichMediaSettings << /Activation << /Condition /PO >> >> /RichMediaContent << /Assets << /Names [(clip.mp4) << /Type /Filespec /F (clip.mp4) /EF << /F 3 0 R >> >>] >> /Configurations [<< /Instances [<< /Params << /FlashVars ({asked}) >> >>] >>] >> >>"
    )
}
