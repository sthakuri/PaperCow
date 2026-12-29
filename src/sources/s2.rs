//! Semantic Scholar: recommendations, citation contexts, and a fallback when
//! OpenAlex does not have a paper yet.

use super::{path_id, plain, s};
use crate::{App, http::{DAY, Req}, model::{Author, Work}};
use anyhow::Result;
use serde_json::Value;
use std::{sync::atomic::Ordering, time::Duration};

const F: &str = "title,year,publicationDate,venue,publicationVenue,authors,citationCount,externalIds,openAccessPdf,publicationTypes";

const REFUSED: &str = "Semantic Scholar didn't accept your API key, so PaperCow asked without it, which is slower and more often limited. Replace or clear the key in Settings.";

async fn get(app: &App, path: &str) -> Result<Option<Value>> {
    let key = Some(app.settings().s2_key).filter(|k| !k.is_empty() && !app.s2_key_refused.load(Ordering::Relaxed));
    let req = |key: Option<String>| Req {
        service: "Semantic Scholar",
        url: format!("{}{path}", app.eps.s2),
        header: key.map(|k| ("x-api-key", k)),
        ttl: 3 * DAY,
        gap: Duration::from_millis(1100), // one request per second, with or without a key
    };
    match app.http.json(req(key.clone())).await {
        // A bad key is refused everywhere; the public API still answers without one.
        Err(e) if key.is_some() && e.to_string().contains("refused the request") => {
            app.s2_key_refused.store(true, Ordering::Relaxed);
            app.http.json(req(None)).await
        }
        r => r,
    }
}

/// Panel warnings, with a word about the key when Semantic Scholar refused it.
pub fn with_note(app: &App, mut w: Vec<String>) -> Vec<String> {
    w.retain(|m| !m.starts_with("Semantic Scholar refused"));
    if app.s2_key_refused.load(Ordering::Relaxed) && !app.settings().s2_key.is_empty() { w.insert(0, REFUSED.into()) }
    w
}

/// The ID Semantic Scholar understands for this paper.
pub fn key(w: &Work) -> Option<String> {
    if !w.s2_id.is_empty() { return Some(w.s2_id.clone()) }
    if !w.arxiv.is_empty() { return Some(format!("ARXIV:{}", w.arxiv)) }
    (!w.doi.is_empty()).then(|| format!("DOI:{}", w.doi))
}

pub fn work(v: &Value) -> Work {
    let doi = s(v, "/externalIds/DOI").to_lowercase();
    let vt = s(v, "/publicationVenue/type");
    let s2_id = s(v, "/paperId");
    Work {
        landing: if !doi.is_empty() { format!("https://doi.org/{doi}") }
            else if !s2_id.is_empty() { format!("https://www.semanticscholar.org/paper/{s2_id}") } else { String::new() },
        arxiv: s(v, "/externalIds/ArXiv").to_lowercase(),
        title: plain(&s(v, "/title")),
        year: v["year"].as_i64().map(|y| y as i32),
        date: s(v, "/publicationDate"),
        venue_type: if s(v, "/venue") == "arXiv.org" { "repository".into() } else { vt },
        venue: s(v, "/venue"),
        authors: v["authors"].as_array().into_iter().flatten().map(|a| Author { name: s(a, "/name"), ..Default::default() }).collect(),
        cited_by: v["citationCount"].as_u64(),
        pdf_urls: Some(s(v, "/openAccessPdf/url")).filter(|u| !u.is_empty()).into_iter().collect(),
        abstract_text: plain(&s(v, "/abstract")),
        field: s(v, "/s2FieldsOfStudy/0/category"),
        s2_id,
        doi,
        ..Default::default()
    }
}

pub async fn paper(app: &App, key: &str) -> Result<Option<Work>> {
    Ok(get(app, &format!("/graph/v1/paper/{}?fields={F},abstract,s2FieldsOfStudy", path_id(key))).await?.map(|v| work(&v)))
}

/// `edge` is "references" or "citations".
pub async fn edges(app: &App, key: &str, edge: &str) -> Result<Vec<Work>> {
    let field = if edge == "references" { "citedPaper" } else { "citingPaper" };
    let v = get(app, &format!("/graph/v1/paper/{}/{edge}?fields={F},contexts,isInfluential&limit=500", path_id(key))).await?;
    Ok(v.iter().flat_map(|v| v["data"].as_array().into_iter().flatten()).map(|e| {
        let mut w = work(&e[field]);
        w.influential = e["isInfluential"].as_bool().unwrap_or(false);
        w.contexts = e["contexts"].as_array().into_iter().flatten().filter_map(Value::as_str).map(plain).filter(|c| !c.is_empty()).collect();
        w.context = w.contexts.first().cloned().unwrap_or_default();
        w
    }).filter(|w| !w.title.is_empty()).collect())
}

pub async fn recommended(app: &App, key: &str, cs: bool) -> Result<Vec<Work>> {
    let pool = if cs { "all-cs" } else { "recent" };
    let v = get(app, &format!("/recommendations/v1/papers/forpaper/{}?from={pool}&limit=40&fields={F}", path_id(key))).await?;
    Ok(v.iter().flat_map(|v| v["recommendedPapers"].as_array().into_iter().flatten()).map(work).filter(|w| !w.title.is_empty()).collect())
}
