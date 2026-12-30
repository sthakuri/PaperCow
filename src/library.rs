//! Working across the whole library: full-text search, comparing papers
//! side by side, asking several papers one question, and a map of how the
//! papers connect.

use crate::{App, availability, db::{self, Paper}, insight::{self, DATA_RULE, Notes}, llm::Prompt, model::{Work, squash}, sources::openalex, statcheck, textscan};
use anyhow::{Result, anyhow, bail};
use rusqlite::Connection;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};

/// At most this many papers in a comparison or a question.
pub const MOST: usize = 8;

/// "3,1,7" -> [3, 1, 7], each once.
pub fn ids(list: &str) -> Result<Vec<i64>> {
    let mut out = vec![];
    for x in list.split(',').map(str::trim).filter(|x| !x.is_empty()) {
        let id: i64 = x.parse().map_err(|_| anyhow!("Unknown paper"))?;
        if !out.contains(&id) { out.push(id) }
    }
    if out.is_empty() { bail!("Choose at least one paper") }
    if out.len() > MOST { bail!("Choose at most {MOST} papers") }
    Ok(out)
}

fn short(w: &Work) -> Value {
    let names: Vec<&str> = w.authors.iter().map(|a| a.name.as_str()).collect();
    json!({"title": w.title, "year": w.year, "venue": w.venue, "authors": names, "cited_by": w.cited_by, "doi": w.doi, "arxiv": w.arxiv, "retracted": w.retracted})
}

// ---- search ----

/// Words and "quoted phrases" as an FTS5 query: every one must match, or with `any`, one of them.
fn fts_query(q: &str, any: bool) -> Option<String> {
    let mut terms = vec![];
    for (i, part) in q.split('"').enumerate() {
        let words: Vec<String> = part.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect();
        if i % 2 == 1 && words.len() > 1 { terms.push(format!("\"{}\"", words.join(" "))) }
        else { terms.extend(words.into_iter().filter(|w| w.chars().count() > 1).map(|w| format!("\"{w}\""))) }
    }
    terms.dedup();
    (!terms.is_empty()).then(|| terms.join(if any { " OR " } else { " " }))
}

/// Papers whose text, title, authors, abstract or notes match, each with its best passages. `only` limits it to some papers.
pub fn search(c: &Connection, q: &str, only: Option<&[i64]>) -> Result<Value> {
    let q = q.trim();
    let Some(all) = fts_query(q, false) else { bail!("Type a word or a phrase to search for") };
    let mut papers = db::all(c)?;
    papers.retain(|p| only.is_none_or(|l| l.contains(&p.id)));
    let mut mode = "all";
    let mut hits = db::find_text(c, &all, only, 400)?;
    let mut notes = db::find_notes(c, &all, only, 200)?;
    let words: Vec<String> = q.split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() > 1).map(squash).collect();
    let in_details = |p: &Paper| {
        let hay = squash(&format!("{} {} {}", p.work.title, p.work.authors.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(" "), p.work.abstract_text));
        !words.is_empty() && words.iter().all(|w| hay.contains(w.as_str()))
    };
    if hits.is_empty() && notes.is_empty() && !papers.iter().any(in_details) {
        if let Some(any) = fts_query(q, true).filter(|a| *a != all) {
            hits = db::find_text(c, &any, only, 400)?;
            notes = db::find_notes(c, &any, only, 200)?;
            mode = "any";
        }
    }
    // What the user wrote themselves comes first, then the best match; up to three passages each.
    let mut order: Vec<i64> = vec![];
    let mut noted: HashMap<i64, Vec<Value>> = HashMap::new();
    for (id, n) in notes { if !order.contains(&id) { order.push(id) } noted.entry(id).or_default().push(n) }
    let mut by: HashMap<i64, Vec<Value>> = HashMap::new();
    let mut count: HashMap<i64, usize> = HashMap::new();
    for (id, page, snip) in hits {
        if !order.contains(&id) { order.push(id) }
        *count.entry(id).or_default() += 1;
        let list = by.entry(id).or_default();
        if list.len() < 3 && !list.iter().any(|x| x["page"] == page) { list.push(json!({"page": page, "snippet": snip.split_whitespace().collect::<Vec<_>>().join(" ")})) }
    }
    for p in papers.iter().filter(|p| mode == "all" && in_details(p)) { if !order.contains(&p.id) { order.push(p.id) } }
    let items: Vec<Value> = order.iter().filter_map(|id| papers.iter().find(|p| p.id == *id)).map(|p| json!({
        "id": p.id, "work": short(&p.work), "in_details": in_details(p), "notes": noted.get(&p.id).cloned().unwrap_or_default(),
        "hits": by.get(&p.id).cloned().unwrap_or_default(), "count": count.get(&p.id).copied().unwrap_or(0),
    })).collect();
    Ok(json!({"query": q, "mode": mode, "items": items, "searched": papers.iter().filter(|p| p.text_chars > 0).count()}))
}

// ---- compare ----

/// The method of each paper side by side, with a few facts that are read from the text.
pub fn compare(c: &Connection, ids: &[i64]) -> Result<Value> {
    let mut out = vec![];
    for id in ids {
        let p = db::get(c, *id)?;
        let method = insight::method_rules(&p);
        let stats = statcheck::check(&p.pages);
        let (said, links) = availability::find(&p.pages);
        out.push(json!({
            "id": p.id, "work": short(&p.work), "has_text": p.text_chars >= 500, "mode": method["mode"], "model": method["model"],
            "summary": method["summary"], "sections": method["sections"],
            "facts": {"tests": stats["tests"].as_array().map_or(0, Vec::len), "inconsistent": stats["inconsistent"],
                      "links": links.iter().map(|l| json!({"url": l.url, "kind": l.kind})).collect::<Vec<_>>(),
                      "on_request": said.iter().any(|s| s.on_request)},
        }));
    }
    Ok(json!({"papers": out, "sections": textscan::SECTIONS}))
}

// ---- one question, several papers ----

/// Paper tags for the prompt: P1, P2, ...
pub fn tag(i: usize) -> String { format!("P{}", i + 1) }

/// The prompt for a question to several papers, and for each paper whether all of it fit.
pub fn ask_prompt(app: &App, papers: &[Paper], question: &str, history: &[(String, String)]) -> Result<(Prompt, Vec<bool>)> {
    let share = (app.settings().context_chars / papers.len().max(1)).max(6_000);
    let mut text = String::new();
    let mut whole = vec![];
    for (i, p) in papers.iter().enumerate() {
        let (t, all) = insight::context(app, p, &[question], share)?;
        whole.push(all);
        let year = p.work.year.map_or(String::new(), |y| format!(" year=\"{y}\""));
        text += &format!("<paper id=\"{}\" title=\"{}\"{year}>\n{t}</paper>\n\n", tag(i), p.work.title.replace('"', "'"));
    }
    let mut messages: Vec<(String, String)> = history.iter().filter(|m| (m.0 == "user" || m.0 == "assistant") && !m.1.trim().is_empty()).cloned().collect();
    messages.drain(..messages.len().saturating_sub(8));
    if messages.first().is_some_and(|m| m.0 != "user") { messages.remove(0); }
    messages.push(("user".into(), question.into()));
    let cut = if whole.iter().all(|w| *w) { "" } else { " For long papers you only have excerpts, so if the answer may be elsewhere in a paper, say that." };
    Ok((Prompt {
        rules: format!("You help a researcher compare {} research papers, each given with an id such as P1. {DATA_RULE}\n\
            Answer from the papers. After each claim, say which paper and page it comes from, like this: [P1, p. 4]. \
            When you quote, copy the words exactly and put them in double quotes.\n\
            Compare the papers where the question allows: where they agree, where they differ, and what one covers that the others don't. \
            If a paper does not say, say so. If you add general knowledge, make clear that it is not from the papers. Point out weak evidence when you see it.\n\
            Write plainly and get to the point. Use short paragraphs, lists, or a small table.{cut}", papers.len()),
        paper: text,
        messages,
        image: None,
    }, whole))
}

/// Quotations in an answer, each with the paper and page it is on, or nulls if it is in none of them.
pub fn check_quotes(papers: &[Paper], answer: &str) -> Vec<Value> {
    let finders: Vec<textscan::Finder> = papers.iter().map(|p| textscan::Finder::new(&p.pages)).collect();
    let re = regex::Regex::new("[\"“]([^\"“”]{20,600})[\"”]").unwrap();
    re.captures_iter(answer).map(|c| c[1].to_string()).filter(|q| q.split_whitespace().count() >= 4).map(|q| {
        let hit = finders.iter().enumerate().find_map(|(i, f)| f.page(&q).map(|pg| (i, pg)));
        json!({"quote": q, "paper": hit.map(|h| papers[h.0].id), "tag": hit.map(|h| tag(h.0)), "page": hit.map(|h| h.1)})
    }).collect()
}

// ---- the map ----

/// How the library's papers connect: who cites whom, groups of papers that
/// build on the same work, and the papers many of them cite that aren't in the library.
pub async fn map(app: &App, only: Option<&[i64]>) -> Result<Value> {
    let mut all = db::all(&app.db())?;
    all.retain(|p| only.is_none_or(|l| l.contains(&p.id)));
    let papers: Vec<&Paper> = all.iter().filter(|p| p.matched && !p.work.id.is_empty()).collect();
    let pos: HashMap<&str, usize> = papers.iter().enumerate().map(|(i, p)| (p.work.id.as_str(), i)).collect();
    let refs: Vec<HashSet<&str>> = papers.iter().map(|p| p.work.refs.iter().map(String::as_str).collect()).collect();

    // Links: a direct citation, and building on the same references (bibliographic coupling).
    let mut links: BTreeMap<(usize, usize), (bool, f64)> = BTreeMap::new();
    for (i, r) in refs.iter().enumerate() {
        for id in r { if let Some(&j) = pos.get(id) { if j != i { links.entry((i.min(j), i.max(j))).or_default().0 = true } } }
    }
    for i in 0..papers.len() {
        for j in i + 1..papers.len() {
            let shared = refs[i].intersection(&refs[j]).count();
            if shared >= 2 {
                let cos = shared as f64 / ((refs[i].len() * refs[j].len()) as f64).sqrt();
                links.entry((i, j)).or_default().1 = cos;
            }
        }
    }
    let weight = |(cites, cos): (bool, f64)| if cites { 1.0 } else { 0.0 } + cos * 2.0;
    let cluster = groups(papers.len(), links.iter().map(|(k, v)| (k.0, k.1, weight(*v))).filter(|x| x.2 >= 0.1).collect());

    // Name each group after the topic most of its papers share.
    let mut sizes: BTreeMap<usize, usize> = BTreeMap::new();
    for c in &cluster { *sizes.entry(*c).or_default() += 1 }
    let mut order: Vec<(usize, usize)> = sizes.into_iter().filter(|g| g.1 >= 2).collect();
    order.sort_by_key(|g| (std::cmp::Reverse(g.1), g.0));
    let rank: HashMap<usize, usize> = order.iter().enumerate().map(|(r, g)| (g.0, r)).collect();
    let clusters: Vec<Value> = order.iter().enumerate().map(|(r, (g, size))| {
        let members: Vec<&&Paper> = papers.iter().enumerate().filter(|(i, _)| cluster[*i] == *g).map(|x| x.1).collect();
        json!({"n": r, "size": size, "name": common(members.iter().map(|p| p.work.topic.as_str()))
            .or_else(|| common(members.iter().flat_map(|p| p.work.keywords.iter().map(String::as_str))))
            .unwrap_or_else(|| format!("Group {}", r + 1))})
    }).collect();

    let cited_in: Vec<usize> = (0..papers.len()).map(|j| refs.iter().filter(|r| r.contains(papers[j].work.id.as_str())).count()).collect();
    let nodes: Vec<Value> = papers.iter().enumerate().map(|(i, p)| json!({
        "id": p.id, "work": short(&p.work), "group": rank.get(&cluster[i]), "cited_in": cited_in[i],
    })).collect();
    let edges: Vec<Value> = links.iter().map(|((a, b), (cites, cos))| {
        // The direction of a citation: the newer paper cites the older one.
        let (from, to) = if refs[*a].contains(papers[*b].work.id.as_str()) { (a, b) } else { (b, a) };
        json!({"from": from, "to": to, "cites": cites, "shared": (cos * 100.0).round() / 100.0})
    }).collect();

    // Papers that several of the library's papers cite, but which aren't in it.
    let mut n = Notes::default();
    let mut counts: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, r) in refs.iter().enumerate() {
        for id in r.iter().filter(|id| !pos.contains_key(*id)) { counts.entry(id).or_default().push(i) }
    }
    let mut top: Vec<(&str, Vec<usize>)> = counts.into_iter().filter(|c| c.1.len() >= 2).collect();
    top.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then_with(|| a.0.cmp(b.0)));
    top.truncate(12);
    let ids: Vec<String> = top.iter().map(|t| t.0.to_string()).collect();
    let found = if ids.is_empty() { vec![] } else { n.take(openalex::batch(app, "openalex", &ids).await) };
    let missing: Vec<Value> = top.iter().filter_map(|(id, by)| {
        let w = found.iter().find(|w| w.id == *id)?;
        Some(json!({"work": w, "by": by}))
    }).collect();

    Ok(json!({"nodes": nodes, "edges": edges, "groups": clusters, "missing": missing,
              "unmapped": all.len() - papers.len(), "warnings": n.0}))
}

/// The most common non-empty value, if at least two share it.
fn common<'a>(xs: impl Iterator<Item = &'a str>) -> Option<String> {
    let mut c: BTreeMap<&str, usize> = BTreeMap::new();
    for x in xs.filter(|x| !x.is_empty()) { *c.entry(x).or_default() += 1 }
    c.into_iter().filter(|x| x.1 >= 2).max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(a.0))).map(|x| x.0.to_string())
}

/// Groups by label propagation: each paper takes the label its links weigh most for.
/// The same library always gives the same groups.
fn groups(n: usize, links: Vec<(usize, usize, f64)>) -> Vec<usize> {
    let mut near: Vec<Vec<(usize, f64)>> = vec![vec![]; n];
    for (a, b, w) in links { near[a].push((b, w)); near[b].push((a, w)) }
    let mut label: Vec<usize> = (0..n).collect();
    for _ in 0..30 {
        let mut changed = false;
        for i in 0..n {
            if near[i].is_empty() { continue }
            let mut score: BTreeMap<usize, f64> = BTreeMap::new();
            for (j, w) in &near[i] { *score.entry(label[*j]).or_default() += w }
            // Ties go to the lower label, so the result doesn't depend on hash order.
            let best = score.into_iter().fold((label[i], f64::MIN), |b, (l, s)| if s > b.1 + 1e-9 || ((s - b.1).abs() <= 1e-9 && l < b.0) { (l, s) } else { b }).0;
            if best != label[i] { label[i] = best; changed = true }
        }
        if !changed { break }
    }
    label
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn builds_full_text_queries() {
        assert_eq!(fts_query("trace \"type specialization\" x", false).unwrap(), "\"trace\" \"type specialization\"");
        assert_eq!(fts_query("jit, trace", true).unwrap(), "\"jit\" OR \"trace\"");
        assert!(fts_query(" - ", false).is_none());
        assert_eq!(fts_query("a\"b OR c", false).unwrap(), "\"b or c\"", "quotes and operators can't break the query");
    }
    #[test]
    fn reads_id_lists() {
        assert_eq!(ids("3, 1,3").unwrap(), [3, 1]);
        assert!(ids("1,x").is_err() && ids("").is_err() && ids("1,2,3,4,5,6,7,8,9").is_err());
    }
    #[test]
    fn groups_papers_that_link() {
        // Two triangles joined by one weak link stay two groups; a loner keeps its own.
        let g = groups(7, vec![(0, 1, 1.0), (1, 2, 1.0), (0, 2, 1.0), (3, 4, 1.0), (4, 5, 1.0), (3, 5, 1.0), (2, 3, 0.2)]);
        assert_eq!(g[0], g[1]);
        assert_eq!(g[1], g[2]);
        assert_eq!(g[3], g[4]);
        assert_eq!(g[4], g[5]);
        assert_ne!(g[0], g[3]);
        assert_eq!(g[6], 6);
        assert_eq!(common(["A", "B", "A", ""].into_iter()), Some("A".into()));
        assert_eq!(common(["A", "B"].into_iter()), None);
    }
}
