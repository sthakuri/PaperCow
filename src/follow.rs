//! Keeping up: papers, authors and topics the user follows, and preprints
//! in the library that have since been published.

use crate::{App, db::{self, Paper}, http::now, insight::iso_day, model::{Work, squash}, sources::{arxiv, crossref, openalex}};
use anyhow::{Result, anyhow, bail};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};
use std::{collections::HashSet, sync::atomic::Ordering, time::Duration};

const HOUR: i64 = 3600;
/// Look again after this long.
const EVERY: i64 = 12 * HOUR;
const PUBLISHED_EVERY: i64 = 7 * 24 * HOUR;
/// Only papers dated within this many days count as new work.
const WINDOW: i64 = 400;

struct Watch { id: i64, kind: String, target: String, label: String, checked_at: Option<i64>, problem: String }

fn watches(c: &Connection) -> Result<Vec<Watch>> {
    let mut s = c.prepare("SELECT id,kind,target,label,checked_at,problem FROM watches ORDER BY id")?;
    Ok(s.query_map([], |r| Ok(Watch { id: r.get(0)?, kind: r.get(1)?, target: r.get(2)?, label: r.get(3)?, checked_at: r.get(4)?, problem: r.get(5)? }))?.collect::<rusqlite::Result<_>>()?)
}

/// The words of a topic, without the characters that mean something in an OpenAlex filter.
fn topic_words(t: &str) -> String {
    t.chars().map(|c| if c.is_alphanumeric() || c == '-' { c } else { ' ' }).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ")
}

fn filter(kind: &str, target: &str) -> String {
    match kind {
        "paper" => format!("cites:{target}"),
        "author" => format!("authorships.author.id:{target}"),
        _ => format!("title_and_abstract.search:{}", urlencoding::encode(target)),
    }
}

/// Start following something. What is already out counts as known.
pub async fn add(app: &App, kind: &str, target: &str, label: &str) -> Result<()> {
    let is_id = |c: char| target.strip_prefix(c).is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    let (target, label) = match kind {
        "paper" if is_id('W') => (target.to_string(), label.trim()),
        "author" if is_id('A') => (target.to_string(), label.trim()),
        "topic" => { let t = topic_words(target); if t.len() < 3 { bail!("Type a topic to follow") } (t.to_lowercase(), target.trim()) }
        _ => bail!("Only papers and authors that OpenAlex knows, and topics, can be followed"),
    };
    let label: String = if label.is_empty() { target.clone() } else { label.chars().take(300).collect() };
    let new = app.db().execute("INSERT OR IGNORE INTO watches(kind,target,label) VALUES(?1,?2,?3)", params![kind, target, label])? == 1;
    if !new { return Ok(()) }
    // On its own line: the database must not stay locked while asking OpenAlex.
    let w = watches(&app.db())?.into_iter().find(|w| w.kind == kind && w.target == target);
    if let Some(w) = w { check_one(app, &w).await? }
    Ok(())
}

pub fn remove(c: &Connection, id: i64) -> Result<()> { c.execute("DELETE FROM watches WHERE id=?1", [id])?; Ok(()) }

/// Mark what one watch found, or all of them, as seen.
pub fn seen(c: &Connection, id: Option<i64>) -> Result<()> {
    c.execute("UPDATE watch_hits SET seen=1 WHERE ?1 IS NULL OR watch_id=?1", [id])?;
    Ok(())
}

/// A failed lookup is kept with the watch and tried again; only database trouble is an error.
async fn check_one(app: &App, w: &Watch) -> Result<()> {
    let from = iso_day(now() - WINDOW * 24 * HOUR);
    let found = openalex::newest(app, &filter(&w.kind, &w.target), &from).await;
    let mut c = app.db();
    let (_, list) = match found {
        Ok(x) => x,
        Err(e) => { c.execute("UPDATE watches SET problem=?2 WHERE id=?1", params![w.id, e.to_string()])?; return Ok(()) }
    };
    let t = c.transaction()?;
    // The user may have stopped following it in the meantime.
    if t.execute("UPDATE watches SET checked_at=?2, problem='' WHERE id=?1", params![w.id, now()])? == 1 {
        for x in list {
            let key = if x.id.is_empty() { squash(&x.title) } else { x.id.clone() };
            t.execute("INSERT OR IGNORE INTO watch_hits(watch_id,key,work,found_at,seen) VALUES(?1,?2,?3,?4,?5)",
                params![w.id, key, serde_json::to_string(&x)?, now(), w.checked_at.is_none()])?;
        }
    }
    t.commit()?;
    Ok(())
}

/// Everything followed, with what is new and the latest of what was known.
pub fn overview(app: &App) -> Result<Value> {
    let c = app.db();
    let mut out = vec![];
    for w in watches(&c)? {
        let list = |seen: bool, limit: i64| -> Result<Vec<Work>> {
            let mut s = c.prepare("SELECT work FROM watch_hits WHERE watch_id=?1 AND seen=?2 ORDER BY json_extract(work,'$.date') DESC LIMIT ?3")?;
            let v = s.query_map(params![w.id, seen, limit], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(v.iter().filter_map(|x| serde_json::from_str(x).ok()).collect())
        };
        let new: i64 = c.query_row("SELECT COUNT(*) FROM watch_hits WHERE watch_id=?1 AND seen=0", [w.id], |r| r.get(0))?;
        out.push(json!({"id": w.id, "kind": w.kind, "target": w.target, "label": w.label, "checked": w.checked_at, "problem": w.problem,
            "new_count": new, "new": list(false, 100)?, "earlier": list(true, 10)?}));
    }
    Ok(json!({"watches": out, "published": published_list(&c)?, "checking": app.checking.load(Ordering::SeqCst)}))
}

/// The short version for the library page.
pub fn brief(app: &App) -> Result<Value> {
    let c = app.db();
    let new: i64 = c.query_row("SELECT COUNT(DISTINCT key) FROM watch_hits WHERE seen=0", [], |r| r.get(0))?;
    let following: i64 = c.query_row("SELECT COUNT(*) FROM watches", [], |r| r.get(0))?;
    Ok(json!({"new": new, "following": following, "published": published_list(&c)?, "checking": app.checking.load(Ordering::SeqCst)}))
}

// ---- preprints that have been published ----

fn published_list(c: &Connection) -> Result<Vec<Value>> {
    let mut s = c.prepare("SELECT p.id, p.work, e.data FROM extras e JOIN papers p ON p.id=e.paper_id WHERE e.kind='published' ORDER BY p.id")?;
    let rows = s.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows.into_iter().filter_map(|(id, w, d)| {
        let (w, d): (Work, Value) = (serde_json::from_str(&w).ok()?, serde_json::from_str(&d).ok()?);
        d["work"].is_object().then(|| json!({"id": id, "title": w.title, "venue": d["work"]["venue"], "year": d["work"]["year"]}))
    }).collect())
}

/// The published version of a preprint in the library, looked up at most once a week. Null when there is none.
pub async fn published(app: &App, p: &Paper) -> Result<Value> {
    if !p.matched || !p.work.is_preprint() { return Ok(Value::Null) }
    let old = db::extra(&app.db(), p.id, "published")?;
    if let Some(o) = &old && now() - o["at"].as_i64().unwrap_or(0) < PUBLISHED_EVERY { return Ok(o["work"].clone()) }
    let kept = old.as_ref().and_then(|o| o["kept"].as_str()).unwrap_or("").to_string();
    let w = find(app, &p.work).await?.filter(|w| ident(w) != kept);
    let v = json!({"at": now(), "kept": kept, "work": w});
    // The paper may have been removed or changed while asking.
    let c = app.db();
    if db::get(&c, p.id).is_ok_and(|n| n.work.same_as(&p.work)) { db::set_extra(&c, p.id, "published", &v)? }
    Ok(v["work"].clone())
}

fn ident(w: &Work) -> String { if w.doi.is_empty() { w.id.clone() } else { w.doi.clone() } }
fn is_published(w: &Work) -> bool { !w.is_preprint() && !w.venue.is_empty() }

/// The same title, an author in common, and not older than the preprint.
fn same_study(pre: &Work, w: &Work) -> bool {
    let last = |w: &Work| w.authors.iter().filter_map(|a| a.name.split_whitespace().last().map(squash)).collect::<HashSet<_>>();
    squash(&pre.title) == squash(&w.title) && !last(pre).is_disjoint(&last(w))
        && match (pre.year, w.year) { (Some(a), Some(b)) => b >= a - 1, _ => true }
}

async fn find(app: &App, pre: &Work) -> Result<Option<Work>> {
    let mut problem = None;
    // OpenAlex often adds the published version to the preprint's own record.
    if !pre.id.is_empty() {
        match openalex::by_id(app, &pre.id).await { Ok(Some(w)) if is_published(&w) => return Ok(Some(w)), Ok(_) => {}, Err(e) => problem = Some(e) }
    }
    // The authors on arXiv, or the preprint server through Crossref, may name the DOI.
    let named = if !pre.arxiv.is_empty() { arxiv::entry(app, &pre.arxiv).await.map(|e| e.map(|e| e.work.doi).filter(|d| !d.starts_with("10.48550/"))) }
        else { crossref::published_as(app, &pre.doi).await };
    match named {
        Ok(Some(d)) if d != pre.doi => match openalex::by_doi(app, &d).await { Ok(Some(w)) if is_published(&w) => return Ok(Some(w)), Ok(_) => {}, Err(e) => problem = Some(e) },
        Ok(_) => {}
        Err(e) => problem = Some(e),
    }
    match openalex::search(app, &pre.title, 8).await {
        Ok(l) => if let Some(w) = l.into_iter().find(|w| w.id != pre.id && is_published(w) && same_study(pre, w)) { return Ok(openalex::by_id(app, &w.id).await?.or(Some(w))) },
        Err(e) => problem = Some(e),
    }
    match problem { Some(e) => Err(e), None => Ok(None) }
}

/// Switch the library's record to the published version. The PDF, notes, chat and citation key stay.
pub fn use_published(c: &Connection, id: i64) -> Result<()> {
    let p = db::get(c, id)?;
    let v = db::extra(c, id, "published")?.map(|e| e["work"].clone()).filter(Value::is_object).ok_or_else(|| anyhow!("No published version is known for this paper"))?;
    let mut w: Work = serde_json::from_value(v)?;
    if w.arxiv.is_empty() { w.arxiv = p.work.arxiv.clone() }
    if w.abstract_text.is_empty() { w.abstract_text = p.work.abstract_text.clone() }
    if db::works(c)?.iter().any(|(i, x)| *i != id && ((!w.id.is_empty() && x.id == w.id) || (!w.doi.is_empty() && x.doi == w.doi))) {
        bail!("The published version is already in your library as a paper of its own. Remove one of the two.")
    }
    db::set_work(c, id, &w)
}

/// Keep the preprint, and don't offer this published version again.
pub fn keep_preprint(c: &Connection, id: i64) -> Result<()> {
    let Some(e) = db::extra(c, id, "published")? else { return Ok(()) };
    let w: Work = serde_json::from_value(e["work"].clone()).unwrap_or_default();
    db::set_extra(c, id, "published", &json!({"at": now(), "kept": ident(&w), "work": null}))
}

// ---- checking ----

/// Papers saved by an older version have no volume or pages yet. They are needed for citations.
async fn fill_in(app: &App) -> Result<()> {
    let old: Vec<(i64, Work)> = db::works(&app.db())?.into_iter()
        .filter(|(_, w)| !w.id.is_empty() && !w.is_preprint() && w.volume.is_empty() && w.pages.is_empty()).collect();
    if old.is_empty() { return Ok(()) }
    let got = openalex::batch(app, "openalex", &old.iter().map(|x| x.1.id.clone()).collect::<Vec<_>>()).await?;
    let c = app.db();
    for (id, mut w) in old {
        let Some(n) = got.iter().find(|n| n.id == w.id && !(n.volume.is_empty() && n.pages.is_empty())) else { continue };
        (w.volume, w.issue, w.pages) = (n.volume.clone(), n.issue.clone(), n.pages.clone());
        // Only if the record is still the one that was looked up.
        if db::get(&c, id).is_ok_and(|p| p.work.id == w.id) { db::patch_work(&c, id, &w)? }
    }
    Ok(())
}

/// Look for news on everything, or only on what is due. One check runs at a time.
pub async fn check(app: &App, all: bool) -> Result<()> {
    if app.checking.swap(true, Ordering::SeqCst) { return Ok(()) }
    let r = check_now(app, all).await;
    app.checking.store(false, Ordering::SeqCst);
    crate::cite::sync(app);
    r
}

async fn check_now(app: &App, all: bool) -> Result<()> {
    let list = watches(&app.db())?;
    for w in list.iter().filter(|w| all || w.checked_at.is_none_or(|t| now() - t > EVERY)) { check_one(app, w).await? }
    fill_in(app).await?;
    let pre: Vec<i64> = db::works(&app.db())?.into_iter().filter(|(_, w)| w.is_preprint()).map(|x| x.0).collect();
    for id in pre {
        let Ok(p) = db::get(&app.db(), id) else { continue };
        if let Err(e) = published(app, &p).await && e.to_string().contains("allowance") { return Err(e) }
    }
    Ok(())
}

/// Check at start, and then now and again for as long as the app is open.
pub async fn keep_checking(app: App) {
    loop {
        if !app.settings().no_auto_check && let Err(e) = check(&app, false).await { eprintln!("Looking for new papers: {e}") }
        tokio::time::sleep(Duration::from_secs(HOUR as u64)).await;
    }
}

/// Which watch, if any, follows this paper or author already.
pub fn following(c: &Connection, kind: &str, target: &str) -> Result<Option<i64>> {
    Ok(c.query_row("SELECT id FROM watches WHERE kind=?1 AND target=?2", params![kind, target], |r| r.get(0)).optional()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Author;
    #[test]
    fn topics_are_safe_in_filters() {
        assert_eq!(topic_words("graph, neural|networks: \"few-shot\""), "graph neural networks few-shot");
        assert_eq!(filter("topic", "a b"), "title_and_abstract.search:a%20b");
    }
    #[test]
    fn published_versions_need_a_shared_author() {
        let w = |n: &str, y| Work { title: "One Good Title".into(), year: Some(y), authors: vec![Author { name: n.into(), ..Default::default() }], ..Default::default() };
        assert!(same_study(&w("A. Smith", 2020), &w("Ann Smith", 2021)));
        assert!(!same_study(&w("A. Smith", 2020), &w("Bo Jones", 2021)));
        assert!(!same_study(&w("A. Smith", 2020), &w("Ann Smith", 2012)));
        assert!(Work { arxiv: "1".into(), ..Default::default() }.is_preprint());
        assert!(!is_published(&Work { venue: "arXiv.org".into(), ..Default::default() }));
        assert!(is_published(&Work { venue: "Nature".into(), arxiv: "1".into(), ..Default::default() }));
    }
}
