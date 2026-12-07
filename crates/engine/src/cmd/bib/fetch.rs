//! Add from DOI or arXiv (docs/design/bibliography-view.md, #98): identifiers read from what the
//! user typed or pasted, and each reference asked of the service that has it. Only the identifier
//! is sent, to that service: doi.org for a DOI (the reference as BibTeX, from the registry of the
//! DOI), Crossref's metadata when the registry gives no BibTeX, arXiv's API for a preprint.

use serde_json::Value;
use texcraft_forge::{Request, Transport};
use texcraft_latex::bib::syntax::{self, PieceKind};

/// The largest answer read.
const MAX_ANSWER: u64 = 1024 * 1024;

/// A reference's identifier.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Id {
    /// A DOI (`10.1145/359545.359563`), as given.
    Doi(String),
    /// An arXiv identifier without its version (`2101.00001`, `hep-th/9901001`), and the version
    /// given, if any.
    Arxiv(String, Option<String>),
}

impl Id {
    /// Reads a DOI, an arXiv identifier, or a link to either.
    pub fn parse(s: &str) -> Option<Id> {
        let s = s.trim().trim_end_matches(['.', ',', ';']);
        let lower = s.to_ascii_lowercase();
        let after = |prefixes: &[&str]| prefixes.iter().find(|p| lower.starts_with(*p)).map(|p| &s[p.len()..]);
        let doi =
            after(&["https://doi.org/", "http://doi.org/", "https://dx.doi.org/", "http://dx.doi.org/", "https://www.doi.org/", "doi.org/", "doi:"])
                .map(percent_decode)
                .unwrap_or_else(|| s.to_owned());
        if doi.starts_with("10.") && doi.contains('/') && !doi.contains(char::is_whitespace) {
            return Some(Id::Doi(doi));
        }
        let arxiv = after(&[
            "https://arxiv.org/abs/",
            "http://arxiv.org/abs/",
            "https://arxiv.org/pdf/",
            "http://arxiv.org/pdf/",
            "https://www.arxiv.org/abs/",
            "arxiv.org/abs/",
            "arxiv:",
        ])
        .unwrap_or(s);
        let arxiv = arxiv.trim_end_matches(".pdf").trim_end_matches('/');
        let (base, version) = match arxiv.rfind('v') {
            Some(i) if i > 0 && arxiv[i + 1..].parse::<u32>().is_ok() && arxiv.as_bytes()[i - 1].is_ascii_digit() => {
                (&arxiv[..i], Some(arxiv[i..].to_owned()))
            }
            _ => (arxiv, None),
        };
        arxiv_id(base).then(|| Id::Arxiv(base.to_owned(), version))
    }

    /// How it is written back to the user.
    pub fn text(&self) -> String {
        match self {
            Id::Doi(d) => d.clone(),
            Id::Arxiv(a, v) => format!("arXiv:{a}{}", v.as_deref().unwrap_or_default()),
        }
    }
}

/// `2101.00001` (four digits, a dot, four or five) or `hep-th/9901001` (an archive, a slash, seven
/// digits).
fn arxiv_id(s: &str) -> bool {
    let digits = |t: &str, n: std::ops::RangeInclusive<usize>| n.contains(&t.len()) && t.bytes().all(|b| b.is_ascii_digit());
    if let Some((a, b)) = s.split_once('.')
        && !s.contains('/')
    {
        return digits(a, 4..=4) && digits(b, 4..=5);
    }
    match s.split_once('/') {
        Some((archive, number)) => {
            let archive = archive.split_once('.').map_or(archive, |(a, _)| a);
            !archive.is_empty() && archive.bytes().all(|b| b.is_ascii_lowercase() || b == b'-') && digits(number, 7..=7)
        }
        None => false,
    }
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let Some(b) = s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            out.push(b);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A DOI in a URL's path: everything but letters, digits, `-._~/` encoded.
fn percent_encode(s: &str) -> String {
    s.bytes()
        .map(
            |b| {
                if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~' | b'/') { (b as char).to_string() } else { format!("%{b:02X}") }
            },
        )
        .collect()
}

/// The identifiers of text, one or more a line (separated by spaces or commas), and the words that
/// are none.
pub fn ids(text: &str) -> (Vec<Id>, Vec<String>) {
    let (mut found, mut not) = (Vec::new(), Vec::new());
    for word in text.split(|c: char| c.is_whitespace() || c == ',').filter(|w| !w.is_empty()) {
        match Id::parse(word) {
            Some(id) if !found.contains(&id) => found.push(id),
            Some(_) => {}
            None => not.push(word.to_owned()),
        }
    }
    (found, not)
}

/// A reference as fetched: its type and fields, values as written in a `.bib` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fetched {
    pub ty: String,
    pub fields: Vec<(String, String)>,
}

impl Fetched {
    pub fn field(&self, name: &str) -> Option<&str> {
        self.fields.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }

    /// Its fields in the usual order (names, title, where, when, then the rest as they came),
    /// the empty ones left out.
    fn ordered(mut self) -> Self {
        const ORDER: [&str; 16] = [
            "author",
            "editor",
            "title",
            "journal",
            "booktitle",
            "school",
            "institution",
            "year",
            "month",
            "volume",
            "number",
            "pages",
            "publisher",
            "doi",
            "eprint",
            "url",
        ];
        self.fields.retain(|(_, v)| !v.trim().is_empty());
        self.fields.sort_by_key(|(k, _)| ORDER.iter().position(|o| o == k).unwrap_or(ORDER.len()));
        self
    }
}

/// Fetches the reference `id` names.
pub async fn fetch(t: &dyn Transport, id: &Id) -> Result<Fetched, String> {
    match id {
        Id::Doi(doi) => fetch_doi(t, doi).await,
        Id::Arxiv(a, v) => fetch_arxiv(t, a, v.as_deref()).await,
    }
}

fn get(url: String, accept: &str) -> Request {
    Request { method: "GET", url, headers: vec![("Accept".to_owned(), accept.to_owned())], body: None, max_body: MAX_ANSWER }
}

/// Why the service could not be reached, in words: in the browser, also that the service may not
/// let pages ask it.
fn unreachable(service: &str, e: &str) -> String {
    let browser = if cfg!(target_arch = "wasm32") { " In the browser, it may not allow pages to ask it; the desktop app can." } else { "" };
    format!("{service} could not be reached ({e}).{browser}")
}

async fn fetch_doi(t: &dyn Transport, doi: &str) -> Result<Fetched, String> {
    let path = percent_encode(doi);
    let r = t.send(get(format!("https://doi.org/{path}"), "application/x-bibtex; charset=utf-8")).await.map_err(|e| unreachable("doi.org", &e))?;
    if r.status == 404 {
        return Err(format!("No reference has the DOI {doi}."));
    }
    if (200..300).contains(&r.status)
        && !r.too_large
        && let Some(f) = from_bibtex(&String::from_utf8_lossy(&r.body))
    {
        return Ok(with_doi(f, doi));
    }
    // A registry that gives no BibTeX: Crossref's metadata.
    let r = t.send(get(format!("https://api.crossref.org/works/{path}"), "application/json")).await.map_err(|e| unreachable("Crossref", &e))?;
    match r.status {
        200..=299 if !r.too_large => {
            let v: Value = serde_json::from_slice(&r.body).map_err(|_| "Crossref's answer could not be read.".to_owned())?;
            from_crossref(&v["message"]).map(|f| with_doi(f, doi)).ok_or_else(|| "Crossref's answer has no title.".to_owned())
        }
        404 => Err(format!("No BibTeX could be found for the DOI {doi}.")),
        s => Err(format!("doi.org and Crossref did not give the reference (status {s}).")),
    }
}

/// The DOI as given, whatever the answer had.
fn with_doi(mut f: Fetched, doi: &str) -> Fetched {
    f.fields.retain(|(k, _)| k != "doi");
    f.fields.push(("doi".to_owned(), doi.to_owned()));
    f.ordered()
}

async fn fetch_arxiv(t: &dyn Transport, id: &str, version: Option<&str>) -> Result<Fetched, String> {
    let url = format!("https://export.arxiv.org/api/query?id_list={}{}", percent_encode(id), version.unwrap_or_default());
    let r = t.send(get(url, "application/atom+xml")).await.map_err(|e| unreachable("arXiv", &e))?;
    if !(200..300).contains(&r.status) || r.too_large {
        return Err(format!("arXiv did not give the preprint (status {}).", r.status));
    }
    from_arxiv(&String::from_utf8_lossy(&r.body), id)
}

/// Month macros as numbers, which every style reads.
fn month(m: &str) -> Option<&'static str> {
    const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
    const NUMBERS: [&str; 12] = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12"];
    MONTHS.iter().position(|x| m.eq_ignore_ascii_case(x)).map(|i| NUMBERS[i])
}

/// The first entry of BibTeX text: names in lower case, values as written.
pub fn from_bibtex(text: &str) -> Option<Fetched> {
    let file = syntax::parse(text);
    let entry = file.entries().find(|e| e.error.is_none())?;
    let fields = entry
        .fields
        .iter()
        .map(|f| {
            let value = match f.value.pieces.as_slice() {
                [p] if matches!(p.kind, PieceKind::Braced | PieceKind::Quoted) => p.content.text(text).to_owned(),
                [p] if p.kind == PieceKind::Macro => month(p.content.text(text)).map_or_else(|| f.value.text.clone(), str::to_owned),
                _ => f.value.text.clone(),
            };
            (f.name_lower.clone(), value.split_whitespace().collect::<Vec<_>>().join(" "))
        })
        .collect();
    Some(Fetched { ty: entry.ty_lower.clone(), fields })
}

/// Text from a service as a value: tags dropped (but in `math`, an arXiv text whose `<` is
/// mathematics), white space collapsed, the `&`, `%`, `#`, `_` and `$` LaTeX reads specially
/// escaped (in `math`, `$…$` kept as mathematics), braces kept only when they pair.
fn latex_value(s: &str, math: bool) -> String {
    let mut plain = String::new();
    let mut tag = false;
    for c in s.chars() {
        match c {
            '<' if !math => tag = true,
            '>' if tag => tag = false,
            _ if tag => {}
            _ => plain.push(c),
        }
    }
    let plain = plain.split_whitespace().collect::<Vec<_>>().join(" ");
    let plain = plain.replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'");
    let mut depth = 0i32;
    let balanced = plain.chars().all(|c| {
        depth += match c {
            '{' => 1,
            '}' => -1,
            _ => 0,
        };
        depth >= 0
    }) && depth == 0;
    let mut out = String::new();
    let mut prev = ' ';
    // Inside `$…$` (an arXiv title's mathematics), nothing is escaped.
    let mut inside = false;
    for c in plain.chars() {
        match c {
            '$' if prev != '\\' && math => {
                inside = !inside;
                out.push(c);
            }
            '&' | '%' | '#' | '_' | '$' if prev != '\\' && !inside => {
                out.push('\\');
                out.push(c);
            }
            '{' | '}' if !balanced => {}
            _ => out.push(c),
        }
        prev = c;
    }
    out
}

/// Names as a BibTeX list.
fn names(list: &[String]) -> String {
    list.iter().map(|n| latex_value(n, false)).filter(|n| !n.is_empty()).collect::<Vec<_>>().join(" and ")
}

/// A reference from Crossref's metadata of a work (`message`).
pub fn from_crossref(m: &Value) -> Option<Fetched> {
    let first =
        |k: &str| m[k].as_array().and_then(|a| a.first()).and_then(Value::as_str).map(str::to_owned).or_else(|| m[k].as_str().map(str::to_owned));
    let title = first("title").filter(|t| !t.trim().is_empty())?;
    let kind = m["type"].as_str().unwrap_or_default();
    let ty = match kind {
        "journal-article" => "article",
        "proceedings-article" => "inproceedings",
        "book-chapter" | "book-section" | "book-part" => "incollection",
        "book" | "monograph" | "edited-book" | "reference-book" => "book",
        "dissertation" => "phdthesis",
        "report" => "techreport",
        _ => "misc",
    };
    let people = |k: &str| -> Vec<String> {
        m[k].as_array()
            .into_iter()
            .flatten()
            .filter_map(|p| match (p["family"].as_str(), p["given"].as_str(), p["name"].as_str()) {
                (Some(f), Some(g), _) => Some(format!("{f}, {g}")),
                (Some(f), None, _) => Some(f.to_owned()),
                (None, _, Some(n)) => Some(format!("{{{n}}}")),
                _ => None,
            })
            .collect()
    };
    let date =
        ["published-print", "published-online", "issued", "created"].iter().find_map(|k| m[*k]["date-parts"][0].as_array().filter(|d| !d.is_empty()));
    let part = |i: usize| date.and_then(|d| d.get(i)).and_then(Value::as_u64).map(|n| n.to_string());
    let mut fields = vec![
        ("author".to_owned(), names(&people("author"))),
        ("editor".to_owned(), names(&people("editor"))),
        ("title".to_owned(), latex_value(&title, false)),
    ];
    if let Some(venue) = first("container-title") {
        let name = match ty {
            "article" => "journal",
            "misc" | "techreport" | "phdthesis" => "howpublished",
            _ => "booktitle",
        };
        fields.push((name.to_owned(), latex_value(&venue, false)));
    }
    fields.push(("year".to_owned(), part(0).unwrap_or_default()));
    fields.push(("month".to_owned(), part(1).unwrap_or_default()));
    for (from, to) in [("volume", "volume"), ("issue", "number"), ("publisher", "publisher")] {
        fields.push((to.to_owned(), m[from].as_str().map(|v| latex_value(v, false)).unwrap_or_default()));
    }
    fields.push(("pages".to_owned(), m["page"].as_str().map(|p| latex_value(&p.replace('-', "--"), false)).unwrap_or_default()));
    Some(Fetched { ty: ty.to_owned(), fields }.ordered())
}

/// A preprint from arXiv's answer (Atom): an `@misc` with its `eprint`, `archiveprefix` and
/// `primaryclass`, the published version's `doi` and `journal` when arXiv lists them.
pub fn from_arxiv(xml: &str, id: &str) -> Result<Fetched, String> {
    let doc = roxmltree::Document::parse(xml).map_err(|_| "arXiv's answer could not be read.".to_owned())?;
    let missing = || format!("arXiv has no preprint {id}.");
    let entry = doc.descendants().find(|n| n.has_tag_name("entry")).ok_or_else(missing)?;
    let child = |name: &str| entry.children().find(|n| n.tag_name().name() == name);
    let text = |name: &str| child(name).and_then(|n| n.text()).map(str::to_owned).unwrap_or_default();
    if text("id").contains("api/errors") || text("title").trim().is_empty() {
        return Err(missing());
    }
    let authors: Vec<String> = entry
        .children()
        .filter(|n| n.tag_name().name() == "author")
        .filter_map(|a| a.children().find(|n| n.tag_name().name() == "name").and_then(|n| n.text()).map(str::to_owned))
        .collect();
    let year: String = text("published").chars().take(4).collect();
    let class = child("primary_category").and_then(|n| n.attribute("term")).unwrap_or_default().to_owned();
    let fields = vec![
        ("author".to_owned(), names(&authors)),
        ("title".to_owned(), latex_value(&text("title"), true)),
        ("journal".to_owned(), latex_value(&text("journal_ref"), false)),
        ("year".to_owned(), year),
        ("doi".to_owned(), text("doi").trim().to_owned()),
        ("eprint".to_owned(), id.to_owned()),
        ("archiveprefix".to_owned(), "arXiv".to_owned()),
        ("primaryclass".to_owned(), class),
        ("url".to_owned(), format!("https://arxiv.org/abs/{id}")),
        ("abstract".to_owned(), latex_value(&text("summary"), true)),
    ];
    Ok(Fetched { ty: "misc".to_owned(), fields }.ordered())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifiers_are_read_from_links_and_prefixes() {
        let doi = Some(Id::Doi("10.1145/359545.359563".to_owned()));
        for s in
            ["10.1145/359545.359563", "https://doi.org/10.1145/359545.359563", "doi:10.1145/359545.359563", "https://doi.org/10.1145%2F359545.359563"]
        {
            assert_eq!(Id::parse(s), doi, "{s}");
        }
        let new = Some(Id::Arxiv("2101.00001".to_owned(), None));
        for s in ["2101.00001", "arXiv:2101.00001", "https://arxiv.org/abs/2101.00001", "https://arxiv.org/pdf/2101.00001.pdf"] {
            assert_eq!(Id::parse(s), new, "{s}");
        }
        assert_eq!(Id::parse("https://arxiv.org/abs/2101.00001v3"), Some(Id::Arxiv("2101.00001".to_owned(), Some("v3".to_owned()))));
        assert_eq!(Id::parse("hep-th/9901001v1"), Some(Id::Arxiv("hep-th/9901001".to_owned(), Some("v1".to_owned()))));
        assert_eq!(Id::parse("math.GT/0309136"), Some(Id::Arxiv("math.GT/0309136".to_owned(), None)));
        for s in ["knuth1984", "1978", "10.1145", "2101.001", "https://example.org/10.1/x"] {
            assert_eq!(Id::parse(s), None, "{s}");
        }
        let (found, not) = ids("10.1/a, 2101.00001\nnope 10.1/a");
        assert_eq!((found.len(), not), (2, vec!["nope".to_owned()]));
    }

    #[test]
    fn a_registry_s_bibtex_becomes_fields_as_written() {
        let f = from_bibtex("@article{Lamport_1978, title={Time, Clocks}, volume={21}, DOI={10.1145/359545.359563}, author={Lamport, Leslie}, year={1978}, month=jul, pages={558–565} }")
            .unwrap_or_else(|| panic!("no entry"));
        let f = with_doi(f, "10.1145/359545.359563");
        assert_eq!(f.ty, "article");
        assert_eq!(f.fields[0], ("author".to_owned(), "Lamport, Leslie".to_owned()), "names first");
        assert_eq!(f.field("month"), Some("7"));
        assert_eq!(f.fields.iter().filter(|(k, _)| k == "doi").count(), 1);
    }

    #[test]
    fn crossref_s_metadata_and_arxiv_s_answer_become_references() {
        let m = serde_json::json!({"type": "journal-article", "title": ["Q&A on <i>50%</i> of {x"], "author": [{"family": "Holt", "given": "Douglas B."}, {"name": "The Group"}],
            "container-title": ["Harvard Business Review"], "issued": {"date-parts": [[2004, 9]]}, "page": "68-75"});
        let f = from_crossref(&m).unwrap_or_else(|| panic!("no reference"));
        assert_eq!(f.field("title"), Some("Q\\&A on 50\\% of x"));
        assert_eq!(f.field("author"), Some("Holt, Douglas B. and {The Group}"));
        assert_eq!((f.field("journal"), f.field("year"), f.field("pages")), (Some("Harvard Business Review"), Some("2004"), Some("68--75")));
        let xml = r#"<feed xmlns="http://www.w3.org/2005/Atom" xmlns:arxiv="http://arxiv.org/schemas/atom"><entry><id>http://arxiv.org/abs/2101.00001v1</id>
            <published>2021-01-01T00:00:00Z</published><title>On $x_1$ and
              y_2</title><summary>An abstract.</summary><author><name>Ada Lovelace</name></author><author><name>Alan Turing</name></author>
            <arxiv:doi>10.1/x</arxiv:doi><arxiv:primary_category term="cs.LG"/></entry></feed>"#;
        let f = from_arxiv(xml, "2101.00001").unwrap_or_else(|e| panic!("{e}"));
        assert_eq!((f.ty.as_str(), f.field("author"), f.field("title")), ("misc", Some("Ada Lovelace and Alan Turing"), Some("On $x_1$ and y\\_2")));
        assert_eq!(
            (f.field("eprint"), f.field("primaryclass"), f.field("doi"), f.field("year")),
            (Some("2101.00001"), Some("cs.LG"), Some("10.1/x"), Some("2021"))
        );
        assert!(from_arxiv(r#"<feed xmlns="http://www.w3.org/2005/Atom"></feed>"#, "2101.99999").is_err());
    }
}
