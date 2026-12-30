//! A second screener for a systematic review: sharing the records as a file,
//! taking in the colleague's decisions, how far the two agree, and settling
//! where they don't.

use crate::{model::Work, review::{self, Decision}};
use anyhow::{Result, anyhow, bail};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

/// The records of a review as a file for a colleague. With a name, the decisions made here go along.
pub fn share(c: &Connection, id: i64, reviewer: Option<&str>) -> Result<String> {
    let (title, question, uid, copy): (String, String, String, String) = c.query_row("SELECT title,question,uid,copy FROM reviews WHERE id=?1", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .optional()?.ok_or_else(|| anyhow!("That review doesn't exist"))?;
    let name = reviewer.map(str::trim);
    if name == Some("") { bail!("Type your name, so your colleague can tell whose decisions these are") }
    let mut s = c.prepare("SELECT i.uid,i.work,i.source,i.kind,i.dup_of,d.uid,i.screen,i.full,i.reason,i.note FROM review_items i LEFT JOIN review_items d ON d.id=i.dup_of WHERE i.review_id=?1 ORDER BY i.id")?;
    let mut out = vec![];
    let mut q = s.query([id])?;
    while let Some(r) = q.next()? {
        let by_hand = r.get::<_, Option<i64>>(4)? == Some(0);
        let mut v = json!({"uid": r.get::<_, String>(0)?, "work": serde_json::from_str::<Value>(&r.get::<_, String>(1)?)?, "source": r.get::<_, String>(2)?, "kind": r.get::<_, String>(3)?, "dup_of": r.get::<_, Option<String>>(5)?});
        if name.is_some() {
            for (k, i) in [("screen", 6), ("full", 7), ("reason", 8), ("note", 9)] { v[k] = json!(r.get::<_, String>(i)?) }
            v["marked_duplicate"] = json!(by_hand);
        }
        out.push(v);
    }
    if out.is_empty() { bail!("Import some records first") }
    Ok(json!({"app": "papercow", "kind": "review", "format": 1, "uid": uid, "copy": copy, "title": title, "question": question, "reviewer": name, "records": out}).to_string())
}

#[derive(Deserialize)]
struct Shared { app: String, kind: String, format: u64, uid: String, copy: String, title: String, #[serde(default)] question: String, reviewer: Option<String>, records: Vec<Record> }
#[derive(Deserialize)]
struct Record {
    uid: String, work: Work, source: String, kind: String, dup_of: Option<String>,
    #[serde(default)] screen: String, #[serde(default)] full: String, #[serde(default)] reason: String, #[serde(default)] note: String, #[serde(default)] marked_duplicate: bool,
}

/// Open a colleague's file. The first time it becomes a review to screen; after
/// that it brings new records, and their decisions when they are in it.
pub fn import(c: &mut Connection, bytes: &[u8]) -> Result<Value> {
    let f: Shared = serde_json::from_slice(bytes).map_err(|_| anyhow!("That file is not a shared PaperCow review"))?;
    if f.app != "papercow" || f.kind != "review" { bail!("That file is not a shared PaperCow review") }
    if f.format > 1 { bail!("This file was made by a newer PaperCow. Update PaperCow first.") }
    if f.uid.is_empty() || f.copy.is_empty() || f.records.iter().any(|r| r.uid.is_empty() || !matches!(r.kind.as_str(), "database" | "register" | "other")
        || !matches!(r.screen.as_str(), "" | "include" | "exclude") || !matches!(r.full.as_str(), "" | "include" | "exclude" | "missing")) { bail!("That file is damaged") }
    let mine: Option<(i64, String, String, String)> = c.query_row("SELECT id,copy,second_copy,second_name FROM reviews WHERE uid=?1", [&f.uid], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).optional()?;
    if mine.as_ref().is_some_and(|m| m.1 == f.copy) { bail!("This file comes from this same copy of the review. Import the one your colleague sent you.") }
    if let Some(m) = mine.as_ref().filter(|m| f.reviewer.is_some() && !m.2.is_empty() && m.2 != f.copy) { bail!("This review already has a second screener, {}. Remove their decisions first.", m.3) }

    let t = c.transaction()?;
    let created = mine.is_none();
    let id = match mine {
        Some(m) => m.0,
        None => {
            let title = if f.title.trim().is_empty() { "Shared review" } else { f.title.trim() };
            let id = review::create(&t, title, &f.question)?;
            t.execute("UPDATE reviews SET uid=?2 WHERE id=?1", params![id, f.uid])?;
            id
        }
    };
    let mut ids: HashMap<String, i64> = t.prepare("SELECT uid,id FROM review_items WHERE review_id=?1")?.query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
    let mut fresh = HashSet::new();
    for r in &f.records {
        if ids.contains_key(&r.uid) { continue }
        // Undecided, so that the two screen independently.
        let screen = if r.kind == "other" { "include" } else { "" };
        t.execute("INSERT INTO review_items(review_id,uid,work,source,kind,screen) VALUES(?1,?2,?3,?4,?5,?6)", params![id, r.uid, serde_json::to_string(&r.work)?, r.source, r.kind, screen])?;
        ids.insert(r.uid.clone(), t.last_insert_rowid());
        fresh.insert(r.uid.as_str());
    }
    // Repeats that were spotted in the sender's copy. Those already here keep what was decided about them.
    for r in f.records.iter().filter(|r| fresh.contains(r.uid.as_str())) {
        if let Some(d) = r.dup_of.as_ref().and_then(|d| ids.get(d)).filter(|d| **d != ids[&r.uid]) { t.execute("UPDATE review_items SET dup_of=?2 WHERE id=?1", params![ids[&r.uid], d])?; }
    }
    let theirs = if let (false, Some(name)) = (created, &f.reviewer) {
        t.execute("UPDATE reviews SET second_copy=?2, second_name=?3, second_at=?4 WHERE id=?1", params![id, f.copy, name.trim(), crate::http::now()])?;
        for r in &f.records {
            let screen = if r.marked_duplicate { "duplicate" } else { &r.screen };
            // Only their answers are replaced. What has been settled stays settled.
            t.execute("INSERT INTO review_second(item_id,screen,full,reason,note) VALUES(?1,?2,?3,?4,?5) ON CONFLICT(item_id) DO UPDATE SET screen=excluded.screen, full=excluded.full, reason=excluded.reason, note=excluded.note",
                params![ids[&r.uid], screen, r.full, r.reason, r.note])?;
        }
        true
    } else { false };
    t.commit()?;
    Ok(json!({"id": id, "created": created, "added": fresh.len(), "decisions": theirs, "held_back": created && f.reviewer.is_some()}))
}

/// Take the second screener's decisions out again. Ones already settled stay as they were settled.
pub fn forget(c: &Connection, id: i64) -> Result<()> {
    c.execute("DELETE FROM review_second WHERE item_id IN (SELECT id FROM review_items WHERE review_id=?1)", [id])?;
    c.execute("UPDATE reviews SET second_copy='', second_name='', second_at=NULL WHERE id=?1", [id])?;
    Ok(())
}

/// How two people sorted the same records into include and exclude.
#[derive(Default, Debug, PartialEq)]
struct Table { both_in: usize, both_out: usize, only_first: usize, only_second: usize }
impl Table {
    fn count(&mut self, a: &str, b: &str) {
        match (a, b) { ("include", "include") => self.both_in += 1, ("exclude", "exclude") => self.both_out += 1, ("include", "exclude") => self.only_first += 1, ("exclude", "include") => self.only_second += 1, _ => {} }
    }
    fn json(&self) -> Value {
        let n = self.both_in + self.both_out + self.only_first + self.only_second;
        let agree = self.both_in + self.both_out;
        json!({"n": n, "agree": agree, "both_in": self.both_in, "both_out": self.both_out, "only_first": self.only_first, "only_second": self.only_second, "kappa": self.kappa()})
    }
    /// Cohen's kappa. None when chance alone would give full agreement, as when everything was excluded.
    fn kappa(&self) -> Option<f64> {
        let (a, b, c, d) = (self.both_in as f64, self.only_first as f64, self.only_second as f64, self.both_out as f64);
        let n = a + b + c + d;
        if n == 0.0 { return None }
        let chance = ((a + b) * (a + c) + (c + d) * (b + d)) / (n * n);
        (chance < 1.0 - 1e-12).then(|| ((a + d) / n - chance) / (1.0 - chance))
    }
}

struct Conflict { item: i64, stage: &'static str, mine: String, mine_why: String, theirs: String, their_why: String, note: String }

/// Agreement on the decisions made before anything was settled, and what is left to settle.
fn compare(c: &Connection, id: i64) -> Result<(Table, Table, Vec<Conflict>)> {
    let (mut screen, mut full, mut open) = (Table::default(), Table::default(), vec![]);
    let mut s = c.prepare("SELECT i.id,i.kind,i.screen,i.full,i.reason,s.screen,s.full,s.reason,s.note,s.first_screen,s.first_full,s.settled_screen,s.settled_full
        FROM review_second s JOIN review_items i ON i.id=s.item_id WHERE i.review_id=?1 AND i.dup_of IS NULL ORDER BY i.id")?;
    let mut q = s.query([id])?;
    while let Some(r) = q.next()? {
        let t = |i: usize| r.get::<_, String>(i);
        let (item, now_screen, now_full, their_screen, their_full) = (r.get(0)?, t(2)?, t(3)?, t(5)?, t(6)?);
        let my_screen = r.get::<_, Option<String>>(9)?.unwrap_or_else(|| now_screen.clone());
        let my_full = r.get::<_, Option<String>>(10)?.unwrap_or_else(|| now_full.clone());
        let conflict = |stage, mine: &str, theirs: &str| -> rusqlite::Result<Conflict> { Ok(Conflict { item, stage, mine: mine.into(), mine_why: if stage == "full" { t(4)? } else { String::new() }, theirs: theirs.into(), their_why: if stage == "full" { t(7)? } else { String::new() }, note: t(8)? }) };
        // Records found by other methods were never screened by title.
        if t(1)? != "other" { screen.count(&my_screen, &their_screen) }
        full.count(&my_full, &their_full);
        if !now_screen.is_empty() && !their_screen.is_empty() && now_screen != their_screen && !r.get::<_, bool>(11)? { open.push(conflict("screen", &now_screen, &their_screen)?) }
        else if !now_full.is_empty() && !their_full.is_empty() && now_full != their_full && !r.get::<_, bool>(12)? { open.push(conflict("full", &now_full, &their_full)?) }
    }
    Ok((screen, full, open))
}

/// Null when there is no second screener.
pub fn summary(c: &Connection, id: i64) -> Result<Value> {
    let who: Option<(String, i64)> = c.query_row("SELECT second_name,second_at FROM reviews WHERE id=?1 AND second_copy<>''", [id], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
    let Some((name, at)) = who else { return Ok(Value::Null) };
    let (screen, full, open) = compare(c, id)?;
    Ok(json!({"name": name, "at": at, "screen": screen.json(), "full": full.json(), "conflicts": open.len()}))
}

/// Up to 100 records the two decided differently, with both answers.
pub fn conflicts(c: &Connection, id: i64) -> Result<Vec<Value>> {
    compare(c, id)?.2.into_iter().take(100).map(|x| {
        let (work, source): (String, String) = c.query_row("SELECT work,source FROM review_items WHERE id=?1", [x.item], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(json!({"id": x.item, "stage": x.stage, "work": serde_json::from_str::<Value>(&work)?, "source": source, "mine": x.mine, "mine_why": x.mine_why, "theirs": x.theirs, "their_why": x.their_why, "their_note": x.note}))
    }).collect()
}

/// Record what the two agreed on after talking. The first answers are kept for the agreement figures.
pub fn settle(c: &mut Connection, id: i64, item: i64, d: &Decision) -> Result<()> {
    let t = c.transaction()?;
    let (screen, full): (String, String) = t.query_row("SELECT i.screen,i.full FROM review_items i JOIN review_second s ON s.item_id=i.id WHERE i.id=?1 AND i.review_id=?2", [item, id], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?.ok_or_else(|| anyhow!("Your colleague hasn't decided on that record"))?;
    let same = match d.stage.as_str() {
        "screen" => { t.execute("UPDATE review_second SET first_screen=COALESCE(first_screen,?2), settled_screen=1 WHERE item_id=?1", params![item, screen])?; screen == d.decision }
        "full" => { t.execute("UPDATE review_second SET first_full=COALESCE(first_full,?2), settled_full=1 WHERE item_id=?1", params![item, full])?; full == d.decision && d.reason.trim().is_empty() }
        _ => bail!("Unknown decision"),
    };
    // Repeating the same screening answer would wipe the full-text decision after it.
    if !same {
        if d.decision == "duplicate" { review::decide(&t, id, item, &Decision { stage: "duplicate".into(), decision: "duplicate".into(), ..Default::default() })? }
        else if d.decision.is_empty() { bail!("Choose what you agreed on") } else { review::decide(&t, id, item, d)? }
    }
    t.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;
    #[test]
    fn kappa_matches_the_textbook() {
        let k = |a, b, c, d| Table { both_in: a, only_first: b, only_second: c, both_out: d }.kappa();
        assert!((k(20, 5, 10, 15).unwrap() - 0.4).abs() < 1e-9);
        assert!((k(45, 15, 25, 15).unwrap() - 0.1304).abs() < 1e-4);
        assert_eq!(k(5, 0, 0, 5), Some(1.0));
        assert_eq!(k(0, 0, 0, 9), None);
        assert_eq!(k(0, 0, 0, 0), None);
    }

    #[test]
    fn two_people_screen_the_same_records() {
        let (ta, tb) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (mut a, mut b) = (db::open(ta.path()).unwrap(), db::open(tb.path()).unwrap());
        let w = |n: usize| Work { title: format!("A study with number {n} in its title"), doi: format!("10.1000/{n}"), ..Default::default() };
        let r = review::create(&a, "Sleep", "Q").unwrap();
        review::add(&mut a, r, &[w(1), w(2), w(3), w(4), w(1)], "PubMed", "database").unwrap();
        let own = share(&a, r, None).unwrap();
        assert!(import(&mut a, own.as_bytes()).is_err(), "one's own file");
        assert!(share(&a, r, Some(" ")).is_err(), "decisions need a name");

        let d = |s: &str, x: &str, why: &str| Decision { stage: s.into(), decision: x.into(), reason: why.into(), ..Default::default() };
        let ids = |c: &Connection, r: i64| review::items(c, r, "screen", 0).unwrap().iter().map(|i| i["id"].as_i64().unwrap()).collect::<Vec<_>>();
        let mine = ids(&a, r);
        for (i, x) in mine.iter().zip(["include", "include", "exclude", "exclude"]) { review::decide(&a, r, *i, &d("screen", x, "")).unwrap() }
        review::decide(&a, r, mine[0], &d("full", "include", "")).unwrap();

        let got = import(&mut b, share(&a, r, Some("Ann")).unwrap().as_bytes()).unwrap();
        assert_eq!((&got["created"], &got["held_back"]), (&json!(true), &json!(true)), "Ann's decisions stay hidden");
        let rb = got["id"].as_i64().unwrap();
        let theirs = ids(&b, rb);
        assert_eq!(theirs.len(), 4, "undecided, and the repeat is still a repeat");
        for (i, x) in theirs.iter().zip(["include", "exclude", "exclude"]) { review::decide(&b, rb, *i, &d("screen", x, "")).unwrap() }
        review::decide(&b, rb, theirs[0], &d("full", "exclude", "Wrong population")).unwrap();
        review::decide(&b, rb, theirs[3], &d("duplicate", "duplicate", "")).unwrap();

        let back = share(&b, rb, Some("Bo")).unwrap();
        assert_eq!(import(&mut a, back.as_bytes()).unwrap()["decisions"], true);
        let s = summary(&a, r).unwrap();
        assert_eq!((&s["name"], &s["conflicts"], &s["screen"]["n"], &s["screen"]["agree"]), (&json!("Bo"), &json!(3), &json!(3), &json!(2)), "{s}");
        let kappa = s["screen"]["kappa"].clone();
        let open = conflicts(&a, r).unwrap();
        assert_eq!(open.iter().map(|x| x["stage"].as_str().unwrap()).collect::<Vec<_>>(), ["full", "screen", "screen"]);
        assert_eq!((&open[0]["their_why"], &open[2]["theirs"]), (&json!("Wrong population"), &json!("duplicate")));

        settle(&mut a, r, mine[1], &d("screen", "exclude", "")).unwrap();
        assert!(settle(&mut a, r, mine[0], &d("full", "exclude", "")).is_err(), "still needs a reason");
        assert_eq!(summary(&a, r).unwrap()["conflicts"], 2, "a failed one stays open");
        settle(&mut a, r, mine[0], &d("full", "include", "")).unwrap();
        settle(&mut a, r, mine[3], &d("screen", "exclude", "")).unwrap();
        import(&mut a, back.as_bytes()).unwrap();
        let s = summary(&a, r).unwrap();
        assert_eq!((&s["conflicts"], &s["screen"]["kappa"]), (&json!(0), &kappa), "settling changes neither the agreement nor comes undone: {s}");
        assert_eq!(review::included(&a, r).unwrap().len(), 1);

        // Records added later reach the colleague without touching their decisions.
        review::add(&mut a, r, &[w(9)], "Scopus", "database").unwrap();
        let got = import(&mut b, share(&a, r, None).unwrap().as_bytes()).unwrap();
        assert_eq!((&got["created"], &got["added"], &got["decisions"]), (&json!(false), &json!(1), &json!(false)));
        assert_eq!(ids(&b, rb).len(), 1);
        forget(&a, r).unwrap();
        assert!(summary(&a, r).unwrap().is_null());
        assert!(import(&mut a, b"{}").is_err());
    }
}
