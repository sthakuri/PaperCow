//! The local library: papers, their text, chat history, cached results.

use crate::{http::now, model::Work};
use anyhow::{Result, anyhow};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use serde_json::{Value, json};
use std::path::Path;

pub fn open(dir: &Path) -> Result<Connection> {
    let c = Connection::open(dir.join("library.db"))?;
    c.execute_batch(
        "PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON; PRAGMA busy_timeout=5000;
         CREATE TABLE IF NOT EXISTS papers(
            id INTEGER PRIMARY KEY, work TEXT NOT NULL, has_pdf INTEGER NOT NULL DEFAULT 0,
            pages TEXT NOT NULL DEFAULT '[]', topic_query TEXT NOT NULL DEFAULT '',
            analysis TEXT, matched INTEGER NOT NULL DEFAULT 1, added_at INTEGER NOT NULL);
         CREATE TABLE IF NOT EXISTS chat(
            id INTEGER PRIMARY KEY, paper_id INTEGER NOT NULL REFERENCES papers(id) ON DELETE CASCADE,
            role TEXT NOT NULL, text TEXT NOT NULL, meta TEXT NOT NULL DEFAULT '{}', at INTEGER NOT NULL);
         CREATE TABLE IF NOT EXISTS extras(
            paper_id INTEGER NOT NULL REFERENCES papers(id) ON DELETE CASCADE, kind TEXT NOT NULL,
            data TEXT NOT NULL, PRIMARY KEY(paper_id, kind));
         CREATE TABLE IF NOT EXISTS cite_keys(
            paper_id INTEGER PRIMARY KEY REFERENCES papers(id) ON DELETE CASCADE, key TEXT NOT NULL UNIQUE);
         CREATE TABLE IF NOT EXISTS notes(
            id INTEGER PRIMARY KEY, paper_id INTEGER NOT NULL REFERENCES papers(id) ON DELETE CASCADE,
            page INTEGER NOT NULL DEFAULT 0, quote TEXT NOT NULL DEFAULT '', nth INTEGER NOT NULL DEFAULT 0,
            color TEXT NOT NULL DEFAULT 'yellow', note TEXT NOT NULL DEFAULT '', at INTEGER NOT NULL);
         CREATE TABLE IF NOT EXISTS watches(
            id INTEGER PRIMARY KEY, kind TEXT NOT NULL, target TEXT NOT NULL, label TEXT NOT NULL,
            checked_at INTEGER, problem TEXT NOT NULL DEFAULT '', UNIQUE(kind, target));
         CREATE TABLE IF NOT EXISTS watch_hits(
            watch_id INTEGER NOT NULL REFERENCES watches(id) ON DELETE CASCADE, key TEXT NOT NULL,
            work TEXT NOT NULL, found_at INTEGER NOT NULL, seen INTEGER NOT NULL, PRIMARY KEY(watch_id, key));
         CREATE TABLE IF NOT EXISTS reviews(
            id INTEGER PRIMARY KEY, title TEXT NOT NULL, question TEXT NOT NULL DEFAULT '', at INTEGER NOT NULL);
         CREATE TABLE IF NOT EXISTS review_items(
            id INTEGER PRIMARY KEY, review_id INTEGER NOT NULL REFERENCES reviews(id) ON DELETE CASCADE,
            work TEXT NOT NULL, source TEXT NOT NULL, kind TEXT NOT NULL, dup_of INTEGER,
            screen TEXT NOT NULL DEFAULT '', full TEXT NOT NULL DEFAULT '', reason TEXT NOT NULL DEFAULT '',
            note TEXT NOT NULL DEFAULT '');
         CREATE INDEX IF NOT EXISTS review_items_by_review ON review_items(review_id);
         CREATE TABLE IF NOT EXISTS zotero_items(key TEXT PRIMARY KEY, paper_id INTEGER NOT NULL, at INTEGER NOT NULL);
         CREATE TABLE IF NOT EXISTS http_cache(url TEXT PRIMARY KEY, body TEXT, fetched_at INTEGER NOT NULL);
         CREATE VIRTUAL TABLE IF NOT EXISTS chunks USING fts5(text, paper_id UNINDEXED, page UNINDEXED, tokenize='porter unicode61');",
    )?;
    c.execute("DELETE FROM http_cache WHERE fetched_at<?1", [now() - 30 * 86400])?;
    Ok(c)
}

#[derive(Clone, Serialize)]
pub struct Paper {
    pub id: i64,
    pub work: Work,
    pub has_pdf: bool,
    #[serde(skip)]
    pub pages: Vec<String>,
    pub text_chars: usize,
    pub topic_query: String,
    #[serde(skip)]
    pub analysis: Option<Value>,
    /// False when an uploaded PDF could not be tied to a published record.
    pub matched: bool,
    pub added_at: i64,
}

fn row(r: &rusqlite::Row) -> rusqlite::Result<Paper> {
    let pages: Vec<String> = serde_json::from_str(&r.get::<_, String>(3)?).unwrap_or_default();
    Ok(Paper {
        id: r.get(0)?,
        work: serde_json::from_str(&r.get::<_, String>(1)?).unwrap_or_default(),
        has_pdf: r.get(2)?,
        text_chars: pages.iter().map(|p| p.trim().len()).sum(),
        pages,
        topic_query: r.get(4)?,
        analysis: r.get::<_, Option<String>>(5)?.and_then(|s| serde_json::from_str(&s).ok()),
        matched: r.get(6)?,
        added_at: r.get(7)?,
    })
}
const COLS: &str = "id,work,has_pdf,pages,topic_query,analysis,matched,added_at";

pub fn all(c: &Connection) -> Result<Vec<Paper>> {
    let mut s = c.prepare(&format!("SELECT {COLS} FROM papers ORDER BY added_at DESC, id DESC"))?;
    Ok(s.query_map([], row)?.collect::<rusqlite::Result<_>>()?)
}

/// Every paper's record without its text, oldest first.
pub fn works(c: &Connection) -> Result<Vec<(i64, Work)>> {
    let mut s = c.prepare("SELECT id,work FROM papers ORDER BY id")?;
    Ok(s.query_map([], |r| Ok((r.get(0)?, serde_json::from_str(&r.get::<_, String>(1)?).unwrap_or_default())))?.collect::<rusqlite::Result<_>>()?)
}

/// The paper's BibTeX key. Given once and then kept, so that \cite commands
/// in a document go on working when the record changes.
pub fn cite_key(c: &Connection, id: i64, w: &Work) -> Result<String> {
    if let Some(k) = c.query_row("SELECT key FROM cite_keys WHERE paper_id=?1", [id], |r| r.get(0)).optional()? { return Ok(k) }
    let base = crate::cite::key(w);
    for n in 0.. {
        let k = crate::cite::numbered(&base, n);
        if c.execute("INSERT OR IGNORE INTO cite_keys(paper_id,key) VALUES(?1,?2)", params![id, k])? == 1 { return Ok(k) }
    }
    unreachable!()
}

/// For when a paper turns out to be a different one.
pub fn forget_key(c: &Connection, id: i64) -> Result<()> {
    c.execute("DELETE FROM cite_keys WHERE paper_id=?1", [id])?;
    Ok(())
}

/// Correct a record without touching what was worked out from it.
pub fn patch_work(c: &Connection, id: i64, w: &Work) -> Result<()> {
    c.execute("UPDATE papers SET work=?2 WHERE id=?1", params![id, serde_json::to_string(w)?])?;
    Ok(())
}

pub fn get(c: &Connection, id: i64) -> Result<Paper> {
    c.query_row(&format!("SELECT {COLS} FROM papers WHERE id=?1"), [id], row)
        .optional()?.ok_or_else(|| anyhow!("That paper is not in your library"))
}

pub fn find(c: &Connection, w: &Work) -> Result<Option<Paper>> {
    Ok(all(c)?.into_iter().find(|p| p.matched && p.work.same_as(w)))
}

pub fn insert(c: &Connection, w: &Work, matched: bool) -> Result<i64> {
    c.execute("INSERT INTO papers(work,matched,added_at) VALUES(?1,?2,?3)",
        params![serde_json::to_string(w)?, matched, now()])?;
    Ok(c.last_insert_rowid())
}

pub fn set_work(c: &Connection, id: i64, w: &Work) -> Result<()> {
    c.execute("UPDATE papers SET work=?2, matched=1 WHERE id=?1", params![id, serde_json::to_string(w)?])?;
    // Results about the old record no longer apply.
    c.execute("DELETE FROM extras WHERE paper_id=?1", [id])?;
    Ok(())
}

pub fn set_topic(c: &Connection, id: i64, q: &str) -> Result<()> {
    c.execute("UPDATE papers SET topic_query=?2 WHERE id=?1", params![id, q])?;
    Ok(())
}

pub fn set_analysis(c: &Connection, id: i64, a: &Value) -> Result<()> {
    c.execute("UPDATE papers SET analysis=?2 WHERE id=?1", params![id, a.to_string()])?;
    Ok(())
}

pub fn set_text(c: &mut Connection, id: i64, pages: &[String]) -> Result<()> {
    let t = c.transaction()?;
    t.execute("UPDATE papers SET has_pdf=1, pages=?2, analysis=NULL WHERE id=?1", params![id, serde_json::to_string(pages)?])?;
    t.execute("DELETE FROM chunks WHERE paper_id=?1", [id])?;
    for (i, p) in pages.iter().enumerate() {
        for ch in chunk(p, 1200) {
            t.execute("INSERT INTO chunks(text,paper_id,page) VALUES(?1,?2,?3)", params![ch, id, (i + 1) as i64])?;
        }
    }
    t.commit()?;
    Ok(())
}

fn chunk(page: &str, size: usize) -> Vec<String> {
    let (mut out, mut cur) = (vec![], String::new());
    for line in page.lines().filter(|l| !l.trim().is_empty()) {
        if cur.len() + line.len() > size && !cur.is_empty() { out.push(std::mem::take(&mut cur)) }
        cur += line;
        cur.push('\n');
    }
    if cur.trim().len() > 20 { out.push(cur) }
    out
}

pub fn delete(c: &mut Connection, id: i64) -> Result<()> {
    let t = c.transaction()?;
    t.execute("DELETE FROM chunks WHERE paper_id=?1", [id])?;
    t.execute("DELETE FROM papers WHERE id=?1", [id])?;
    t.commit()?;
    Ok(())
}

const STOP: &[&str] = &["the","and","for","are","was","were","what","which","how","does","did","this","that","with","from","paper","papers","they","their","is","of","in","a","an","to","do","it","on","by","who","why","when","where","authors","about","there","any","can","be","or","as","these","them","compare","each","other"];

/// The words of a question, quoted for a full-text query, without filler words.
fn question_words(query: &str) -> Vec<String> {
    query.split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.len() > 1 && !STOP.contains(&w.to_lowercase().as_str()))
        .map(|w| format!("\"{w}\"")).collect()
}

/// Best-matching passages (BM25), as (page, text).
pub fn search(c: &Connection, id: i64, query: &str, limit: usize) -> Result<Vec<(usize, String)>> {
    let words = question_words(query);
    if words.is_empty() { return Ok(vec![]) }
    let mut s = c.prepare("SELECT page,text FROM chunks WHERE chunks MATCH ?1 AND paper_id=?2 ORDER BY bm25(chunks) LIMIT ?3")?;
    Ok(s.query_map(params![words.join(" OR "), id, limit as i64], |r| Ok((r.get::<_, i64>(0)? as usize, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?)
}

/// Best-matching passages across several papers, as (paper id, page, text).
pub fn search_in(c: &Connection, ids: &[i64], query: &str, limit: usize) -> Result<Vec<(i64, usize, String)>> {
    let words = question_words(query);
    if words.is_empty() || ids.is_empty() { return Ok(vec![]) }
    let list = ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",");
    let mut s = c.prepare(&format!("SELECT paper_id,page,text FROM chunks WHERE chunks MATCH ?1 AND paper_id IN ({list}) ORDER BY bm25(chunks) LIMIT ?2"))?;
    Ok(s.query_map(params![words.join(" OR "), limit as i64], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? as usize, r.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?)
}

/// Full-text matches in the whole library, best first, as (paper id, page, snippet).
/// The snippet marks matched words with \u{2} and \u{3}. `fts` is an FTS5 query.
pub fn find_text(c: &Connection, fts: &str, limit: usize) -> Result<Vec<(i64, usize, String)>> {
    let mut s = c.prepare("SELECT paper_id,page,snippet(chunks,0,char(2),char(3),'…',24) FROM chunks WHERE chunks MATCH ?1 ORDER BY bm25(chunks) LIMIT ?2")?;
    Ok(s.query_map(params![fts, limit as i64], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? as usize, r.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?)
}

/// Zotero items already brought in. A paper removed here is not brought back by the next sync.
pub fn zotero_seen(c: &Connection, key: &str) -> Result<bool> {
    Ok(c.query_row("SELECT 1 FROM zotero_items WHERE key=?1", [key], |_| Ok(())).optional()?.is_some())
}

pub fn zotero_mark(c: &Connection, key: &str, paper_id: i64) -> Result<()> {
    c.execute("INSERT OR REPLACE INTO zotero_items(key,paper_id,at) VALUES(?1,?2,?3)", params![key, paper_id, now()])?;
    Ok(())
}

/// Results kept for a paper, such as the AI's sorting of citing sentences.
pub fn extra(c: &Connection, id: i64, kind: &str) -> Result<Option<Value>> {
    let v: Option<String> = c.query_row("SELECT data FROM extras WHERE paper_id=?1 AND kind=?2", params![id, kind], |r| r.get(0)).optional()?;
    Ok(v.and_then(|v| serde_json::from_str(&v).ok()))
}

pub fn set_extra(c: &Connection, id: i64, kind: &str, v: &Value) -> Result<()> {
    c.execute("INSERT OR REPLACE INTO extras(paper_id,kind,data) VALUES(?1,?2,?3)", params![id, kind, v.to_string()])?;
    Ok(())
}

pub fn chat_add(c: &Connection, id: i64, role: &str, text: &str, meta: &Value) -> Result<i64> {
    c.execute("INSERT INTO chat(paper_id,role,text,meta,at) VALUES(?1,?2,?3,?4,?5)",
        params![id, role, text, meta.to_string(), now()])?;
    Ok(c.last_insert_rowid())
}

pub fn chat_all(c: &Connection, id: i64) -> Result<Vec<Value>> {
    let mut s = c.prepare("SELECT role,text,meta FROM chat WHERE paper_id=?1 ORDER BY id")?;
    Ok(s.query_map([id], |r| {
        let meta: String = r.get(2)?;
        Ok(json!({"role": r.get::<_, String>(0)?, "text": r.get::<_, String>(1)?,
                  "meta": serde_json::from_str::<Value>(&meta).unwrap_or_default()}))
    })?.collect::<rusqlite::Result<_>>()?)
}

pub fn chat_clear(c: &Connection, id: i64) -> Result<()> {
    c.execute("DELETE FROM chat WHERE paper_id=?1", [id])?;
    Ok(())
}
