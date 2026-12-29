//! OpenAlex: metadata, citation graph, author profiles.

use super::{path_id, plain, s};
use crate::{App, http::{DAY, Req}, ids, model::{Author, Work, YearCount}};
use anyhow::Result;
use serde_json::{Value, json};
use std::time::Duration;
use urlencoding::encode;

const LIST: &str = "id,doi,title,publication_year,publication_date,type,cited_by_count,authorships,primary_location,best_oa_location,open_access,referenced_works,is_retracted,biblio";

pub fn short(id: &str) -> String {
    id.rsplit('/').next().unwrap_or("").to_string()
}

async fn get(app: &App, path: &str, ttl: u64) -> Result<Option<Value>> {
    let key = app.settings().openalex_key;
    app.http.json(Req {
        service: "OpenAlex",
        url: format!("{}{path}", app.eps.openalex),
        header: (!key.is_empty()).then(|| ("authorization", format!("Bearer {key}"))),
        ttl,
        gap: Duration::from_millis(if key.is_empty() { 110 } else { 40 }),
    }).await
}

pub fn work(v: &Value) -> Work {
    let doi = ids::clean_doi(&s(v, "/doi"));
    let locs: Vec<&Value> = [v.pointer("/best_oa_location"), v.pointer("/primary_location")].into_iter().flatten()
        .chain(v["locations"].as_array().into_iter().flatten()).filter(|l| l.is_object()).collect();
    let mut arxiv = ids::arxiv_from_doi(&doi).unwrap_or_default();
    let mut pdfs: Vec<String> = vec![];
    for l in &locs {
        for k in ["/landing_page_url", "/pdf_url"] {
            let u = s(l, k);
            if arxiv.is_empty() { arxiv = ids::arxiv_from_url(&u).unwrap_or_default() }
            if k == "/pdf_url" && !u.is_empty() && !pdfs.contains(&u) { pdfs.push(u) }
        }
    }
    // Prefer the published venue over a repository copy.
    let published = locs.iter().find(|l| {
        let t = s(l, "/source/type");
        !t.is_empty() && t != "repository"
    });
    let venue = published.copied().or_else(|| v.get("primary_location")).unwrap_or(&Value::Null);
    let names = |k: &str| v[k].as_array().into_iter().flatten().map(|x| s(x, "/display_name")).filter(|x| !x.is_empty()).collect::<Vec<_>>();
    let ids = |k: &str| v[k].as_array().into_iter().flatten().filter_map(Value::as_str).map(short).collect::<Vec<_>>();
    Work {
        id: short(&s(v, "/id")),
        title: plain(&s(v, "/title")),
        year: v["publication_year"].as_i64().map(|y| y as i32),
        date: s(v, "/publication_date"),
        kind: s(v, "/type"),
        venue: s(venue, "/source/display_name"),
        venue_type: s(venue, "/source/type"),
        venue_core: venue.pointer("/source/is_core").and_then(Value::as_bool).unwrap_or(false),
        volume: s(v, "/biblio/volume"),
        issue: s(v, "/biblio/issue"),
        pages: match (s(v, "/biblio/first_page"), s(v, "/biblio/last_page")) {
            (a, b) if a.is_empty() || b.is_empty() || a == b => a,
            (a, b) => format!("{a}-{b}"),
        },
        authors: v["authorships"].as_array().into_iter().flatten().map(|a| Author {
            id: short(&s(a, "/author/id")),
            name: s(a, "/author/display_name"),
            orcid: s(a, "/author/orcid"),
            institution: s(a, "/institutions/0/display_name"),
        }).collect(),
        cited_by: v["cited_by_count"].as_u64(),
        is_oa: v.pointer("/open_access/is_oa").and_then(Value::as_bool),
        license: locs.iter().map(|l| s(l, "/license")).find(|l| !l.is_empty()).unwrap_or_default(),
        landing: if doi.is_empty() { s(v, "/primary_location/landing_page_url") } else { format!("https://doi.org/{doi}") },
        abstract_text: abstract_of(&v["abstract_inverted_index"]),
        topic: s(v, "/primary_topic/display_name"),
        field: s(v, "/primary_topic/field/display_name"),
        keywords: names("keywords"),
        funders: names("funders"),
        fwci: v["fwci"].as_f64(),
        percentile: v.pointer("/citation_normalized_percentile/value").and_then(Value::as_f64),
        retracted: v["is_retracted"].as_bool().unwrap_or(false),
        counts_by_year: years(&v["counts_by_year"], "cited_by_count"),
        refs: ids("referenced_works"),
        related: ids("related_works"),
        pdf_urls: pdfs,
        doi,
        arxiv,
        ..Default::default()
    }
}

fn years(v: &Value, k: &str) -> Vec<YearCount> {
    let mut out: Vec<_> = v.as_array().into_iter().flatten().filter_map(|c| Some(YearCount {
        year: c["year"].as_i64()? as i32, count: c[k].as_u64()? })).collect();
    out.sort_by_key(|c| c.year);
    out
}

/// OpenAlex ships abstracts as word -> positions.
fn abstract_of(v: &Value) -> String {
    let Some(m) = v.as_object() else { return String::new() };
    let mut w: Vec<(u64, &str)> = m.iter().flat_map(|(k, p)| {
        p.as_array().into_iter().flatten().filter_map(Value::as_u64).map(move |i| (i, k.as_str()))
    }).collect();
    w.sort_unstable();
    plain(&w.into_iter().map(|x| x.1).collect::<Vec<_>>().join(" "))
}

pub async fn by_id(app: &App, id: &str) -> Result<Option<Work>> {
    Ok(get(app, &format!("/works/{}", path_id(id)), 3 * DAY).await?.map(|v| work(&v)))
}
pub async fn by_doi(app: &App, doi: &str) -> Result<Option<Work>> {
    Ok(get(app, &format!("/works/doi:{}", path_id(doi)), 3 * DAY).await?.map(|v| work(&v)))
}
pub async fn by_pmid(app: &App, id: &str) -> Result<Option<Work>> {
    Ok(get(app, &format!("/works/pmid:{}", path_id(id)), 3 * DAY).await?.map(|v| work(&v)))
}

fn list(v: Option<Value>) -> Vec<Work> {
    v.iter().flat_map(|v| v["results"].as_array().into_iter().flatten()).map(work).filter(|w| !w.title.is_empty()).collect()
}

pub async fn search(app: &App, q: &str, n: usize) -> Result<Vec<Work>> {
    // Commas, pipes and similar have a meaning in OpenAlex queries.
    let q: String = q.chars().map(|c| if c.is_alphanumeric() || c == '-' { c } else { ' ' }).collect();
    let q = q.split_whitespace().collect::<Vec<_>>().join(" ");
    if q.is_empty() { return Ok(vec![]) }
    Ok(list(get(app, &format!("/works?search={}&per_page={n}&select={LIST}", encode(&q)), 7 * DAY).await?))
}

/// Many works at once, by `openalex` or `doi`. OpenAlex takes up to 100 values per filter.
pub async fn batch(app: &App, field: &str, vals: &[String]) -> Result<Vec<Work>> {
    let mut out = vec![];
    for c in vals.chunks(100) {
        let joined = c.iter().map(|v| encode(v).into_owned()).collect::<Vec<_>>().join("|");
        out.extend(list(get(app, &format!("/works?filter={field}:{joined}&per_page=100&select={LIST}"), 7 * DAY).await?));
    }
    Ok(out)
}

pub async fn citing(app: &App, id: &str, sort: &str, page: usize, per: usize) -> Result<(u64, Vec<Work>)> {
    let v = get(app, &format!("/works?filter=cites:{id}&sort={sort}&page={page}&per_page={per}&select={LIST}"), DAY).await?;
    let total = v.as_ref().and_then(|v| v.pointer("/meta/count")).and_then(Value::as_u64).unwrap_or(0);
    Ok((total, list(v)))
}

/// (author id, name, number of papers citing `id`)
pub async fn citing_authors(app: &App, id: &str) -> Result<Vec<(String, String, u64)>> {
    let v = get(app, &format!("/works?filter=cites:{id}&group_by=authorships.author.id&per_page=100"), DAY).await?;
    Ok(v.iter().flat_map(|v| v["group_by"].as_array().into_iter().flatten())
        .map(|g| (short(&s(g, "/key")), s(g, "/key_display_name"), g["count"].as_u64().unwrap_or(0)))
        .filter(|g| g.0.starts_with('A')).collect())
}

fn profile(a: &Value) -> Value {
    let inst = a["last_known_institutions"].as_array().into_iter().flatten()
        .map(|i| json!({"name": s(i, "/display_name"), "country": s(i, "/country_code")})).collect::<Vec<_>>();
    let mut aff = a["affiliations"].as_array().into_iter().flatten().map(|x| {
        let y: Vec<i64> = x["years"].as_array().into_iter().flatten().filter_map(Value::as_i64).collect();
        json!({"name": s(x, "/institution/display_name"), "from": y.iter().min(), "to": y.iter().max()})
    }).collect::<Vec<_>>();
    aff.sort_by_key(|x| std::cmp::Reverse(x["to"].as_i64()));
    aff.truncate(8);
    json!({
        "id": short(&s(a, "/id")), "name": s(a, "/display_name"), "orcid": s(a, "/orcid"),
        "institutions": inst, "affiliations": aff,
        "works": a["works_count"], "cited_by": a["cited_by_count"],
        "h_index": a.pointer("/summary_stats/h_index"),
        "topics": a["topics"].as_array().into_iter().flatten().take(5).map(|t| s(t, "/display_name")).collect::<Vec<_>>(),
        "by_year": years(&a["counts_by_year"], "works_count"),
    })
}

pub async fn authors(app: &App, ids: &[String]) -> Result<Vec<Value>> {
    let mut out = vec![];
    for c in ids.chunks(100) {
        if let Some(v) = get(app, &format!("/authors?filter=openalex:{}&per_page=100", c.join("|")), 7 * DAY).await? {
            out.extend(v["results"].as_array().into_iter().flatten().map(profile));
        }
    }
    let pos = |v: &Value| ids.iter().position(|i| v["id"] == i.as_str()).unwrap_or(usize::MAX);
    out.sort_by_key(pos);
    Ok(out)
}

pub async fn author(app: &App, id: &str) -> Result<Option<Value>> {
    Ok(get(app, &format!("/authors/{}", path_id(id)), 7 * DAY).await?.map(|a| profile(&a)))
}

pub async fn author_works(app: &App, id: &str, sort: &str, page: usize) -> Result<(u64, Vec<Work>)> {
    let v = get(app, &format!("/works?filter=authorships.author.id:{}&sort={sort}&page={page}&per_page=50&select={LIST}", encode(id)), DAY).await?;
    let total = v.as_ref().and_then(|v| v.pointer("/meta/count")).and_then(Value::as_u64).unwrap_or(0);
    Ok((total, list(v)))
}

pub async fn recent(app: &App, q: &str, from: &str) -> Result<Vec<Work>> {
    let mut w = list(get(app, &format!("/works?search={}&filter=from_publication_date:{from}&per_page=25&select={LIST}", encode(q)), DAY).await?);
    w.sort_by(|a, b| b.date.cmp(&a.date));
    Ok(w)
}

/// The newest papers matching a filter, asked afresh each time. Also returns how many match in all.
pub async fn newest(app: &App, filter: &str, from: &str) -> Result<(u64, Vec<Work>)> {
    let v = get(app, &format!("/works?filter={filter},from_publication_date:{from}&sort=publication_date:desc&per_page=100&select={LIST}"), 0).await?;
    let total = v.as_ref().and_then(|v| v.pointer("/meta/count")).and_then(Value::as_u64).unwrap_or(0);
    Ok((total, list(v)))
}

pub async fn volume(app: &App, q: &str) -> Result<Vec<YearCount>> {
    let v = get(app, &format!("/works?search={}&group_by=publication_year&per_page=100", encode(q)), DAY).await?;
    let mut out: Vec<YearCount> = v.iter().flat_map(|v| v["group_by"].as_array().into_iter().flatten())
        .filter_map(|g| Some(YearCount { year: s(g, "/key").parse().ok().or(g["key"].as_i64().map(|k| k as i32))?, count: g["count"].as_u64()? })).collect();
    out.sort_by_key(|c| c.year);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rebuilds_abstract_and_ids() {
        let v = json!({"id":"https://openalex.org/W1","doi":"https://doi.org/10.48550/arXiv.2301.00001","title":"A <i>B</i> &amp; C",
            "abstract_inverted_index":{"world":[1],"Hello":[0],"again":[2]},"publication_year":2023,
            "primary_location":{"pdf_url":"https://arxiv.org/pdf/2301.00001","source":{"display_name":"arXiv","type":"repository"}}});
        let w = work(&v);
        assert_eq!((w.id.as_str(), w.arxiv.as_str(), w.title.as_str(), w.abstract_text.as_str()), ("W1", "2301.00001", "A B & C", "Hello world again"));
        assert_eq!(w.venue_type, "repository");
    }
}
