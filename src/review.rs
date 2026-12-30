//! Systematic reviews: records brought in from database searches, screened
//! in two stages with reasons, and the numbers for a PRISMA 2020 flow diagram.
//! Every number is counted from the records, so they always add up.

use crate::{db, http::now, ids, model::{Author, Work, squash}, sources::plain};
use anyhow::{Result, anyhow, bail};
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};

// ---- reading exported search results ----

/// Records from a RIS, PubMed (.nbib) or BibTeX file.
pub fn read(bytes: &[u8]) -> Result<Vec<Work>> {
    let t = String::from_utf8_lossy(bytes);
    let t = t.trim_start_matches('\u{feff}').replace("\r\n", "\n").replace('\r', "\n");
    let mut v = tagged(&t);
    if v.is_empty() { v = bibtex(&t) }
    if v.is_empty() { bail!("No records found in that file. Export your search results as RIS, PubMed or BibTeX and try again.") }
    Ok(v)
}

/// "TY  - JOUR" (RIS) and "PMID- 123" (PubMed) lines.
fn tag_line(l: &str) -> Option<(&str, &str)> {
    let (k, v) = l.split_once('-')?;
    let tag = k.trim_end();
    let ok = (2..=4).contains(&tag.len()) && k.len() >= 4 && k.len() <= 6 && tag.starts_with(|c: char| c.is_ascii_uppercase()) && tag.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit());
    ok.then(|| (tag, v.trim()))
}

fn tagged(t: &str) -> Vec<Work> {
    let (mut out, mut cur): (Vec<Work>, Vec<(String, String)>) = (vec![], vec![]);
    for l in t.lines() {
        match tag_line(l) {
            Some((k, v)) => {
                if matches!(k, "TY" | "PMID" | "ER") { out.extend(from_tags(&std::mem::take(&mut cur))) }
                if k != "ER" { cur.push((k.into(), v.into())) }
            }
            None => if let Some(last) = cur.last_mut().filter(|_| !l.trim().is_empty()) { last.1 += " "; last.1 += l.trim() },
        }
    }
    out.extend(from_tags(&cur));
    out
}

fn year_in(t: &str) -> Option<i32> {
    let b = t.as_bytes();
    (0..b.len().saturating_sub(3)).find(|i| b[*i..i + 4].iter().all(u8::is_ascii_digit) && (*i == 0 || !b[i - 1].is_ascii_digit()) && b.get(i + 4).is_none_or(|c| !c.is_ascii_digit()))
        .and_then(|i| t[i..i + 4].parse().ok()).filter(|y| (1500..2200).contains(y))
}

fn from_tags(tags: &[(String, String)]) -> Option<Work> {
    // The first tag must open a record, or this is not such a file.
    if !tags.first().is_some_and(|t| t.0 == "TY" || t.0 == "PMID") { return None }
    let get = |ks: &[&str]| ks.iter().find_map(|k| tags.iter().find(|t| t.0 == *k && !t.1.is_empty())).map(|t| t.1.clone()).unwrap_or_default();
    let all = |k: &str| tags.iter().filter(|t| t.0 == k && !t.1.is_empty()).map(|t| t.1.clone()).collect::<Vec<_>>();
    let pubmed = tags[0].0 == "PMID";
    let title = plain(&get(&["TI", "T1"]));
    if title.is_empty() { return None }
    let names = ["FAU", "AU", "A1"].iter().map(|k| all(k)).find(|v| !v.is_empty()).unwrap_or_default();
    let doi = if pubmed { all("LID").into_iter().chain(all("AID")).find(|x| x.ends_with("[doi]")).unwrap_or_default() } else { get(&["DO"]) };
    let doi = ids::find_doi(&doi).unwrap_or_default();
    let landing = if !doi.is_empty() { format!("https://doi.org/{doi}") } else if pubmed { format!("https://pubmed.ncbi.nlm.nih.gov/{}/", get(&["PMID"])) } else { get(&["UR"]) };
    let ty = get(&["TY"]);
    Some(Work {
        year: year_in(&get(&["PY", "Y1", "DP", "DA"])),
        venue: plain(&get(&["JT", "T2", "JF", "JO", "BT", "TA"])),
        venue_type: match ty.as_str() { "CONF" | "CPAPER" => "conference", "JOUR" => "journal", _ if pubmed => "journal", _ => "" }.into(),
        volume: get(&["VL", "VI"]), issue: get(&["IS", "IP"]),
        pages: match (get(&["SP", "PG"]), get(&["EP"])) { (a, b) if a.is_empty() || b.is_empty() || a.contains('-') => a, (a, b) => format!("{a}-{b}") },
        authors: names.into_iter().map(|n| Author { name: order(&n), ..Default::default() }).collect(),
        abstract_text: plain(&get(&["AB", "N2"])),
        title, doi, landing, ..Default::default()
    })
}

/// "Smith, Ann" -> "Ann Smith", the way the rest of the app writes names.
fn order(n: &str) -> String { match n.split_once(',') { Some((f, g)) => format!("{} {}", g.trim(), f.trim()).trim().into(), None => n.trim().into() } }

fn bibtex(t: &str) -> Vec<Work> {
    let c: Vec<char> = t.chars().collect();
    let (mut out, mut i) = (vec![], 0);
    let skip = |mut i: usize| { while i < c.len() && c[i].is_whitespace() { i += 1 } i };
    while i < c.len() {
        if c[i] != '@' { i += 1; continue }
        let a = i + 1;
        i = a;
        while i < c.len() && c[i].is_ascii_alphabetic() { i += 1 }
        let kind: String = c[a..i].iter().collect::<String>().to_lowercase();
        i = skip(i);
        if kind.is_empty() || c.get(i) != Some(&'{') || matches!(kind.as_str(), "comment" | "string" | "preamble") { continue }
        while i < c.len() && c[i] != ',' && c[i] != '}' { i += 1 }
        let mut f: HashMap<String, String> = HashMap::new();
        while c.get(i) == Some(&',') {
            i = skip(i + 1);
            let a = i;
            while i < c.len() && !matches!(c[i], '=' | ',' | '}') { i += 1 }
            let k = c[a..i].iter().collect::<String>().trim().to_lowercase();
            if c.get(i) != Some(&'=') { break }
            let mut v = String::new();
            loop {
                i = skip(i + 1); // past "=" or "#"
                match c.get(i) {
                    Some(&q) if q == '{' || q == '"' => {
                        let (mut depth, a) = (0, i + 1);
                        i += 1;
                        while i < c.len() {
                            match c[i] {
                                '\\' => i += 1,
                                '"' if q == '"' && depth == 0 => break,
                                '{' => depth += 1,
                                '}' if depth == 0 => break,
                                '}' => depth -= 1,
                                _ => {}
                            }
                            i += 1;
                        }
                        v.extend(&c[a.min(c.len())..i.min(c.len())]);
                        i += 1;
                    }
                    _ => { let a = i; while i < c.len() && !matches!(c[i], ',' | '}' | '#') { i += 1 } v += c[a..i].iter().collect::<String>().trim() }
                }
                i = skip(i);
                if c.get(i) != Some(&'#') { break }
            }
            f.insert(k, v);
        }
        let get = |ks: &[&str]| ks.iter().find_map(|k| f.get(*k)).map(|v| unlatex(v)).unwrap_or_default();
        let title = get(&["title"]);
        if title.is_empty() { continue }
        let doi = f.get("doi").and_then(|d| ids::find_doi(&d.replace("\\_", "_"))).unwrap_or_default();
        out.push(Work {
            arxiv: f.get("eprint").filter(|e| ids::arxiv_from_url(&format!("https://arxiv.org/abs/{e}")).is_some()).cloned().unwrap_or_default(),
            year: year_in(&get(&["year", "date"])), venue: get(&["journal", "journaltitle", "booktitle"]),
            venue_type: match kind.as_str() { "article" => "journal", "inproceedings" | "conference" => "conference", _ => "" }.into(),
            volume: get(&["volume"]), issue: get(&["number", "issue"]), pages: get(&["pages"]).replace('–', "-"),
            authors: f.get("author").map(|a| a.split_whitespace().collect::<Vec<_>>().join(" ")).unwrap_or_default().split(" and ").map(unlatex).filter(|n| !n.is_empty()).map(|n| Author { name: order(&n), ..Default::default() }).collect(),
            abstract_text: get(&["abstract"]),
            landing: if doi.is_empty() { get(&["url"]) } else { format!("https://doi.org/{doi}") },
            title, doi, ..Default::default()
        });
    }
    out
}

/// Braces, accents and escapes out of a BibTeX value.
fn unlatex(v: &str) -> String {
    const ACCENTS: &[(char, &str, &str)] = &[('\'', "aeiouyAEIOUYcnsz", "áéíóúýÁÉÍÓÚÝćńśź"), ('`', "aeiouAEIOU", "àèìòùÀÈÌÒÙ"), ('"', "aeiouyAEIOU", "äëïöüÿÄËÏÖÜ"),
        ('^', "aeiouAEIOU", "âêîôûÂÊÎÔÛ"), ('~', "anoANO", "ãñõÃÑÕ"), ('c', "cCsS", "çÇşŞ"), ('v', "cszrenCSZR", "čšžřěňČŠŽŘ"), ('=', "aeiou", "āēīōū"), ('r', "aA", "åÅ"), ('u', "gGa", "ğĞă"), ('H', "ou", "őű")];
    let c: Vec<char> = v.chars().collect();
    let (mut o, mut i) = (String::new(), 0);
    while i < c.len() {
        if c[i] != '\\' { if !matches!(c[i], '{' | '}') { o.push(if c[i] == '~' { ' ' } else { c[i] }) } i += 1; continue }
        let Some(&m) = c.get(i + 1) else { break };
        // \'e, \'{e}, {\'e}, \v{s}, \c c
        let mut j = i + 2;
        while c.get(j).is_some_and(|x| *x == '{' || *x == ' ') { j += 1 }
        if c.get(j) == Some(&'\\') && c.get(j + 1) == Some(&'i') { j += 1 }
        let letter_mark = m.is_ascii_alphabetic();
        let hit = ACCENTS.iter().find(|a| a.0 == m).filter(|_| !letter_mark || j > i + 2)
            .and_then(|a| c.get(j).and_then(|l| a.1.chars().position(|x| x == *l)).and_then(|p| a.2.chars().nth(p)));
        if let Some(x) = hit { o.push(x); i = j + 1; continue }
        if !letter_mark { o.push(m); i += 2; continue }
        let a = i + 1;
        i = a;
        while i < c.len() && c[i].is_ascii_alphabetic() { i += 1 }
        match c[a..i].iter().collect::<String>().as_str() { "ss" => o.push('ß'), "o" => o.push('ø'), "O" => o.push('Ø'), "l" => o.push('ł'), "L" => o.push('Ł'), "ae" => o.push('æ'), "aa" => o.push('å'), "i" => o.push('i'), _ => {} }
    }
    o.replace("---", "—").replace("--", "–").split_whitespace().collect::<Vec<_>>().join(" ")
}

// ---- spotting duplicates ----

type Titled = (i64, Option<i32>, String, String);
#[derive(Default)]
struct Seen { doi: HashMap<String, i64>, title: HashMap<String, Vec<Titled>> }

fn first_author(w: &Work) -> String { w.authors.first().and_then(|a| a.name.split_whitespace().max_by_key(|x| x.len())).map(squash).unwrap_or_default() }

impl Seen {
    /// The same DOI; or the same title, within a year, by the same first author.
    fn find(&self, w: &Work) -> Option<i64> {
        if let Some(i) = self.doi.get(&w.doi).filter(|_| !w.doi.is_empty()) { return Some(*i) }
        let t = squash(&w.title);
        if t.len() <= 12 { return None }
        let who = first_author(w);
        self.title.get(&t)?.iter().find(|(_, y, a, d)| {
            let years = match (y, w.year) { (Some(a), Some(b)) => (a - b).abs() <= 1, _ => true };
            // Two DOIs mean two publications, unless one is a preprint of the other.
            let dois = d.is_empty() || w.doi.is_empty() || d.starts_with("10.48550/") || w.doi.starts_with("10.48550/") || d.starts_with("10.1101/") || w.doi.starts_with("10.1101/");
            years && dois && (a.is_empty() || who.is_empty() || *a == who)
        }).map(|x| x.0)
    }
    fn add(&mut self, id: i64, w: &Work) {
        if !w.doi.is_empty() { self.doi.entry(w.doi.clone()).or_insert(id); }
        self.title.entry(squash(&w.title)).or_default().push((id, w.year, first_author(w), w.doi.clone()));
    }
    fn of(c: &Connection, review: i64) -> Result<Self> {
        let mut s = c.prepare("SELECT id,work FROM review_items WHERE review_id=?1 AND dup_of IS NULL ORDER BY id")?;
        let mut out = Seen::default();
        for r in s.query_map([review], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))? { let (id, w) = r?; out.add(id, &serde_json::from_str(&w)?) }
        Ok(out)
    }
}

// ---- reviews ----

pub fn list(c: &Connection) -> Result<Vec<Value>> {
    let mut s = c.prepare("SELECT id,title,question,(SELECT COUNT(*) FROM review_items i WHERE i.review_id=r.id) FROM reviews r ORDER BY at DESC, id DESC")?;
    Ok(s.query_map([], |r| Ok(json!({"id": r.get::<_, i64>(0)?, "title": r.get::<_, String>(1)?, "question": r.get::<_, String>(2)?, "records": r.get::<_, i64>(3)?})))?.collect::<rusqlite::Result<_>>()?)
}

fn title_ok(t: &str) -> Result<&str> { let t = t.trim(); if t.is_empty() { bail!("Give the review a title") } Ok(t) }

pub fn create(c: &Connection, title: &str, question: &str) -> Result<i64> {
    c.execute("INSERT INTO reviews(title,question,at,uid,copy) VALUES(?1,?2,?3,lower(hex(randomblob(12))),lower(hex(randomblob(12))))", params![title_ok(title)?, question.trim(), now()])?;
    Ok(c.last_insert_rowid())
}
pub fn rename(c: &Connection, id: i64, title: &str, question: &str) -> Result<()> {
    c.execute("UPDATE reviews SET title=?2, question=?3 WHERE id=?1", params![id, title_ok(title)?, question.trim()])?;
    Ok(())
}
pub fn delete(c: &Connection, id: i64) -> Result<()> { c.execute("DELETE FROM reviews WHERE id=?1", [id])?; Ok(()) }

fn head(c: &Connection, id: i64) -> Result<(String, String)> {
    c.query_row("SELECT title,question FROM reviews WHERE id=?1", [id], |r| Ok((r.get(0)?, r.get(1)?))).optional()?.ok_or_else(|| anyhow!("That review doesn't exist"))
}

/// Add records found in one place. Repeats are kept, marked as duplicates, so they can be counted and undone.
pub fn add(c: &mut Connection, review: i64, works: &[Work], source: &str, kind: &str) -> Result<Value> {
    head(c, review)?;
    let source = source.trim();
    if source.is_empty() { bail!("Say where these records come from, such as PubMed") }
    if !matches!(kind, "database" | "register" | "other") { bail!("Unknown kind of source") }
    let mut seen = Seen::of(c, review)?;
    let t = c.transaction()?;
    let mut dups = 0;
    for w in works {
        let dup = seen.find(w);
        // Records found by other methods were picked by hand, so PRISMA doesn't have them screened by title.
        let screen = if kind == "other" { "include" } else { "" };
        t.execute("INSERT INTO review_items(review_id,work,source,kind,dup_of,screen,uid) VALUES(?1,?2,?3,?4,?5,?6,lower(hex(randomblob(12))))", params![review, serde_json::to_string(w)?, source, kind, dup, screen])?;
        if dup.is_some() { dups += 1 } else { seen.add(t.last_insert_rowid(), w) }
    }
    t.commit()?;
    Ok(json!({"added": works.len(), "duplicates": dups}))
}

/// Take back an import. Records that were duplicates of the removed ones are looked at again.
pub fn remove_source(c: &mut Connection, review: i64, source: &str, kind: &str) -> Result<()> {
    let t = c.transaction()?;
    t.execute("DELETE FROM review_items WHERE review_id=?1 AND source=?2 AND kind=?3", params![review, source, kind])?;
    let orphans: Vec<(i64, String)> = t.prepare("SELECT id,work FROM review_items WHERE review_id=?1 AND dup_of>0 AND dup_of NOT IN (SELECT id FROM review_items) ORDER BY id")?
        .query_map([review], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
    let mut seen = Seen::of(&t, review)?;
    for (id, w) in orphans {
        let w: Work = serde_json::from_str(&w)?;
        let dup = seen.find(&w);
        t.execute("UPDATE review_items SET dup_of=?2 WHERE id=?1", params![id, dup])?;
        if dup.is_none() { seen.add(id, &w) }
    }
    t.commit()?;
    Ok(())
}

#[derive(Deserialize, Default)]
pub struct Decision {
    /// "screen" (title and abstract), "full" (full text), "duplicate" or "note".
    pub stage: String,
    #[serde(default)] pub decision: String,
    #[serde(default)] pub reason: String,
    #[serde(default)] pub note: String,
}

/// Record a decision. An empty one takes the earlier decision back.
pub fn decide(c: &Connection, review: i64, item: i64, d: &Decision) -> Result<()> {
    let (x, reason) = (d.decision.as_str(), d.reason.trim());
    let n = match d.stage.as_str() {
        "screen" if matches!(x, "" | "include" | "exclude") => c.execute("UPDATE review_items SET screen=?3, full='', reason='' WHERE id=?1 AND review_id=?2 AND dup_of IS NULL", params![item, review, x])?,
        "full" if matches!(x, "" | "include" | "exclude" | "missing") => {
            if x == "exclude" && reason.is_empty() { bail!("Give a reason. PRISMA asks for one for every report excluded at full text.") }
            c.execute("UPDATE review_items SET full=?3, reason=?4 WHERE id=?1 AND review_id=?2 AND dup_of IS NULL AND screen='include'", params![item, review, x, if x == "exclude" { reason } else { "" }])?
        }
        // 0: marked by hand, with no particular original.
        "duplicate" => c.execute("UPDATE review_items SET dup_of=?3 WHERE id=?1 AND review_id=?2", params![item, review, (x == "duplicate").then_some(0)])?,
        "note" => c.execute("UPDATE review_items SET note=?3 WHERE id=?1 AND review_id=?2", params![item, review, d.note.trim()])?,
        _ => bail!("Unknown decision"),
    };
    if n == 0 { bail!("That record can't take this decision now. Reload the page.") }
    Ok(())
}

fn condition(view: &str) -> Result<&'static str> {
    Ok(match view {
        "screen" => "dup_of IS NULL AND screen=''",
        "full" => "dup_of IS NULL AND screen='include' AND full=''",
        "included" => "dup_of IS NULL AND full='include'",
        "excluded" => "dup_of IS NULL AND (screen='exclude' OR full IN ('exclude','missing'))",
        "duplicates" => "dup_of IS NOT NULL",
        _ => bail!("Unknown list"),
    })
}

fn item(r: &Row) -> rusqlite::Result<Value> {
    Ok(json!({"id": r.get::<_, i64>(0)?, "work": serde_json::from_str::<Value>(&r.get::<_, String>(1)?).unwrap_or_default(), "source": r.get::<_, String>(2)?, "kind": r.get::<_, String>(3)?,
        "screen": r.get::<_, String>(4)?, "full": r.get::<_, String>(5)?, "reason": r.get::<_, String>(6)?, "note": r.get::<_, String>(7)?}))
}
const COLS: &str = "id,work,source,kind,screen,full,reason,note";

pub fn items(c: &Connection, review: i64, view: &str, offset: i64) -> Result<Vec<Value>> {
    let mut s = c.prepare(&format!("SELECT {COLS} FROM review_items WHERE review_id=?1 AND {} ORDER BY id LIMIT 50 OFFSET ?2", condition(view)?))?;
    Ok(s.query_map([review, offset.max(0)], item)?.collect::<rusqlite::Result<_>>()?)
}

pub fn included(c: &Connection, review: i64) -> Result<Vec<Work>> {
    let mut s = c.prepare(&format!("SELECT work FROM review_items WHERE review_id=?1 AND {} ORDER BY id", condition("included")?))?;
    let v = s.query_map([review], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(v.iter().filter_map(|w| serde_json::from_str(w).ok()).collect())
}

/// The boxes of the flow diagram, for records from databases and registers or for those found another way.
#[derive(Default, Debug, serde::Serialize)]
pub struct Flow {
    /// Where the records come from, with how many.
    pub sources: Vec<(String, String, usize)>,
    pub identified: usize,
    pub duplicates: usize,
    pub screened: usize,
    pub to_screen: usize,
    pub screened_out: usize,
    pub sought: usize,
    pub missing: usize,
    pub to_read: usize,
    pub assessed: usize,
    pub reasons: Vec<(String, usize)>,
    pub included: usize,
}

fn flow(c: &Connection, review: i64, other: bool) -> Result<Flow> {
    let mut f = Flow::default();
    let mut s = c.prepare("SELECT source,kind,dup_of IS NOT NULL,screen,full,reason,COUNT(*) FROM review_items WHERE review_id=?1 AND (kind='other')=?2 GROUP BY 1,2,3,4,5,6 ORDER BY MIN(id)")?;
    let mut reasons: BTreeMap<String, usize> = BTreeMap::new();
    let rows = s.query_map(params![review, other], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, bool>(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?, r.get::<_, String>(5)?, r.get::<_, i64>(6)? as usize)))?;
    for r in rows {
        let (source, kind, dup, screen, full, reason, n) = r?;
        f.identified += n;
        match f.sources.iter_mut().find(|x| x.0 == source && x.1 == kind) { Some(x) => x.2 += n, None => f.sources.push((source, kind, n)) }
        if dup { f.duplicates += n; continue }
        match screen.as_str() { "" => { f.to_screen += n; continue } "exclude" => { f.screened += n; f.screened_out += n; continue } _ => { f.screened += n; f.sought += n } }
        match full.as_str() {
            "missing" => f.missing += n,
            "include" => { f.assessed += n; f.included += n }
            "exclude" => { f.assessed += n; *reasons.entry(reason).or_default() += n }
            _ => f.to_read += n,
        }
    }
    f.reasons = reasons.into_iter().collect();
    f.reasons.sort_by_key(|r| std::cmp::Reverse(r.1));
    Ok(f)
}

pub fn get(c: &Connection, id: i64) -> Result<Value> {
    let (title, question) = head(c, id)?;
    let (main, other) = (flow(c, id, false)?, flow(c, id, true)?);
    let mut views = serde_json::Map::new();
    for v in ["screen", "full", "included", "excluded", "duplicates"] {
        let n: i64 = c.query_row(&format!("SELECT COUNT(*) FROM review_items WHERE review_id=?1 AND {}", condition(v)?), [id], |r| r.get(0))?;
        views.insert(v.into(), json!(n));
    }
    Ok(json!({"id": id, "title": title, "question": question, "main": main, "other": other, "views": views, "second": crate::second::summary(c, id)?}))
}

/// Every record with its decisions, for a spreadsheet or a supplement.
pub fn csv(c: &Connection, id: i64) -> Result<String> {
    head(c, id)?;
    // A leading = + - @ would be run as a formula by spreadsheet programs.
    let q = |s: &str| { let s = if s.starts_with(['=', '+', '-', '@', '\t', '\r']) { format!("'{s}") } else { s.into() }; format!("\"{}\"", s.replace('"', "\"\"")) };
    let mut o = String::from("\u{feff}Title,Authors,Year,Venue,DOI,Source,Kind of source,Duplicate,Title and abstract,Full text,Reason,Note,Second screener: title and abstract,Second screener: full text,Second screener: reason\r\n");
    let mut s = c.prepare(&format!("SELECT {COLS},dup_of IS NOT NULL,(SELECT json_array(screen,full,reason) FROM review_second WHERE item_id=review_items.id) FROM review_items WHERE review_id=?1 ORDER BY id"))?;
    for r in s.query_map([id], |r| Ok((item(r)?, r.get::<_, bool>(8)?, r.get::<_, Option<String>>(9)?)))? {
        let (v, dup, second) = r?;
        let second: Vec<String> = second.and_then(|x| serde_json::from_str(&x).ok()).unwrap_or_else(|| vec![String::new(); 3]);
        let said = |x: &str| match x { "include" => "Included", "exclude" => "Excluded", "missing" => "Not retrieved", "duplicate" => "Duplicate", _ => "" }.to_string();
        let w: Work = serde_json::from_value(v["work"].clone()).unwrap_or_default();
        let t = |k: &str| v[k].as_str().unwrap_or("").to_string();
        let stage = |x: String| match x.as_str() { _ if dup => String::new(), "include" => "Included".into(), "exclude" => "Excluded".into(), "missing" => "Not retrieved".into(), _ => "Not decided".into() };
        let full = if t("screen") == "include" { stage(t("full")) } else { String::new() };
        let screen = if t("kind") == "other" { String::new() } else { stage(t("screen")) };
        let row = [w.title.clone(), w.authors.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join("; "), w.year.map(|y| y.to_string()).unwrap_or_default(), w.venue, w.doi,
            t("source"), t("kind"), if dup { "Yes" } else { "No" }.into(), screen, full, t("reason"), t("note"), said(&second[0]), said(&second[1]), second[2].clone()];
        o += &row.iter().map(|x| q(x)).collect::<Vec<_>>().join(",");
        o += "\r\n";
    }
    Ok(o)
}

// ---- the flow diagram ----

fn wrap(t: &str, most: usize) -> Vec<String> {
    // "(n = 5)" stays on one line.
    let t = t.replace("(n = ", "(n\u{1}=\u{1}");
    let (mut out, mut cur) = (vec![], String::new());
    for w in t.split_whitespace() {
        if !cur.is_empty() && cur.chars().count() + w.chars().count() + 1 > most { out.push(std::mem::take(&mut cur)) }
        if !cur.is_empty() { cur.push(' ') }
        cur += w;
    }
    out.push(cur);
    out.into_iter().map(|l| l.replace('\u{1}', " ")).collect()
}

/// The PRISMA 2020 flow diagram as an SVG picture, black on white for print.
pub fn svg(c: &Connection, id: i64) -> Result<String> {
    let (title, _) = head(c, id)?;
    let (m, o) = (flow(c, id, false)?, flow(c, id, true)?);
    let has_other = o.identified > 0;
    const W: usize = 250;
    let esc = |t: &str| t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;");
    // (column, row, lines)
    let mut boxes: Vec<(usize, usize, Vec<String>)> = vec![];
    let lines = |v: &[String]| v.iter().flat_map(|l| wrap(l, 38)).collect::<Vec<_>>();
    let pending = |n: usize, what: &str| if n > 0 { vec![format!("({n} still to {what})")] } else { vec![] };
    let sources = |f: &Flow, k: &str| f.sources.iter().filter(|s| s.1 == k).map(|s| format!("{} (n = {})", s.0, s.2)).collect::<Vec<_>>();
    let total = |f: &Flow, k: &str| f.sources.iter().filter(|s| s.1 == k).map(|s| s.2).sum::<usize>();
    let why = |f: &Flow| if f.reasons.is_empty() { vec!["Reports excluded (n = 0)".to_string()] } else { std::iter::once("Reports excluded:".to_string()).chain(f.reasons.iter().map(|r| format!("{} (n = {})", r.0, r.1))).collect() };

    let mut first = vec!["Records identified from:".to_string(), format!("Databases (n = {})", total(&m, "database"))];
    if sources(&m, "database").len() > 1 { first.extend(sources(&m, "database").into_iter().map(|s| format!("– {s}"))) }
    first.push(format!("Registers (n = {})", total(&m, "register")));
    if sources(&m, "register").len() > 1 { first.extend(sources(&m, "register").into_iter().map(|s| format!("– {s}"))) }
    boxes.push((0, 0, lines(&first)));
    boxes.push((1, 0, lines(&["Records removed before screening:".into(), format!("Duplicate records (n = {})", m.duplicates)])));
    boxes.push((0, 1, lines(&[vec![format!("Records screened (n = {})", m.screened)], pending(m.to_screen, "screen")].concat())));
    boxes.push((1, 1, lines(&[format!("Records excluded (n = {})", m.screened_out)])));
    for (f, col) in std::iter::once((&m, 0)).chain(has_other.then_some((&o, 2))) {
        boxes.push((col, 2, lines(&[format!("Reports sought for retrieval (n = {})", f.sought)])));
        boxes.push((col + 1, 2, lines(&[format!("Reports not retrieved (n = {})", f.missing)])));
        boxes.push((col, 3, lines(&[vec![format!("Reports assessed for eligibility (n = {})", f.assessed)], pending(f.to_read, "assess")].concat())));
        boxes.push((col + 1, 3, lines(&why(f))));
    }
    if has_other {
        let mut v = vec!["Records identified from:".to_string()];
        v.extend(sources(&o, "other"));
        if o.duplicates > 0 { v.push(format!("Duplicates removed (n = {})", o.duplicates)) }
        boxes.push((2, 0, lines(&v)));
    }
    boxes.push((0, 4, lines(&[format!("Studies included in review (n = {})", m.included + o.included)])));

    let height = |l: usize| 20 + l * 16;
    let row_h: Vec<usize> = (0..5).map(|r| boxes.iter().filter(|b| b.1 == r).map(|b| height(b.2.len())).max().unwrap_or(0)).collect();
    let top = |r: usize| 78 + row_h[..r].iter().sum::<usize>() + r * 34;
    let left = |col: usize| 50 + col * (W + 36);
    let (cols, bottom) = (if has_other { 4 } else { 2 }, top(4) + row_h[4]);
    let (w, h) = (left(cols - 1) + W + 14, bottom + 34);
    let mut s = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w} {h}\" width=\"{w}\" height=\"{h}\" font-family=\"Arial, Helvetica, sans-serif\" font-size=\"12.5\" fill=\"#000\">\n<title>PRISMA 2020 flow diagram: {}</title>\n<defs><marker id=\"a\" viewBox=\"0 0 8 8\" refX=\"7\" refY=\"4\" markerWidth=\"8\" markerHeight=\"8\" orient=\"auto\"><path d=\"M0 0L8 4L0 8z\"/></marker></defs>\n<rect width=\"{w}\" height=\"{h}\" fill=\"#fff\"/>\n", esc(&title));
    let mut banner = |col: usize, t: &str| s += &format!("<rect x=\"{}\" y=\"14\" width=\"{}\" height=\"40\" rx=\"6\" fill=\"#f3d58a\" stroke=\"#000\"/><text x=\"{}\" y=\"38\" text-anchor=\"middle\" font-weight=\"bold\">{t}</text>\n", left(col), W * 2 + 36, left(col) + W + 18);
    banner(0, "Studies found in databases and registers");
    if has_other { banner(2, "Studies found by other methods") }
    for (a, b, t) in [(0, 0, "Identification"), (1, 3, "Screening"), (4, 4, "Included")] {
        let (y, end) = (top(a), top(b) + row_h[b]);
        let mid = (y + end) / 2;
        // The last row is short, so its label is allowed to be a little taller than the box.
        let need = 74.max(end - y);
        s += &format!("<rect x=\"10\" y=\"{}\" width=\"26\" height=\"{need}\" rx=\"6\" fill=\"#a9c7e8\" stroke=\"#000\"/><text transform=\"translate(27 {mid}) rotate(-90)\" text-anchor=\"middle\" font-weight=\"bold\" font-size=\"12\">{t}</text>\n", mid.saturating_sub(need / 2));
    }
    let arrow = |d: String| format!("<path d=\"{d}\" fill=\"none\" stroke=\"#000\" marker-end=\"url(#a)\"/>\n");
    let find = |col: usize, row: usize| boxes.iter().find(|b| b.0 == col && b.1 == row).map(|b| height(b.2.len()));
    for (col, row, text) in &boxes {
        let (x, y, bh) = (left(*col), top(*row), height(text.len()));
        s += &format!("<rect x=\"{x}\" y=\"{y}\" width=\"{W}\" height=\"{bh}\" fill=\"#fff\" stroke=\"#000\"/>\n");
        for (i, l) in text.iter().enumerate() { s += &format!("<text x=\"{}\" y=\"{}\">{}</text>\n", x + 10, y + 22 + i * 16, esc(l)) }
        if col % 2 == 0 {
            if find(col + 1, *row).is_some() { s += &arrow(format!("M{} {}H{}", x + W, y + 18, left(col + 1))) }
            if let Some(next) = (row + 1..5).find(|r| find(*col, *r).is_some()) { s += &arrow(format!("M{} {}V{}", x + W / 2, y + bh, top(next))) }
        }
    }
    if let Some(bh) = find(2, 3) { s += &arrow(format!("M{} {}V{}H{}", left(2) + W / 2, top(3) + bh, top(4) + 18, left(0) + W)) }
    Ok(s + "</svg>\n")
}

/// Works from the library, for adding to a review.
pub fn from_library(c: &Connection, ids: Option<&[i64]>) -> Result<Vec<Work>> {
    let v: Vec<Work> = db::works(c)?.into_iter().filter(|(id, _)| ids.is_none_or(|l| l.contains(id))).map(|x| x.1).collect();
    if v.is_empty() { bail!("There are no papers to add") }
    Ok(v)
}

/// Reasons used so far, to choose from again.
pub fn reasons(c: &Connection, review: i64) -> Result<Vec<String>> {
    let mut s = c.prepare("SELECT reason FROM review_items WHERE review_id=?1 AND reason<>'' GROUP BY reason ORDER BY COUNT(*) DESC")?;
    Ok(s.query_map([review], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    const RIS: &str = "TY  - JOUR\nAU  - Smith, Ann\nAU  - Jones, Bo\nTI  - Sleep and memory in\n adults: a trial\nPY  - 2020/03/01\nJO  - Sleep Journal\nVL  - 4\nSP  - 10\nEP  - 19\nDO  - https://doi.org/10.1000/ABC\nAB  - We tested - carefully.\nER  - \n\nTY  - CONF\nTI  - Another record about something\nY1  - 2019\nER  -\n";
    const NBIB: &str = "PMID- 123\nDP  - 2020 Mar\nTI  - Sleep and memory in adults:\n      a trial.\nLID - 10.1000/abc [doi]\nFAU - Smith, Ann\nAU  - Smith A\nJT  - Sleep journal\nAB  - We tested.\n\nPMID- 124\nTI  - A third record about naps\nDP  - 2018\n";
    const BIB: &str = "@comment{x}\n@article{k1, title = {The {DNA} of na{\\\"i}ve caf\\'{e}s}, author={M{\\\"u}ller, J\\'an and Ann Smith}, year=2021, journal = \"J. \" # {Tests}, pages={1--5}, doi={10.1000/a\\_b}}\n@inproceedings{k2,\n title={Second one}, date={2019-02-01}\n}";

    #[test]
    fn reads_exports() {
        let r = read(RIS.as_bytes()).unwrap();
        assert_eq!(r.len(), 2);
        assert_eq!((r[0].title.as_str(), r[0].year, r[0].doi.as_str(), r[0].pages.as_str(), r[0].authors[0].name.as_str()), ("Sleep and memory in adults: a trial", Some(2020), "10.1000/abc", "10-19", "Ann Smith"));
        assert_eq!(r[0].abstract_text, "We tested - carefully.");
        let n = read(NBIB.as_bytes()).unwrap();
        assert_eq!((n.len(), n[0].doi.as_str(), n[0].authors.len(), n[0].title.as_str()), (2, "10.1000/abc", 1, "Sleep and memory in adults: a trial."));
        assert_eq!(n[1].landing, "https://pubmed.ncbi.nlm.nih.gov/124/");
        let b = read(BIB.as_bytes()).unwrap();
        assert_eq!(b.len(), 2);
        assert_eq!((b[0].title.as_str(), b[0].authors[0].name.as_str(), b[0].venue.as_str(), b[0].pages.as_str(), b[0].doi.as_str()), ("The DNA of naïve cafés", "Ján Müller", "J. Tests", "1-5", "10.1000/a_b"));
        assert_eq!((b[1].year, b[1].title.as_str()), (Some(2019), "Second one"));
        assert!(read(b"hello, this - is not a list").is_err());
        for bad in ["@article{", "@article{k,title={a", "@article{k,title=\"a\\", "@", "@a{k,b", "TY  - "] { let _ = read(bad.as_bytes()); }
    }

    #[test]
    fn counts_always_add_up() {
        let t = tempfile::tempdir().unwrap();
        let mut c = db::open(t.path()).unwrap();
        let r = create(&c, "Sleep & memory", "Does sleep help?").unwrap();
        assert_eq!(add(&mut c, r, &read(RIS.as_bytes()).unwrap(), "Scopus", "database").unwrap()["duplicates"], 0);
        assert_eq!(add(&mut c, r, &read(NBIB.as_bytes()).unwrap(), "PubMed", "database").unwrap()["duplicates"], 1);
        add(&mut c, r, &read(BIB.as_bytes()).unwrap(), "Citation searching", "other").unwrap();
        let d = |stage: &str, decision: &str, reason: &str| Decision { stage: stage.into(), decision: decision.into(), reason: reason.into(), note: String::new() };
        let ids: Vec<i64> = items(&c, r, "screen", 0).unwrap().iter().map(|i| i["id"].as_i64().unwrap()).collect();
        assert_eq!(ids.len(), 3);
        decide(&c, r, ids[0], &d("screen", "include", "")).unwrap();
        decide(&c, r, ids[1], &d("screen", "exclude", "")).unwrap();
        assert!(decide(&c, r, ids[1], &d("full", "include", "")).is_err(), "not past the first stage");
        assert!(decide(&c, r, ids[0], &d("full", "exclude", " ")).is_err(), "a reason is needed");
        decide(&c, r, ids[0], &d("full", "exclude", "Wrong population")).unwrap();
        let others: Vec<i64> = items(&c, r, "full", 0).unwrap().iter().map(|i| i["id"].as_i64().unwrap()).collect();
        decide(&c, r, others[0], &d("full", "include", "")).unwrap();
        decide(&c, r, others[1], &d("full", "missing", "")).unwrap();

        let m = flow(&c, r, false).unwrap();
        assert_eq!((m.identified, m.duplicates, m.screened, m.to_screen, m.screened_out, m.sought, m.assessed), (4, 1, 2, 1, 1, 1, 1));
        assert_eq!(m.reasons, [("Wrong population".to_string(), 1)]);
        assert_eq!(m.identified, m.duplicates + m.screened + m.to_screen);
        let o = flow(&c, r, true).unwrap();
        assert_eq!((o.identified, o.sought, o.missing, o.included), (2, 2, 1, 1));
        let s = svg(&c, r).unwrap();
        roxmltree::Document::parse(&s).unwrap();
        assert!(s.contains("Studies included in review (n = 1)") && s.contains("Sleep &amp; memory") && s.contains("(1 still to screen)"), "{s}");
        assert_eq!(csv(&c, r).unwrap().lines().count(), 7);
        assert_eq!(included(&c, r).unwrap().len(), 1);

        remove_source(&mut c, r, "Scopus", "database").unwrap();
        let m = flow(&c, r, false).unwrap();
        assert_eq!((m.identified, m.duplicates, m.to_screen), (2, 0, 2), "the PubMed copy is no longer a duplicate");
        delete(&c, r).unwrap();
        assert!(items(&c, r, "screen", 0).unwrap().is_empty());
    }
}
