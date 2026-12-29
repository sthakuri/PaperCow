//! Crossref: the dated history of a published paper, and the notices
//! (retractions, corrections, expressions of concern) attached to it.
//! Crossref carries the Retraction Watch database as well as what publishers deposit.

use super::{path_id, s};
use crate::{App, http::{DAY, Req}};
use anyhow::Result;
use serde::Serialize;
use serde_json::Value;
use std::{collections::HashMap, time::Duration};

fn req(url: String) -> Req<'static> {
    Req { service: "Crossref", url, header: None, ttl: 3 * DAY, gap: Duration::from_millis(100) }
}

async fn record(app: &App, doi: &str) -> Result<Option<Value>> {
    app.http.json(req(format!("{}/works/{}", app.eps.crossref, path_id(doi)))).await
}

/// (date, label) pairs such as ("2021-10-15", "Published online").
pub async fn history(app: &App, doi: &str) -> Result<Vec<(String, String)>> {
    Ok(record(app, doi).await?.map(|v| events(&v["message"])).unwrap_or_default())
}

/// A notice published about a paper.
#[derive(Clone, Debug, Default, Serialize, PartialEq)]
pub struct Notice {
    /// "retraction", "concern", "correction" or "update".
    pub kind: String,
    pub label: String,
    pub date: String,
    /// The notice's own DOI, when it has one.
    pub doi: String,
    /// Who reported it: "publisher", "retraction-watch", "OpenAlex".
    pub source: String,
}

impl Notice {
    pub fn openalex_retraction() -> Self {
        Notice { kind: "retraction".into(), label: "Retracted".into(), source: "OpenAlex".into(), ..Default::default() }
    }
}

fn kind(t: &str) -> &'static str {
    match t.to_lowercase().replace(['-', ' '], "_").as_str() {
        "retraction" | "partial_retraction" | "withdrawal" | "removal" => "retraction",
        "expression_of_concern" => "concern",
        "correction" | "erratum" | "corrigendum" => "correction",
        _ => "update",
    }
}

/// Notices listed on a Crossref work record, most serious first.
pub fn notices(m: &Value) -> Vec<Notice> {
    let mut out: Vec<Notice> = vec![];
    for u in m["updated-by"].as_array().into_iter().flatten() {
        let t = s(u, "/type");
        let k = kind(&t);
        let label = match s(u, "/label") {
            l if !l.is_empty() => l,
            _ => match k { "retraction" => "Retraction", "concern" => "Expression of concern", "correction" => "Correction", _ => "Update" }.into(),
        };
        let n = Notice { kind: k.into(), label, date: date(&u["updated"]).unwrap_or_default(), doi: s(u, "/DOI").to_lowercase(), source: s(u, "/source") };
        // The same notice often comes from the publisher and from Retraction Watch.
        if !out.iter().any(|o| o.kind == n.kind && (o.date == n.date || (!o.doi.is_empty() && o.doi == n.doi))) { out.push(n) }
    }
    let rank = |k: &str| ["retraction", "concern", "correction", "update"].iter().position(|x| *x == k).unwrap_or(9);
    out.sort_by(|a, b| rank(&a.kind).cmp(&rank(&b.kind)).then_with(|| a.date.cmp(&b.date)));
    out
}

/// arXiv DOIs and ones with filter syntax in them can't be looked up in Crossref.
pub fn askable(doi: &str) -> bool { !doi.is_empty() && !doi.starts_with("10.48550/") && !doi.contains([',', '|']) }

pub async fn notices_of(app: &App, doi: &str) -> Result<Vec<Notice>> {
    if !askable(doi) { return Ok(vec![]) }
    Ok(record(app, doi).await?.map(|v| notices(&v["message"])).unwrap_or_default())
}

/// The DOI of the published version, when a preprint server has registered one.
pub async fn published_as(app: &App, doi: &str) -> Result<Option<String>> {
    if !askable(doi) { return Ok(None) }
    Ok(record(app, doi).await?.and_then(|v| preprint_of(&v["message"])))
}

fn preprint_of(m: &Value) -> Option<String> {
    m.pointer("/relation/is-preprint-of")?.as_array()?.iter()
        .find(|r| s(r, "/id-type") == "doi").map(|r| crate::ids::clean_doi(&s(r, "/id"))).filter(|d| !d.is_empty())
}

/// Notices for many papers at once, by lower-case DOI. Papers without any are left out.
pub async fn notices_many(app: &App, dois: &[String]) -> Result<HashMap<String, Vec<Notice>>> {
    let mut want: Vec<String> = dois.iter().filter(|d| askable(d)).map(|d| d.to_lowercase()).collect();
    want.sort();
    want.dedup();
    let mut out = HashMap::new();
    for c in want.chunks(30) {
        let f = c.iter().map(|d| format!("doi:{}", urlencoding::encode(d))).collect::<Vec<_>>().join(",");
        let base = format!("{}/works?filter={f}&rows={}", app.eps.crossref, c.len());
        // Asking only for the fields needed keeps the answer small; fall back to whole records if refused.
        let v = match app.http.json(req(format!("{base}&select=DOI,updated-by"))).await {
            Err(e) if e.to_string().contains("rejected") => app.http.json(req(base)).await?,
            r => r?,
        };
        for it in v.iter().flat_map(|v| v.pointer("/message/items").and_then(Value::as_array)).flatten() {
            let n = notices(it);
            if !n.is_empty() { out.insert(s(it, "/DOI").to_lowercase(), n); }
        }
    }
    Ok(out)
}

fn date(v: &Value) -> Option<String> {
    let p: Vec<i64> = v.pointer("/date-parts/0")?.as_array()?.iter().filter_map(Value::as_i64).collect();
    match p[..] {
        [y, m, d] => Some(format!("{y}-{m:02}-{d:02}")),
        [y, m] => Some(format!("{y}-{m:02}")),
        [y] => Some(y.to_string()),
        _ => None,
    }
}

fn events(m: &Value) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = vec![];
    // Publishers that share it list received / revised / accepted dates here.
    for a in m["assertion"].as_array().into_iter().flatten() {
        let (name, val) = (s(a, "/name").to_lowercase(), s(a, "/value"));
        let label = if name.contains("received") { "Received by the journal" }
            else if name.contains("revised") { "Revised" }
            else if name.contains("accepted") { "Accepted" } else { continue };
        if let Some(d) = any_date(&val) { out.push((d, label.into())) }
    }
    for (k, label) in [("published-online", "Published online"), ("published-print", "Published in print")] {
        if let Some(d) = date(&m[k]) { out.push((d, label.into())) }
    }
    if out.iter().all(|e| !e.1.starts_with("Published")) {
        if let Some(d) = date(&m["issued"]) { out.push((d, "Published".into())) }
    }
    for u in m["updated-by"].as_array().into_iter().flatten() {
        if let Some(d) = date(&u["updated"]) {
            let l = s(u, "/label");
            out.push((d, if l.is_empty() { "Updated".into() } else { l }));
        }
    }
    out
}

/// "2021-10-15" or "15 October 2021" -> ISO.
fn any_date(t: &str) -> Option<String> {
    let t = t.trim();
    let b = t.as_bytes();
    if b.len() == 10 && b[4] == b'-' && b[7] == b'-' { return Some(t.into()) }
    const M: [&str; 12] = ["jan","feb","mar","apr","may","jun","jul","aug","sep","oct","nov","dec"];
    let p: Vec<String> = t.split(|c: char| !c.is_alphanumeric()).filter(|x| !x.is_empty()).map(str::to_lowercase).collect();
    let m = p.iter().find_map(|x| M.iter().position(|m| x.starts_with(m)))? + 1;
    let y = p.iter().find(|x| x.len() == 4 && x.bytes().all(|c| c.is_ascii_digit()))?;
    let d = p.iter().filter(|x| x.len() <= 2).find_map(|x| x.parse::<u32>().ok())?;
    Some(format!("{y}-{m:02}-{d:02}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_history() {
        let m = serde_json::json!({"assertion":[{"name":"received","value":"5 March 2021"},{"name":"published","value":"2021-10-15"}],
            "published-online":{"date-parts":[[2021,10,15]]},"published-print":{"date-parts":[[2021,10]]}});
        assert_eq!(events(&m), [("2021-03-05","Received by the journal"),("2021-10-15","Published online"),("2021-10","Published in print")]
            .map(|(a,b)|(a.to_string(),b.to_string())));
    }
    #[test]
    fn reads_the_published_version() {
        let m = serde_json::json!({"relation": {"is-preprint-of": [{"id-type": "doi", "id": "10.1038/S1-X", "asserted-by": "subject"}]}});
        assert_eq!(preprint_of(&m).as_deref(), Some("10.1038/s1-x"));
        assert_eq!(preprint_of(&serde_json::json!({"relation": {}})), None);
    }
    #[test]
    fn reads_notices_and_drops_repeats() {
        let m = serde_json::json!({"updated-by": [
            {"DOI": "10.1/fix", "type": "correction", "label": "Correction", "source": "publisher", "updated": {"date-parts": [[2022, 1, 3]]}},
            {"DOI": "10.1/ret", "type": "retraction", "source": "publisher", "updated": {"date-parts": [[2023, 5, 1]]}},
            {"DOI": "10.1/ret", "type": "Retraction", "label": "Retraction", "source": "retraction-watch", "updated": {"date-parts": [[2023, 5, 1]]}},
            {"type": "expression_of_concern", "source": "retraction-watch", "updated": {"date-parts": [[2022, 11, 9]]}}]});
        let n = notices(&m);
        assert_eq!(n.iter().map(|x| x.kind.as_str()).collect::<Vec<_>>(), ["retraction", "concern", "correction"]);
        assert_eq!((n[0].label.as_str(), n[0].date.as_str(), n[1].label.as_str()), ("Retraction", "2023-05-01", "Expression of concern"));
        assert!(!askable("10.48550/arxiv.1706.03762") && askable("10.1145/1"));
    }
}
