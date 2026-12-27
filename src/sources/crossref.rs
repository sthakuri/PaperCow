//! Crossref: the dated history of a published paper.

use super::{path_id, s};
use crate::{App, http::{DAY, Req}};
use anyhow::Result;
use serde_json::Value;
use std::time::Duration;

/// (date, label) pairs such as ("2021-10-15", "Published online").
pub async fn history(app: &App, doi: &str) -> Result<Vec<(String, String)>> {
    let v = app.http.json(Req {
        service: "Crossref",
        url: format!("{}/works/{}", app.eps.crossref, path_id(doi)),
        header: None, ttl: 3 * DAY, gap: Duration::from_millis(100),
    }).await?;
    Ok(v.map(|v| events(&v["message"])).unwrap_or_default())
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
}
