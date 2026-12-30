//! Highlights and notes on a paper. A highlight is remembered by its words
//! and page, not by its position, so it survives a new copy of the PDF.

use crate::{db, http::now, insight::iso_day, model::{Work, squash}, textscan::Finder};
use anyhow::{Result, bail};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};

pub const COLORS: [&str; 4] = ["yellow", "green", "blue", "pink"];

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Note {
    pub id: i64,
    /// 0 for a note about the paper as a whole.
    pub page: usize,
    pub quote: String,
    /// Which occurrence of these words on the page, counted from 0.
    pub nth: usize,
    pub color: String,
    pub note: String,
    pub at: i64,
}

/// In reading order; notes on the whole paper come first.
pub fn all(c: &Connection, paper: i64) -> Result<Vec<Note>> {
    let mut s = c.prepare("SELECT id,page,quote,nth,color,note,at FROM notes WHERE paper_id=?1 ORDER BY page, id")?;
    Ok(s.query_map([paper], |r| Ok(Note { id: r.get(0)?, page: r.get::<_, i64>(1)? as usize, quote: r.get(2)?, nth: r.get::<_, i64>(3)? as usize, color: r.get(4)?, note: r.get(5)?, at: r.get(6)? }))?
        .collect::<rusqlite::Result<_>>()?)
}

pub fn add(c: &Connection, paper: i64, n: &Note) -> Result<i64> {
    db::get(c, paper)?;
    let (quote, note) = (n.quote.trim(), n.note.trim());
    if quote.is_empty() && note.is_empty() { bail!("Select some text or write a note first") }
    if quote.len() > 20_000 || note.len() > 200_000 { bail!("That is too long for one note") }
    let color = if n.color.is_empty() { COLORS[0] } else { n.color.as_str() };
    if !COLORS.contains(&color) { bail!("Unknown color") }
    c.execute("INSERT INTO notes(paper_id,page,quote,nth,color,note,at) VALUES(?1,?2,?3,?4,?5,?6,?7)",
        params![paper, n.page as i64, quote, n.nth as i64, color, note, now()])?;
    Ok(c.last_insert_rowid())
}

/// Change the text or the color. What was highlighted stays.
pub fn edit(c: &Connection, paper: i64, id: i64, note: Option<&str>, color: Option<&str>) -> Result<()> {
    if color.is_some_and(|x| !COLORS.contains(&x)) { bail!("Unknown color") }
    if note.is_some_and(|x| x.len() > 200_000) { bail!("That is too long for one note") }
    let n = c.execute("UPDATE notes SET note=COALESCE(?3,note), color=COALESCE(?4,color) WHERE id=?1 AND paper_id=?2 AND (quote<>'' OR ?3 IS NULL OR ?3<>'')",
        params![id, paper, note.map(str::trim), color])?;
    if n == 0 { bail!("That note can't be saved empty, or it has been deleted") }
    Ok(())
}

pub fn delete(c: &Connection, paper: i64, id: i64) -> Result<()> {
    c.execute("DELETE FROM notes WHERE id=?1 AND paper_id=?2", params![id, paper])?;
    Ok(())
}

/// After the paper got a new PDF: move highlights to the page their words are on now.
pub fn relocate(c: &Connection, paper: i64, pages: &[String]) -> Result<()> {
    let list = all(c, paper)?;
    if list.is_empty() { return Ok(()) }
    let find = Finder::new(pages);
    for n in list.iter().filter(|n| !n.quote.is_empty() && n.page > 0) {
        if pages.get(n.page - 1).is_some_and(|p| squash(p).contains(&squash(&n.quote))) { continue }
        if let Some(p) = find.page(&n.quote) { c.execute("UPDATE notes SET page=?2, nth=0 WHERE id=?1", params![n.id, p as i64])?; }
    }
    Ok(())
}

/// A YAML string.
fn yaml(s: &str) -> String { serde_json::to_string(&s.split_whitespace().collect::<Vec<_>>().join(" ")).unwrap() }

/// One paper's notes as Markdown. `alone` adds the properties block that Obsidian reads at the top of a file.
pub fn markdown(w: &Work, key: &str, notes: &[Note], alone: bool) -> String {
    let mut o = String::new();
    let names: Vec<&str> = w.authors.iter().map(|a| a.name.as_str()).collect();
    if alone {
        o += &format!("---\ntitle: {}\nauthors: [{}]\n", yaml(&w.title), names.iter().map(|n| yaml(n)).collect::<Vec<_>>().join(", "));
        if let Some(y) = w.year { o += &format!("year: {y}\n") }
        if !w.venue.is_empty() { o += &format!("venue: {}\n", yaml(&w.venue)) }
        if !w.doi.is_empty() { o += &format!("doi: {}\n", yaml(&w.doi)) }
        o += &format!("citekey: {}\ntags: [paper]\n---\n\n", yaml(key));
    }
    o += &format!("# {}\n\n", w.title.split_whitespace().collect::<Vec<_>>().join(" "));
    let by = [names.join(", "), w.venue.clone(), w.year.map(|y| y.to_string()).unwrap_or_default()].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(". ");
    if !by.is_empty() { o += &format!("{by}\n\n") }
    if !w.landing.is_empty() { o += &format!("<{}>\n\n", w.landing) }
    for n in notes {
        if !n.quote.is_empty() {
            o += &format!("> {}\n>\n> — p. {} ({})\n\n", n.quote.split_whitespace().collect::<Vec<_>>().join(" "), n.page, n.color);
        } else if n.page > 0 { o += &format!("**p. {}**\n\n", n.page) }
        if !n.note.is_empty() { o += &format!("{}\n\n", n.note) }
    }
    o
}

/// The notes of the whole library in one text. Papers without notes are left out.
pub fn everything(c: &Connection) -> Result<String> {
    let mut out = format!("*Notes from PaperCow, {}*\n\n", iso_day(now()));
    let mut any = false;
    for (id, w) in db::works(c)? {
        let n = all(c, id)?;
        if n.is_empty() { continue }
        any = true;
        out += &markdown(&w, &db::cite_key(c, id, &w)?, &n, false);
    }
    if !any { bail!("There are no notes yet") }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn notes_follow_their_words_and_export() {
        let t = tempfile::tempdir().unwrap();
        let mut c = db::open(t.path()).unwrap();
        let w = Work { title: "A \"quoted\" title".into(), year: Some(2020), ..Default::default() };
        let id = db::insert(&c, &w, true).unwrap();
        add(&c, id, &Note { page: 1, quote: "hot loops are compiled first".into(), note: "Key idea".into(), ..Default::default() }).unwrap();
        let general = add(&c, id, &Note { note: "Read again".into(), ..Default::default() }).unwrap();
        assert!(add(&c, id, &Note::default()).is_err());
        assert!(edit(&c, id, general, Some(""), None).is_err(), "a note without a highlight needs text");
        assert!(edit(&c, id + 1, general, Some("x"), None).is_err(), "belongs to another paper");

        let pages = vec!["Cover page".to_string(), "Here hot loops are com-\npiled first.".to_string()];
        db::set_text(&mut c, id, &pages).unwrap();
        relocate(&c, id, &pages).unwrap();
        let n = all(&c, id).unwrap();
        assert_eq!((n[0].note.as_str(), n[1].page), ("Read again", 2));

        let md = markdown(&w, "anon2020quoted", &n, true);
        assert!(md.starts_with("---\ntitle: \"A \\\"quoted\\\" title\"\n"), "{md}");
        assert!(md.contains("> hot loops are compiled first\n>\n> — p. 2 (yellow)\n\nKey idea"), "{md}");
        db::delete(&mut c, &[id]).unwrap();
        assert!(all(&c, id).unwrap().is_empty());
    }
}
