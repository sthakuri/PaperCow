//! Sorting the library: collections, tags and how far the user has read.

use anyhow::{Result, anyhow, bail};
use rusqlite::{Connection, params};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashMap;

pub const STATUS: [&str; 3] = ["unread", "reading", "done"];

fn name_ok(n: &str) -> Result<String> {
    let n = n.split_whitespace().collect::<Vec<_>>().join(" ");
    if n.is_empty() { bail!("Type a name first") }
    if n.chars().count() > 100 { bail!("That name is too long") }
    Ok(n)
}
fn taken(e: rusqlite::Error) -> anyhow::Error {
    if e.sqlite_error_code() == Some(rusqlite::ErrorCode::ConstraintViolation) { anyhow!("There is already a collection with that name") } else { e.into() }
}

pub fn collections(c: &Connection) -> Result<Vec<Value>> {
    let mut s = c.prepare("SELECT id,name,bib_file,(SELECT COUNT(*) FROM collection_papers p WHERE p.collection_id=k.id) FROM collections k ORDER BY name COLLATE NOCASE")?;
    Ok(s.query_map([], |r| Ok(json!({"id": r.get::<_, i64>(0)?, "name": r.get::<_, String>(1)?, "bib_file": r.get::<_, String>(2)?, "count": r.get::<_, i64>(3)?})))?.collect::<rusqlite::Result<_>>()?)
}

pub fn create(c: &Connection, name: &str) -> Result<i64> {
    c.execute("INSERT INTO collections(name) VALUES(?1)", [name_ok(name)?]).map_err(taken)?;
    Ok(c.last_insert_rowid())
}

pub fn rename(c: &Connection, id: i64, name: &str) -> Result<()> {
    if c.execute("UPDATE collections SET name=?2 WHERE id=?1", params![id, name_ok(name)?]).map_err(taken)? == 0 { bail!("That collection doesn't exist") }
    Ok(())
}

/// The papers stay in the library, and a .bib file stays where it is.
pub fn delete(c: &Connection, id: i64) -> Result<()> { c.execute("DELETE FROM collections WHERE id=?1", [id])?; Ok(()) }

pub fn set_bib(c: &Connection, id: i64, path: &str) -> Result<()> {
    if c.execute("UPDATE collections SET bib_file=?2 WHERE id=?1", params![id, path])? == 0 { bail!("That collection doesn't exist") }
    Ok(())
}

/// (collection, .bib file) for the collections that have one.
pub fn bib_files(c: &Connection) -> Result<Vec<(i64, String)>> {
    let mut s = c.prepare("SELECT id,bib_file FROM collections WHERE bib_file<>'' ORDER BY id")?;
    Ok(s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?)
}

/// What each paper is sorted under, by paper. Papers with nothing are left out.
pub fn labels(c: &Connection) -> Result<HashMap<i64, Value>> {
    let mut out: HashMap<i64, Value> = HashMap::new();
    let blank = || json!({"collections": [], "tags": [], "status": "unread"});
    for (sql, k) in [("SELECT paper_id, collection_id FROM collection_papers", "collections"), ("SELECT paper_id, tag FROM paper_tags ORDER BY tag COLLATE NOCASE", "tags"), ("SELECT paper_id, status FROM reading", "status")] {
        let mut s = c.prepare(sql)?;
        let rows = s.query_map([], |r| Ok((r.get::<_, i64>(0)?, match k { "collections" => json!(r.get::<_, i64>(1)?), _ => json!(r.get::<_, String>(1)?) })))?;
        for r in rows {
            let (id, v) = r?;
            let slot = &mut out.entry(id).or_insert_with(blank)[k];
            match slot.as_array_mut() { Some(l) => l.push(v), None => *slot = v }
        }
    }
    Ok(out)
}
pub fn labels_of(c: &Connection, id: i64) -> Result<Value> {
    Ok(labels(c)?.remove(&id).unwrap_or_else(|| json!({"collections": [], "tags": [], "status": "unread"})))
}

/// A change to the labels of one or more papers. Everything not named stays.
#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Change { pub ids: Vec<i64>, add: Vec<i64>, remove: Vec<i64>, tag: Vec<String>, untag: Vec<String>, status: Option<String> }

pub fn change(c: &mut Connection, x: &Change) -> Result<()> {
    if x.ids.is_empty() { bail!("Choose at least one paper") }
    if x.status.as_deref().is_some_and(|s| !STATUS.contains(&s)) { bail!("Unknown reading status") }
    let tags = x.tag.iter().map(|t| name_ok(t)).collect::<Result<Vec<_>>>()?;
    let t = c.transaction()?;
    for id in &x.ids {
        // The selects skip papers and collections that have been removed meanwhile.
        for k in &x.add { t.execute("INSERT OR IGNORE INTO collection_papers(collection_id,paper_id) SELECT k.id,p.id FROM collections k, papers p WHERE k.id=?1 AND p.id=?2", params![k, id])?; }
        for k in &x.remove { t.execute("DELETE FROM collection_papers WHERE collection_id=?1 AND paper_id=?2", params![k, id])?; }
        for g in &tags { t.execute("INSERT OR IGNORE INTO paper_tags(paper_id,tag) SELECT id,?2 FROM papers WHERE id=?1", params![id, g])?; }
        for g in &x.untag { t.execute("DELETE FROM paper_tags WHERE paper_id=?1 AND tag=?2", params![id, g])?; }
        if let Some(s) = &x.status { t.execute("INSERT OR REPLACE INTO reading(paper_id,status) SELECT id,?2 FROM papers WHERE id=?1", params![id, s])?; }
    }
    t.commit()?;
    Ok(())
}

/// Give a paper brought in from Zotero the tags its item has there. Only tags that are new
/// in Zotero since the last sync are added, so one taken off here stays off. True when any was.
pub fn tags_from_zotero(c: &mut Connection, key: &str, tags: &[String]) -> Result<bool> {
    let Some(id) = crate::db::zotero_here(c, key)? else { return Ok(false) };
    let now: Vec<String> = tags.iter().filter_map(|t| name_ok(t).ok()).collect();
    let was: Vec<String> = serde_json::from_str(&c.query_row("SELECT tags FROM zotero_items WHERE key=?1", [key], |r| r.get::<_, String>(0))?).unwrap_or_default();
    if now == was { return Ok(false) }
    let has: Vec<String> = c.prepare("SELECT tag FROM paper_tags WHERE paper_id=?1")?.query_map([id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    let within = |l: &[String], t: &str| l.iter().any(|x| x.eq_ignore_ascii_case(t));
    let tag: Vec<String> = now.iter().filter(|t| !within(&was, t) && !within(&has, t)).cloned().collect();
    let any = !tag.is_empty();
    if any { change(c, &Change { ids: vec![id], tag, ..Default::default() })? }
    c.execute("UPDATE zotero_items SET tags=?2 WHERE key=?1", params![key, serde_json::to_string(&now)?])?;
    Ok(any)
}

/// The papers that `collection=3`, `tag=x` and `status=done` leave over. None when nothing is asked.
pub fn scope(c: &Connection, q: &HashMap<String, String>) -> Result<Option<Vec<i64>>> {
    let get = |k: &str| q.get(k).map(String::as_str).filter(|v| !v.is_empty());
    let (coll, tag, status) = (get("collection"), get("tag"), get("status"));
    if coll.is_none() && tag.is_none() && status.is_none() { return Ok(None) }
    let coll: Option<i64> = coll.map(|x| x.parse().map_err(|_| anyhow!("Unknown collection"))).transpose()?;
    let mut s = c.prepare("SELECT id FROM papers p WHERE (?1 IS NULL OR EXISTS(SELECT 1 FROM collection_papers k WHERE k.paper_id=p.id AND k.collection_id=?1))
        AND (?2 IS NULL OR EXISTS(SELECT 1 FROM paper_tags g WHERE g.paper_id=p.id AND g.tag=?2))
        AND (?3 IS NULL OR COALESCE((SELECT status FROM reading r WHERE r.paper_id=p.id),'unread')=?3) ORDER BY id")?;
    Ok(Some(s.query_map(params![coll, tag, status], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{db, model::Work};
    #[test]
    fn zotero_tags_come_once() {
        let t = tempfile::tempdir().unwrap();
        let mut c = db::open(t.path()).unwrap();
        let id = db::insert(&c, &Work { title: "A paper".into(), ..Default::default() }, true).unwrap();
        // Brought in before tags were: they come with the next sync.
        db::zotero_mark(&c, "AAAA1111", id).unwrap();
        change(&mut c, &Change { ids: vec![id], tag: vec!["Mine".into(), "sleep".into()], ..Default::default() }).unwrap();
        let l = |t: &[&str]| t.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let has = |c: &Connection| labels_of(c, id).unwrap()["tags"].clone();
        assert!(tags_from_zotero(&mut c, "AAAA1111", &l(&["Sleep", "to  read", &"x".repeat(200)])).unwrap());
        assert_eq!(has(&c), json!(["Mine", "sleep", "to read"]));
        change(&mut c, &Change { ids: vec![id], untag: l(&["to read"]), ..Default::default() }).unwrap();
        assert!(!tags_from_zotero(&mut c, "AAAA1111", &l(&["Sleep", "to read"])).unwrap(), "a tag taken off here stays off");
        assert!(tags_from_zotero(&mut c, "AAAA1111", &l(&["new", "to read"])).unwrap());
        assert_eq!(has(&c), json!(["Mine", "new", "sleep"]), "only the new one is added, and nothing is taken away");
        db::delete(&mut c, &[id]).unwrap();
        assert!(!tags_from_zotero(&mut c, "AAAA1111", &l(&["other"])).unwrap());
    }
    #[test]
    fn sorts_and_filters() {
        let t = tempfile::tempdir().unwrap();
        let mut c = db::open(t.path()).unwrap();
        let ids: Vec<i64> = ["First paper", "Second paper"].iter().map(|n| db::insert(&c, &Work { title: n.to_string(), ..Default::default() }, true).unwrap()).collect();
        let k = create(&c, " Thesis  ch. 2 ").unwrap();
        assert!(create(&c, "thesis CH. 2").is_err() && create(&c, " ").is_err());
        change(&mut c, &Change { ids: ids.clone(), add: vec![k, 99], tag: vec!["Sleep".into(), "sleep".into()], ..Default::default() }).unwrap();
        change(&mut c, &Change { ids: vec![ids[0]], untag: vec!["SLEEP".into()], status: Some("done".into()), ..Default::default() }).unwrap();
        assert!(change(&mut c, &Change { ids: ids.clone(), status: Some("eaten".into()), ..Default::default() }).is_err());
        let ask = |k: &str, v: &str| scope(&c, &HashMap::from([(k.to_string(), v.to_string())])).unwrap();
        assert_eq!(ask("collection", &k.to_string()), Some(ids.clone()));
        assert_eq!(ask("tag", "sleep"), Some(vec![ids[1]]));
        assert_eq!(ask("status", "unread"), Some(vec![ids[1]]));
        assert_eq!(ask("status", ""), None);
        assert_eq!(collections(&c).unwrap()[0]["name"], "Thesis ch. 2");
        delete(&c, k).unwrap();
        assert_eq!(labels_of(&c, ids[1]).unwrap(), json!({"collections": [], "tags": ["Sleep"], "status": "unread"}));
    }
}
