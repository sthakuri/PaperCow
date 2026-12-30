//! Opening papers: from an identifier, a link, a title or an uploaded file.

use crate::{App, db, http, ids::{self, Ident}, model::{Work, squash}, notes, ocr, pdf, sources::{arxiv, openalex, plain, s2, zotero}};
use anyhow::{Result, anyhow, bail};
use regex::Regex;
use std::sync::LazyLock;

pub enum Found {
    Work(Box<Work>),
    /// A title search without one clear winner.
    Choices(Vec<Work>),
    Pdf(Vec<u8>),
}

pub enum Opened {
    Paper(i64, Vec<String>),
    Choices(Vec<Work>),
}

async fn from_doi(app: &App, doi: &str) -> Result<Option<Work>> {
    let first = openalex::by_doi(app, doi).await;
    if let Ok(Some(w)) = first { return Ok(Some(w)) }
    match s2::paper(app, &format!("DOI:{doi}")).await {
        Ok(Some(w)) => Ok(Some(w)),
        // Report the OpenAlex problem if both failed; it is the main source.
        Ok(None) => first,
        Err(e) => first.and(Err(e)),
    }
}

async fn from_arxiv(app: &App, id: &str) -> Result<Option<Work>> {
    let mut hit = openalex::by_doi(app, &format!("10.48550/arxiv.{id}")).await.ok().flatten();
    let mut problem = None;
    if hit.is_none() {
        match arxiv::entry(app, id).await {
            Ok(Some(e)) => {
                if !e.work.doi.starts_with("10.48550/") { hit = openalex::by_doi(app, &e.work.doi).await.ok().flatten() }
                if hit.is_none() {
                    hit = openalex::search(app, &e.work.title, 5).await.unwrap_or_default().into_iter().find(|w| squash(&w.title) == squash(&e.work.title));
                }
                hit = hit.or(Some(e.work));
            }
            Ok(None) => {}
            Err(e) => problem = Some(e),
        }
    }
    if hit.is_none() { hit = s2::paper(app, &format!("ARXIV:{id}")).await.ok().flatten() }
    match (hit, problem) {
        (Some(mut w), _) => { w.arxiv = id.to_string(); Ok(Some(w)) }
        (None, Some(e)) => Err(e),
        _ => Ok(None),
    }
}

pub async fn resolve(app: &App, input: &str) -> Result<Found> {
    let missing = |what: &str| anyhow!("No paper found for {what}. Check it, try the title, or upload the PDF.");
    let one = |w: Option<Work>, what: String| w.map(|w| Found::Work(Box::new(w))).ok_or_else(|| missing(&what));
    match ids::parse(input) {
        Ident::Doi(d) => one(from_doi(app, &d).await?, format!("DOI {d}")),
        Ident::Arxiv(a) => one(from_arxiv(app, &a).await?, format!("arXiv {a}")),
        Ident::OpenAlex(i) => one(openalex::by_id(app, &i).await?, i),
        Ident::Pmid(i) => one(openalex::by_pmid(app, &i).await?, format!("PubMed ID {i}")),
        Ident::S2(h) => {
            let w = s2::paper(app, &h).await?.ok_or_else(|| missing("that Semantic Scholar ID"))?;
            let better = if w.doi.is_empty() { None } else { openalex::by_doi(app, &w.doi).await.ok().flatten() };
            Ok(Found::Work(Box::new(better.map(|mut b| { b.s2_id = w.s2_id.clone(); b }).unwrap_or(w))))
        }
        Ident::Title(t) => {
            if t.len() < 4 { bail!("Type a DOI, an arXiv ID, a link, or the paper's title") }
            let mut hits = openalex::search(app, &t, 8).await?;
            let want = squash(&t);
            if let Some(i) = hits.iter().position(|w| squash(&w.title) == want) {
                let w = hits.swap_remove(i);
                return full(app, w).await.map(|w| Found::Work(Box::new(w)));
            }
            if hits.is_empty() { return Err(missing(&format!("“{t}”"))) }
            Ok(Found::Choices(hits))
        }
        Ident::Url(u) => page(app, &u).await,
    }
}

/// List results leave out the abstract and field comparison; fetch the full record.
async fn full(app: &App, w: Work) -> Result<Work> {
    if w.id.is_empty() { return Ok(w) }
    Ok(openalex::by_id(app, &w.id).await?.unwrap_or(w))
}

static META: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?is)<meta\b[^>]*>").unwrap());
static ATTR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?is)\b(name|property|content)\s*=\s*(?:"([^"]*)"|'([^']*)')"#).unwrap());

/// Publisher pages describe the paper in citation_* meta tags.
fn meta(html: &str, key: &str) -> Option<String> {
    META.find_iter(html).find_map(|m| {
        let (mut name, mut content) = (String::new(), String::new());
        for a in ATTR.captures_iter(m.as_str()) {
            let v = a.get(2).or(a.get(3)).map_or("", |x| x.as_str()).to_string();
            if a[1].eq_ignore_ascii_case("content") { content = v } else { name = v.to_lowercase() }
        }
        (name == key && !content.is_empty()).then(|| plain(&content))
    })
}

async fn page(app: &App, u: &str) -> Result<Found> {
    http::check_public(u)?;
    let mut resp = app.http.client.get(u).timeout(std::time::Duration::from_secs(60)).send().await.map_err(|_| anyhow!("Could not reach {}", http::host(u)))?;
    if !resp.status().is_success() {
        bail!("{} answered {}. Try the DOI, or download the PDF and upload it.", http::host(u), resp.status())
    }
    let mut b = vec![];
    while let Some(c) = resp.chunk().await? {
        b.extend_from_slice(&c);
        if b.len() > pdf::MAX_PDF { bail!("That file is larger than 100 MB") }
    }
    if pdf::is_pdf(&b) { return Ok(Found::Pdf(b)) }
    let html = String::from_utf8_lossy(&b);
    let tag = |k: &str| meta(&html, k);
    if let Some(a) = tag("citation_arxiv_id") { if let Some(w) = from_arxiv(app, &a).await? { return Ok(Found::Work(Box::new(w))) } }
    let doi = tag("citation_doi").or_else(|| tag("dc.identifier")).or_else(|| tag("prism.doi")).and_then(|d| ids::find_doi(&d));
    if let Some(w) = match doi { Some(d) => from_doi(app, &d).await?, None => None } { return Ok(Found::Work(Box::new(w))) }
    let pdf_url = tag("citation_pdf_url").and_then(|p| url::Url::parse(u).ok()?.join(&p).ok()).map(|x| x.to_string());
    if let Some(t) = tag("citation_title") {
        let hit = openalex::search(app, &t, 5).await.unwrap_or_default().into_iter().find(|w| squash(&w.title) == squash(&t));
        if let Some(w) = hit {
            let mut w = full(app, w).await?;
            if let Some(p) = pdf_url { w.pdf_urls.insert(0, p) }
            return Ok(Found::Work(Box::new(w)));
        }
    }
    if let Some(p) = pdf_url { return Ok(Found::Pdf(app.http.pdf(&p).await?)) }
    bail!("No paper details found on that page. Try the DOI or title, or upload the PDF.")
}

pub async fn open(app: &App, input: &str) -> Result<Opened> {
    match resolve(app, input).await? {
        Found::Choices(c) => Ok(Opened::Choices(c)),
        Found::Pdf(b) => upload(app, b, "").await.map(|(id, n)| Opened::Paper(id, n)),
        Found::Work(w) => add(app, *w).await.map(|(id, n)| Opened::Paper(id, n)),
    }
}

async fn add(app: &App, w: Work) -> Result<(i64, Vec<String>)> {
    let (id, old) = keep(app, &w)?;
    if old.is_some_and(|p| p.has_pdf) { return Ok((id, vec![])) }
    Ok((id, fetch_pdf(app, id, &w).await.err().map(|e| e.to_string()).into_iter().collect()))
}

/// The library's copy of a paper, added if it is new. Also returns the copy that was already there.
fn keep(app: &App, w: &Work) -> Result<(i64, Option<db::Paper>)> {
    let old = db::find(&app.db(), w)?;
    let id = match &old {
        Some(p) => p.id,
        None => db::insert(&app.db(), w, true)?,
    };
    Ok((id, old))
}

/// How one Zotero item went.
pub enum Brought { Paper(i64), Missing(String) }

/// Bring one Zotero item into the library. Its PDF in Zotero is preferred
/// to a free copy, since that is the one the user chose to keep.
pub async fn from_zotero(app: &App, group: &str, it: &zotero::Item) -> Result<Brought> {
    let mut found = None;
    let mut why = String::new();
    for t in &it.tries {
        match resolve(app, t).await {
            Ok(Found::Work(w)) => { found = Some(Ok(*w)); break }
            Ok(Found::Pdf(b)) => { found = Some(Err(b)); break }
            Ok(Found::Choices(_)) => why = "no record has exactly this title".into(),
            Err(e) => {
                // A spent allowance will fail every other item too.
                if e.to_string().contains("allowance") { return Err(e) }
                why = e.to_string();
            }
        }
    }
    match found {
        Some(Ok(w)) => {
            let (id, old) = keep(app, &w)?;
            if !old.as_ref().is_some_and(|p| p.has_pdf) {
                match zotero::pdf_of(app, group, it).await {
                    Some((b, _)) => { let _ = attach(app, id, b).await; }
                    None => { let _ = fetch_pdf(app, id, &w).await; }
                }
            }
            Ok(Brought::Paper(id))
        }
        Some(Err(b)) => upload(app, b, "").await.map(|(id, _)| Brought::Paper(id)),
        // Nothing to look it up by, but the PDF itself can be read and matched.
        None => match zotero::pdf_of(app, group, it).await {
            Some((b, name)) => upload(app, b, &name).await.map(|(id, _)| Brought::Paper(id)),
            None if why.is_empty() => Ok(Brought::Missing("it has no DOI, link, title or PDF".into())),
            None => Ok(Brought::Missing(why)),
        },
    }
}

/// Try each free copy in turn.
pub async fn fetch_pdf(app: &App, id: i64, w: &Work) -> Result<()> {
    let mut urls = w.pdf_urls.clone();
    if !w.arxiv.is_empty() {
        urls.retain(|u| ids::arxiv_from_url(u).is_none());
        urls.insert(0, format!("{}/pdf/{}", app.eps.arxiv_web, w.arxiv));
    }
    let mut why = vec![];
    for u in urls.iter().take(5) {
        match app.http.pdf(u).await {
            Ok(b) => return attach(app, id, b).await,
            Err(e) => why.push(e.to_string()),
        }
    }
    if why.is_empty() { bail!("No free PDF is listed for this paper. If you have the file, add it here.") }
    bail!("The PDF could not be downloaded ({}). Get it from the publisher's page and add it here.", why.join("; "))
}

/// Save the file and its text. A PDF without readable text is still viewable.
pub async fn attach(app: &App, id: i64, bytes: Vec<u8>) -> Result<()> {
    if !pdf::is_pdf(&bytes) { bail!("That file is not a PDF") }
    std::fs::write(app.pdf_path(id), &bytes)?;
    let pages = pdf::extract(bytes).await.unwrap_or_default();
    let mut c = app.db();
    ocr::forget(&c, id)?; // read from the old file
    db::set_text(&mut c, id, &pages)?;
    notes::relocate(&c, id, &pages)
}

pub async fn upload(app: &App, bytes: Vec<u8>, filename: &str) -> Result<(i64, Vec<String>)> {
    if !pdf::is_pdf(&bytes) { bail!("That file is not a PDF") }
    let pages = pdf::extract(bytes.clone()).await.unwrap_or_default();
    let hit = identify(app, &pages).await;
    let (w, matched, note) = match hit {
        Ok(Some(w)) => (w, true, None),
        other => {
            let title = title_lines(&pages).into_iter().next().filter(|t| t.len() > 8)
                .unwrap_or_else(|| filename.trim_end_matches(".pdf").replace(['_', '-'], " "));
            let why = match other {
                Err(e) => format!("{e} The PDF is open, but its citations and authors are missing until you match it."),
                _ => "This PDF could not be matched to a published record. Use “Match to a record” and give its DOI or title.".into(),
            };
            (Work { title, ..Default::default() }, false, Some(why))
        }
    };
    let id = match if matched { db::find(&app.db(), &w)? } else { None } {
        Some(p) => p.id,
        None => db::insert(&app.db(), &w, matched)?,
    };
    attach(app, id, bytes).await?;
    Ok((id, note.into_iter().collect()))
}

/// Likely title lines from the top of page one.
fn title_lines(pages: &[String]) -> Vec<String> {
    let skip = Regex::new(r"(?i)^(arxiv:|proceedings|published|preprint|vol\.|https?:|doi|©|copyright|journal of|ieee|acm |under review|\d+$|research article|open access)").unwrap();
    let lines: Vec<&str> = pages.first().map(|p| p.lines().map(str::trim).filter(|l| l.len() > 3 && !skip.is_match(l)).take(4).collect()).unwrap_or_default();
    let mut out = vec![];
    if lines.len() > 1 { out.push(lines[..2].join(" ")) }
    if let Some(l) = lines.first() { out.push(l.to_string()) }
    if lines.len() > 2 { out.push(lines[1..3].join(" ")) }
    out
}

/// Work out which paper a PDF is. A match only counts when the record's
/// title is actually printed on the first page.
async fn identify(app: &App, pages: &[String]) -> Result<Option<Work>> {
    let Some(first) = pages.first().filter(|p| p.trim().len() > 40) else { return Ok(None) };
    let flat = squash(first);
    let fits = |w: &Work| { let t = squash(&w.title); t.len() > 10 && flat.contains(&t) };
    let mut problem = None;
    let mut note = |r: Result<Option<Work>>| match r { Ok(w) => w, Err(e) => { problem = Some(e); None } };
    if let Some(a) = ids::find_arxiv_stamp(first) {
        if let Some(w) = note(from_arxiv(app, &a).await).filter(&fits) { return Ok(Some(w)) }
    }
    if let Some(d) = ids::find_doi(first) {
        if let Some(w) = note(from_doi(app, &d).await).filter(&fits) { return Ok(Some(w)) }
    }
    for t in title_lines(pages) {
        let found = note(openalex::search(app, &t, 5).await.map(|v| v.into_iter().find(&fits)));
        if let Some(w) = found { return full(app, w).await.map(Some) }
    }
    match problem { Some(e) => Err(e), None => Ok(None) }
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_meta_tags_in_any_order() {
        let h = r#"<META content='10.1/x' name="citation_doi"><meta name="citation_title" content="A &amp; B">"#;
        assert_eq!(super::meta(h, "citation_doi").as_deref(), Some("10.1/x"));
        assert_eq!(super::meta(h, "citation_title").as_deref(), Some("A & B"));
    }
}
