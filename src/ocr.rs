//! Text recognition for scanned pages. The reading itself happens in the page
//! (Tesseract, running in the window); here its words are kept, with their
//! places, and become the paper's text like any other.

use crate::{App, db};
use anyhow::{Result, anyhow, bail};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Languages that can be read. English comes with the program; the others are fetched when first used.
pub const LANGUAGES: [(&str, &str); 11] = [("eng", "English"), ("lat", "Latin"), ("nld", "Dutch"), ("fra", "French"), ("deu", "German"), ("ita", "Italian"),
    ("pol", "Polish"), ("por", "Portuguese"), ("rus", "Russian"), ("spa", "Spanish"), ("swe", "Swedish")];

/// A word, its left and right edge, and its baseline. All places are fractions of the page's width and height.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Word(pub String, pub f64, pub f64, pub f64);

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Line {
    /// Height of the letters, as a fraction of the page's height.
    pub h: f64,
    pub words: Vec<Word>,
}

#[derive(Deserialize)]
pub struct Page {
    pub page: usize,
    /// Pages in the PDF.
    pub total: usize,
    pub lang: String,
    pub confidence: f64,
    pub lines: Vec<Line>,
}

/// Fewer letters than this on a page means it has no text of its own, at most a stamp or page number.
const BLANK: usize = 25;

fn known(lang: &str) -> bool { LANGUAGES.iter().any(|l| l.0 == lang) }

/// Keep one page's words and add them to the paper's text.
pub fn save(c: &mut Connection, id: i64, p: &Page) -> Result<()> {
    let paper = db::get(c, id)?;
    if !paper.has_pdf { bail!("This paper has no PDF") }
    if p.page == 0 || p.page > p.total || p.total > 10_000 { bail!("There is no such page") }
    if !known(&p.lang) { bail!("Unknown language") }
    let fits = |x: f64| x.is_finite() && (-0.5..=1.5).contains(&x);
    if p.lines.len() > 5_000 || !p.lines.iter().all(|l| fits(l.h) && l.words.iter().all(|w| w.0.len() < 1_000 && fits(w.1) && fits(w.2) && fits(w.3))) { bail!("That is not a page's text") }
    let mut pages = paper.pages;
    pages.resize(p.total.max(pages.len()), String::new());
    pages[p.page - 1] = p.lines.iter().map(|l| l.words.iter().map(|w| w.0.trim()).collect::<Vec<_>>().join(" ") + "\n").collect();
    db::set_text(c, id, &pages)?;
    c.execute("INSERT OR REPLACE INTO ocr(paper_id,page,lang,confidence,lines) VALUES(?1,?2,?3,?4,?5)",
        params![id, p.page as i64, p.lang, p.confidence, serde_json::to_string(&p.lines)?])?;
    Ok(())
}

/// For when the paper gets another PDF.
pub fn forget(c: &Connection, id: i64) -> Result<()> {
    c.execute("DELETE FROM ocr WHERE paper_id=?1", [id])?;
    Ok(())
}

/// Every recognised page's words: {"3": [lines]}.
pub fn layout(c: &Connection, id: i64) -> Result<Value> {
    let mut s = c.prepare("SELECT page,lines FROM ocr WHERE paper_id=?1")?;
    let rows = s.query_map([id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(Value::Object(rows.into_iter().map(|(p, l)| (p.to_string(), serde_json::from_str(&l).unwrap_or_default())).collect()))
}

/// Which pages have no text, and which were recognised.
pub fn state(c: &Connection, p: &db::Paper) -> Result<Value> {
    let mut s = c.prepare("SELECT page,lang,confidence,lines='[]' FROM ocr WHERE paper_id=?1 ORDER BY page")?;
    let rows = s.query_map([p.id], |r| Ok((r.get::<_, i64>(0)? as usize, r.get::<_, String>(1)?, r.get::<_, f64>(2)?, r.get::<_, bool>(3)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
    let read: Vec<usize> = rows.iter().map(|r| r.0).collect();
    let blank: Vec<usize> = p.pages.iter().enumerate().filter(|(i, t)| !read.contains(&(i + 1)) && t.chars().filter(|c| c.is_alphanumeric()).count() < BLANK).map(|(i, _)| i + 1).collect();
    let sure: Vec<f64> = rows.iter().filter(|r| !r.3).map(|r| r.2).collect();
    Ok(json!({"pages": p.pages.len(), "blank": blank, "read": read, "lang": rows.last().map(|r| &r.1),
        "confidence": if sure.is_empty() { None } else { Some((sure.iter().sum::<f64>() / sure.len() as f64).round()) }}))
}

/// The data for a language other than English: from the library's folder, or fetched into it.
pub async fn language(app: &App, lang: &str) -> Result<Vec<u8>> {
    if !known(lang) { bail!("Unknown language") }
    let dir = app.dir.join("ocr");
    let path = dir.join(format!("{lang}.traineddata.gz"));
    if let Ok(b) = tokio::fs::read(&path).await { return Ok(b) }
    let url = format!("{}/{lang}/4.0.0_best_int/{lang}.traineddata.gz", app.eps.ocr_data);
    let gone = || anyhow!("The language data could not be downloaded. Check your connection and try again.");
    let r = app.http.client.get(url).timeout(std::time::Duration::from_secs(120)).send().await.map_err(|_| gone())?;
    if !r.status().is_success() { return Err(gone()) }
    let b = r.bytes().await.map_err(|_| gone())?.to_vec();
    if !b.starts_with(&[0x1f, 0x8b]) || b.len() > 60 * 1024 * 1024 { return Err(gone()) }
    std::fs::create_dir_all(&dir)?;
    // Written under another name first, so a half-written file is never used.
    let mut tmp = tempfile::NamedTempFile::new_in(&dir)?;
    std::io::Write::write_all(&mut tmp, &b)?;
    tmp.persist(&path)?;
    Ok(b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Work;
    #[test]
    fn recognised_pages_become_text() {
        let t = tempfile::tempdir().unwrap();
        let mut c = db::open(t.path()).unwrap();
        let id = db::insert(&c, &Work::default(), true).unwrap();
        let line = |t: &str| Line { h: 0.01, words: t.split(' ').enumerate().map(|(i, w)| Word(w.into(), i as f64 * 0.1, i as f64 * 0.1 + 0.08, 0.2)).collect() };
        let page = |n, lines| Page { page: n, total: 3, lang: "eng".into(), confidence: 90.0, lines };
        assert!(save(&mut c, id, &page(1, vec![])).is_err(), "no PDF yet");
        db::set_text(&mut c, id, &["A cover page with real text on it, added by the archive.".into(), "2".into(), String::new()]).unwrap();
        let p = db::get(&c, id).unwrap();
        assert_eq!(state(&c, &p).unwrap()["blank"], json!([2, 3]));

        save(&mut c, id, &page(2, vec![line("Zebras are striped animals")])).unwrap();
        save(&mut c, id, &page(3, vec![])).unwrap();
        assert!(save(&mut c, id, &page(4, vec![])).is_err());
        assert!(save(&mut c, id, &page(2, vec![Line { h: f64::NAN, words: vec![] }])).is_err());
        let p = db::get(&c, id).unwrap();
        assert!(p.pages[0].starts_with("A cover page"));
        assert_eq!(p.pages[1], "Zebras are striped animals\n");
        let s = state(&c, &p).unwrap();
        assert_eq!((&s["blank"], &s["read"], &s["confidence"]), (&json!([]), &json!([2, 3]), &json!(90.0)), "an empty page counts as read");
        assert_eq!(db::search(&c, id, "zebra", 5).unwrap()[0].0, 2, "it can be searched");
        assert_eq!(layout(&c, id).unwrap()["2"][0]["words"][1][0], "are");
        forget(&c, id).unwrap();
        assert_eq!(layout(&c, id).unwrap(), json!({}));
    }
}
