//! Runs the real program against stand-ins for every outside service.
//! The people, counts and news below are made up; only the response shapes are real.
//!
//! `cargo test --test e2e hold -- --ignored --nocapture` keeps the stand-ins
//! running on port 7499 so you can click through the app offline.

use axum::{Json, Router, extract::{Path, Query, Request}, http::{HeaderMap, StatusCode}, response::{IntoResponse, Response}, routing::{get, post}};
use serde_json::{Value, json};
use std::{collections::HashMap, process::{Child, Command, Stdio}, time::Duration};

const TITLE: &str = "Trace-based Just-in-Time Type Specialization for Dynamic Languages";
const REFS: [&str; 6] = ["Dynamo: A transparent dynamic optimization system", "Compilers: Principles, techniques, and tools", "An efficient implementation of SELF, a dynamically-typed object-oriented language based on prototypes",
    "Trace fragment selection within method-based JVMs", "HotpathVM: An effective JIT compiler for resource-constrained devices", "A trace-based Java JIT compiler retrofitted from a method-based compiler"];

fn author(n: usize) -> Value {
    json!({"author": {"id": format!("https://openalex.org/A{n}"), "display_name": format!("Test Author {n}"), "orcid": null}, "institutions": [{"display_name": "Example University"}]})
}
fn oa(id: usize, title: &str, year: i64, cites: u64, authors: &[usize], refs: &[usize]) -> Value {
    json!({"id": format!("https://openalex.org/W{id}"), "doi": format!("https://doi.org/10.5555/{id}"), "title": title, "publication_year": year, "publication_date": format!("{year}-06-15"),
        "type": "article", "cited_by_count": cites, "authorships": authors.iter().map(|a| author(*a)).collect::<Vec<_>>(), "is_retracted": false,
        "primary_location": {"landing_page_url": format!("https://doi.org/10.5555/{id}"), "pdf_url": null, "license": null, "source": {"display_name": "Test Conference on Languages", "type": "conference", "is_core": true}},
        "open_access": {"is_oa": true}, "referenced_works": refs.iter().map(|r| format!("https://openalex.org/W{r}")).collect::<Vec<_>>()})
}
fn main_work(base: &str) -> Value {
    let mut w = oa(1, TITLE, 2009, 540, &[1, 2, 3], &[100, 101, 102, 103, 104, 105]);
    w["doi"] = json!("https://doi.org/10.1145/1542476.1542528");
    w["best_oa_location"] = json!({"pdf_url": format!("{base}/files/paper.pdf"), "landing_page_url": "https://example.org/x", "source": {"type": "repository"}});
    w["abstract_inverted_index"] = json!({"Dynamic": [0], "languages": [1], "are": [2], "hard": [3], "to": [4], "compile.": [5]});
    w["fwci"] = json!(21.4);
    w["citation_normalized_percentile"] = json!({"value": 0.998});
    w["primary_topic"] = json!({"display_name": "Parallel Computing and Optimization Techniques", "field": {"display_name": "Computer Science"}});
    w["keywords"] = json!([{"display_name": "Just-in-time compilation"}, {"display_name": "JavaScript"}]);
    w["counts_by_year"] = json!((2012..=2026).rev().map(|y| json!({"year": y, "cited_by_count": 20 + (y * 7) % 23})).collect::<Vec<_>>());
    w["related_works"] = json!(["https://openalex.org/W301", "https://openalex.org/W302"]);
    w
}
fn citing() -> Vec<Value> {
    (0..45).map(|i| oa(200 + i, &format!("Follow-up study {i} on tracing compilers"), 2009 + (i as i64 * 5) % 17, 300 - i as u64 * 6, &[10 + i % 5, 20 + i % 7], &[100, 1])).collect()
}
fn reference(id: usize) -> Value { oa(id, REFS[id - 100], [2000, 1986, 1989, 2005, 2006, 2011][id - 100].min(2008), 900 - id as u64, &[10 + id % 3], &[]) }

fn any(base: &str, id: usize) -> Option<Value> {
    match id { 1 => Some(main_work(base)), 100..=105 => Some(reference(id)), 200..=244 => Some(citing().swap_remove(id - 200)),
        301 => Some(oa(301, "Tracing the meta-level: a tracing JIT compiler", 2009, 200, &[10], &[100, 102, 104])), 
        // A preprint, and the paper it became.
        400 => { let mut w = oa(400, "Tracing everything everywhere", 2023, 2, &[1], &[100]); w["type"] = json!("preprint"); w["primary_location"]["source"] = json!({"display_name": "bioRxiv", "type": "repository"}); Some(w) }
        401 => { let mut w = oa(401, "Tracing everything everywhere", 2024, 9, &[1], &[100]); w["biblio"] = json!({"volume": "7", "issue": "3", "first_page": "21", "last_page": "40"}); Some(w) }
        302 => Some(oa(302, "Unrelated gardening paper", 2001, 3, &[77], &[])), _ => None }
}

async fn works(Query(q): Query<HashMap<String, String>>, base: String) -> Response {
    let f = q.get("filter").cloned().unwrap_or_default();
    // Crossref, asked for many DOIs at once. One reference has been retracted.
    if q.contains_key("rows") {
        let items: Vec<Value> = f.split(',').filter_map(|d| d.strip_prefix("doi:")).map(|d| json!({"DOI": d, "updated-by": if d.ends_with("/103") {
            json!([{"DOI": "10.5555/ret103", "type": "retraction", "label": "Retraction", "source": "retraction-watch", "updated": {"date-parts": [[2012, 3, 1]]}}]) } else { json!([]) }})).collect();
        return Json(json!({"message": {"items": items}})).into_response();
    }
    if q.get("group_by").is_some_and(|g| g.contains("author")) {
        return Json(json!({"group_by": [{"key": "https://openalex.org/A10", "key_display_name": "Test Author 10", "count": 11}, {"key": "https://openalex.org/A1", "key_display_name": "Test Author 1", "count": 9}, {"key": "https://openalex.org/A21", "key_display_name": "Test Author 21", "count": 4}]})).into_response();
    }
    if q.contains_key("group_by") { return Json(json!({"group_by": (2010..=2026).map(|y| json!({"key": y.to_string(), "count": 40 + (y - 2010) * 9})).collect::<Vec<_>>()})).into_response() }
    let list: Vec<Value> = if let Some(ids) = f.strip_prefix("openalex:") { ids.split('|').filter_map(|i| any(&base, i[1..].parse().ok()?)).collect() }
        else if let Some(d) = f.strip_prefix("doi:") { d.split('|').filter_map(|i| any(&base, i.rsplit('/').next()?.parse().ok()?)).collect() }
        else if f.starts_with("cites:W1,from_publication_date") {
            // Two more papers turn up after the first look. Only one test asks this.
            static ASKED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
            let known = ASKED.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0;
            citing().into_iter().take(if known { 5 } else { 7 }).collect()
        }
        else if f.starts_with("title_and_abstract.search:") { citing().into_iter().take(3).collect() }
        else if f.starts_with("cites:W1") {
            let mut l = citing();
            match q["sort"].as_str() { "publication_date:asc" => l.sort_by_key(|w| w["publication_year"].as_i64()), "publication_date:desc" => l.sort_by_key(|w| -w["publication_year"].as_i64().unwrap()), _ => {} }
            let per: usize = q["per_page"].parse().unwrap();
            let page: usize = q.get("page").map_or(1, |p| p.parse().unwrap());
            let part: Vec<Value> = l.iter().skip((page - 1) * per).take(per).cloned().collect();
            return Json(json!({"meta": {"count": l.len()}, "results": part})).into_response();
        }
        else if f.starts_with("authorships.author.id:") { citing().into_iter().take(8).collect() }
        else if let Some(s) = q.get("search") {
            if s.contains("Trace") || s.contains("tracemonkey") { vec![main_work(&base), citing().remove(0)] }
            else if f.starts_with("from_publication_date") { citing().into_iter().take(6).collect() } else { vec![] }
        } else { return StatusCode::BAD_REQUEST.into_response() };
    Json(json!({"meta": {"count": list.len()}, "results": list})).into_response()
}

fn profile(n: usize) -> Value {
    json!({"id": format!("https://openalex.org/A{n}"), "display_name": format!("Test Author {n}"), "orcid": "https://orcid.org/0000-0000-0000-0000", "works_count": 40 + n, "cited_by_count": 1000 + n,
        "summary_stats": {"h_index": 12}, "last_known_institutions": [{"display_name": "Example University", "country_code": "US"}],
        "affiliations": [{"institution": {"display_name": "Example University"}, "years": [2024, 2019]}, {"institution": {"display_name": "Sample Institute"}, "years": [2018, 2012]}],
        "topics": [{"display_name": "Compilers"}, {"display_name": "Type systems"}], "counts_by_year": (2014..=2026).map(|y| json!({"year": y, "works_count": y % 5 + 1})).collect::<Vec<_>>()})
}

fn s2_paper(id: usize, title: &str) -> Value {
    json!({"paperId": format!("{id:040}"), "title": title, "year": 2010, "venue": "Test Venue", "authors": [{"authorId": "1", "name": "Test Author"}], "citationCount": 5, "externalIds": {"DOI": format!("10.5555/{id}")}, "openAccessPdf": null})
}

async fn claude(h: HeaderMap, Json(b): Json<Value>) -> Response {
    if h.get("authorization").and_then(|v| v.to_str().ok()) != Some("Bearer test-key") { return (StatusCode::UNAUTHORIZED, Json(json!({"error": {"message": "bad key"}}))).into_response() }
    if h.get("anthropic-version").is_none() || b.get("temperature").is_some() { return (StatusCode::BAD_REQUEST, Json(json!({"error": {"message": "bad request"}}))).into_response() }
    if b["stream"] == true {
        // A picture comes before the text it goes with.
        if let Some(l) = b["messages"].as_array().unwrap().last().unwrap()["content"].as_array() {
            let ok = l[0]["type"] == "image" && l[0]["source"] == json!({"type": "base64", "media_type": "image/png", "data": "iVBORw0K"}) && l[1]["type"] == "text" && l[1]["text"].as_str().unwrap().contains("<passage>\nfinds hot loops\n</passage>");
            let s = format!("data: {}\n\ndata: {{\"type\":\"message_delta\",\"delta\":{{\"stop_reason\":\"end_turn\"}}}}\n\n", json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": if ok { "Saw the picture [p. 1]." } else { "Wrong request." }}}));
            return ([("content-type", "text/event-stream")], s).into_response();
        }
        let parts = ["It uses trace-based compilation [p. 1]. The authors say \"We present a trace-based compilation ", "technique for dynamic languages\" [p. 1].\n\n- **Gap:** they never say \"this works for every program ever written\"."];
        let mut s = String::from("event: message_start\ndata: {\"type\":\"message_start\"}\n\n");
        for p in parts { s += &format!("event: content_block_delta\ndata: {}\n\n", json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": p}})) }
        s += "event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"}}\n\n";
        return ([("content-type", "text/event-stream")], s).into_response();
    }
    let mut out = serde_json::Map::new();
    for k in b["output_config"]["format"]["schema"]["required"].as_array().unwrap() { out.insert(k.as_str().unwrap().into(), json!([])); }
    if b["output_config"]["format"]["schema"]["required"] == json!(["items"]) {
        return Json(json!({"stop_reason": "end_turn", "content": [{"type": "text", "text": json!({"items": [{"n": 1, "stance": "supports", "sentence": 1, "reason": "Builds on its trace trees"}]}).to_string()}]})).into_response();
    }
    if b["output_config"]["format"]["schema"]["required"] == json!(["symbols"]) {
        return Json(json!({"stop_reason": "end_turn", "content": [{"type": "text", "text": json!({"symbols": [{"symbol": "t", "meaning": "a trace", "quote": "where t is the length of a trace"}, {"symbol": "q", "meaning": "made up", "quote": "q is nowhere in this paper"}]}).to_string()}]})).into_response();
    }
    out.insert("summary".into(), json!("A summary."));
    out.insert("search_phrase".into(), json!("tracing JIT"));
    out.insert("methodology".into(), json!([{"text": "Traces hot loops.", "quote": "We present a trace-based compilation technique", "inferred": false}, {"text": "Invented.", "quote": "we surveyed ten thousand developers", "inferred": false}]));
    Json(json!({"stop_reason": "end_turn", "content": [{"type": "text", "text": Value::Object(out).to_string()}]})).into_response()
}

/// A Zotero web library: user 123, key "zkey".
fn zotero(base: String) -> Router {
    let ok = |h: &HeaderMap| h.get("zotero-api-key").is_some_and(|k| k == "zkey");
    let item = |key: &str, data: Value| json!({"key": key, "data": data});
    Router::new()
        .route("/users/123/collections", get(move |h: HeaderMap| async move {
            if !ok(&h) { return StatusCode::FORBIDDEN.into_response() }
            Json(json!([{"key": "COLL0001", "data": {"name": "Tracing", "parentCollection": false}, "meta": {"numItems": 4}},
                        {"key": "COLL0002", "data": {"name": "Old", "parentCollection": "COLL0001"}, "meta": {"numItems": 0}}])).into_response()
        }))
        .route("/users/123/collections/COLL0001/items/top", get(move |h: HeaderMap| async move {
            if !ok(&h) { return StatusCode::FORBIDDEN.into_response() }
            Json(json!([item("ITEM0001", json!({"itemType": "conferencePaper", "title": TITLE, "DOI": "10.1145/1542476.1542528", "tags": [{"tag": "Compilers"}, {"tag": "Automatic", "type": 1}]})),
                        item("ATT00002", json!({"itemType": "attachment", "title": "notes.pdf", "contentType": "application/pdf", "linkMode": "imported_file"})),
                        item("NOTE0003", json!({"itemType": "note", "note": "hi"})),
                        item("ITEM0004", json!({"itemType": "book", "title": "Unfindable book", "extra": "DOI: 10.9999/nothing"}))])).into_response()
        }))
        .route("/users/123/groups", get(move |h: HeaderMap| async move {
            if !ok(&h) { return StatusCode::FORBIDDEN.into_response() }
            Json(json!([{"id": 555, "data": {"id": 555, "name": "Compiler Lab"}}])).into_response()
        }))
        .route("/groups/555/collections", get(|| async { Json(json!([{"key": "GCOL0001", "data": {"name": "Shared", "parentCollection": false}, "meta": {"numItems": 1}}])) }))
        // The same item key as in the user's own library, on purpose.
        .route("/groups/555/collections/GCOL0001/items/top", get(move || async move { Json(json!([item("ITEM0001", json!({"itemType": "journalArticle", "title": "Tracing the meta-level: a tracing JIT compiler", "DOI": "10.5555/301"}))])) }))
        .route("/users/123/items/{k}/children", get(|Path(k): Path<String>| async move {
            Json(if k == "ITEM0001" { json!([{"key": "FILE0001", "data": {"itemType": "attachment", "contentType": "application/pdf", "linkMode": "imported_file", "filename": "t.pdf"}}]) } else { json!([]) })
        }))
        .route("/users/123/items/{k}/file", get(move |Path(k): Path<String>, h: HeaderMap| async move {
            if !ok(&h) { return StatusCode::FORBIDDEN.into_response() }
            match k.as_str() {
                // Like Zotero's file storage: a redirect to another address.
                "FILE0001" => (StatusCode::FOUND, [("location", format!("{base}/files/paper.pdf"))]).into_response(),
                "ATT00002" => ([("content-type", "application/pdf")], make_pdf(&[&["My own reading notes on compilers and other topics", "These are notes I wrote myself and saved as a PDF file in Zotero for later."]])).into_response(),
                _ => StatusCode::NOT_FOUND.into_response(),
            }
        }))
}

/// Semantic Scholar refuses a revoked key with 403, but answers without one.
fn bad_s2_key(h: &HeaderMap) -> bool { h.get("x-api-key").is_some_and(|k| k == "revoked") }

fn mock(base: String, pdf: Vec<u8>) -> Router {
    let (b1, b2) = (base.clone(), base.clone());
    Router::new()
        .merge(zotero(base))
        .route("/works", get(move |q| works(q, b1)))
        .route("/works/{*id}", get(move |Path(id): Path<String>| async move {
            if id == "10.1145/1542476.1542528" { return Json(json!({"message": {"assertion": [{"name": "received", "value": "14 November 2008"}], "published-online": {"date-parts": [[2009, 6, 15]]},
                "updated-by": [{"DOI": "10.1145/fix1", "type": "correction", "label": "Correction", "source": "publisher", "updated": {"date-parts": [[2010, 1, 5]]}}]}})).into_response() }
            if id == "10.5555/400" { return Json(json!({"message": {"relation": {"is-preprint-of": [{"id-type": "doi", "id": "10.5555/401"}]}}})).into_response() }
            let n = if id == "doi:10.1145/1542476.1542528" { Some(1) } else { id.trim_start_matches("doi:10.5555/").trim_start_matches('W').parse().ok() };
            n.and_then(|n| any(&b2, n)).map_or(StatusCode::NOT_FOUND.into_response(), |w| Json(w).into_response())
        }))
        .route("/authors", get(|Query(q): Query<HashMap<String, String>>| async move { Json(json!({"results": q["filter"][9..].split('|').map(|i| profile(i[1..].parse().unwrap())).collect::<Vec<_>>()})) }))
        .route("/authors/{id}", get(|Path(id): Path<String>| async move { Json(profile(id[1..].parse().unwrap())) }))
        .route("/graph/v1/paper/{*p}", get(|Path(p): Path<String>, h: HeaderMap| async move {
            if bad_s2_key(&h) { return (StatusCode::FORBIDDEN, Json(json!({"message": "Forbidden"}))).into_response() }
            if p.ends_with("/references") { Json(json!({"data": [{"citedPaper": s2_paper(100, REFS[0]), "contexts": [], "isInfluential": false}]})).into_response() }
            else if p.ends_with("/citations") { Json(json!({"data": [{"citingPaper": s2_paper(200, "Follow-up study 0 on tracing compilers"), "contexts": ["We build on their <b>trace trees</b>."], "isInfluential": true},
                {"citingPaper": s2_paper(201, "Follow-up study 1 on tracing compilers"), "contexts": ["Tracing helps loops [3].", "In contrast to their results, we could not reproduce the speedups on our machines."], "isInfluential": false}]})).into_response() }
            else { StatusCode::NOT_FOUND.into_response() }
        }))
        .route("/recommendations/v1/papers/forpaper/{*p}", get(|h: HeaderMap| async move {
            if bad_s2_key(&h) { return (StatusCode::FORBIDDEN, Json(json!({"message": "Forbidden"}))).into_response() }
            Json(json!({"recommendedPapers": [s2_paper(301, "Tracing the meta-level: a tracing JIT compiler")]})).into_response()
        }))
        .route("/rss/search", get(|| async { r#"<rss><channel><item><title>Browsers get faster - Example Times</title><link>https://example.com/a</link><pubDate>Tue, 03 Mar 2026 08:00:00 GMT</pubDate><source url="x">Example Times</source></item></channel></rss>"# }))
        .route("/api/v1/search", get(|| async { StatusCode::BAD_REQUEST }))
        .route("/repos/{o}/{r}", get(|Path((o, r)): Path<(String, String)>| async move {
            if (o.as_str(), r.as_str()) != ("example", "tracer") { return StatusCode::NOT_FOUND.into_response() }
            Json(json!({"full_name": "example/tracer", "size": 640, "stargazers_count": 1200, "archived": false, "pushed_at": "2026-11-02T00:00:00Z"})).into_response()
        }))
        .route("/search/repositories", get(|| async { Json(json!({"items": [{"full_name": "example/tracer", "html_url": "https://github.com/example/tracer", "description": "A tracing JIT", "stargazers_count": 1200, "language": "Rust", "pushed_at": "2026-11-02T00:00:00Z"}]})) }))
        .route("/{lang}/4.0.0_best_int/{file}", get(|Path((lang, file)): Path<(String, String)>| async move {
            if (lang.as_str(), file.as_str()) == ("deu", "deu.traineddata.gz") { vec![0x1f_u8, 0x8b, 1, 2].into_response() } else { "a web page".into_response() }
        }))
        .route("/v1/messages", post(claude))
        .route("/files/paper.pdf", get(move || async move { ([("content-type", "application/pdf")], pdf) }))
        .route("/landing", get(|| async { ([("content-type", "text/html")], r#"<html><meta name="citation_doi" content="10.1145/1542476.1542528"></html>"#) }))
        .fallback(|r: Request| async move { eprintln!("not mocked: {}", r.uri()); StatusCode::NOT_FOUND })
}

/// A minimal PDF with real, extractable text.
fn make_pdf(pages: &[&[&str]]) -> Vec<u8> {
    let mut objs = vec!["<</Type/Catalog/Pages 2 0 R>>".to_string(), format!("<</Type/Pages/Count {}/Kids[{}]>>", pages.len(), (0..pages.len()).map(|i| format!("{} 0 R", 4 + i * 2)).collect::<Vec<_>>().join(" ")),
        "<</Type/Font/Subtype/Type1/BaseFont/Helvetica/Encoding/WinAnsiEncoding>>".into()];
    for (i, p) in pages.iter().enumerate() {
        let body: String = p.iter().map(|l| format!("({}) Tj T*\n", l.replace('(', "\\(").replace(')', "\\)"))).collect();
        let s = format!("BT /F1 10 Tf 14 TL 50 740 Td\n{body}ET");
        objs.push(format!("<</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]/Resources<</Font<</F1 3 0 R>>>>/Contents {} 0 R>>", 5 + i * 2));
        objs.push(format!("<</Length {}>>stream\n{s}\nendstream", s.len()));
    }
    let (mut o, mut at) = (String::from("%PDF-1.4\n"), vec![]);
    for (i, x) in objs.iter().enumerate() { at.push(o.len()); o += &format!("{} 0 obj\n{x}\nendobj\n", i + 1) }
    let xref = o.len();
    o += &format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1);
    for a in at { o += &format!("{a:010} 00000 n \n") }
    (o + &format!("trailer<</Size {}/Root 1 0 R>>\nstartxref\n{xref}\n%%EOF", objs.len() + 1)).into_bytes()
}

fn sample_pdf() -> Vec<u8> {
    make_pdf(&[&["Trace-based Just-in-Time Type Specialization for Dynamic", "Languages", "Test Author 1", "Abstract", "Dynamic languages are more difficult to compile than statically typed ones.",
          "We present a trace-based compilation technique for dynamic languages that finds hot loops.", "RQ1: How much faster do programs run with traces?",
          "This text is long enough to be read by the tool, because short files are treated as scans.", "Our approach records a loop and then compiles it. Type stability [1] matters here."],
        &["7. Evaluation", "We evaluate our implementation on the SunSpider benchmark suite of 26 programs.", "We compared our system with SquirrelFish and V8 as baselines on a MacBook Pro.",
          "All reported numbers are averaged over 10 runs, and the mean speedup is 2.9x on this suite.",
          "The speedup over SquirrelFish was significant, t(25) = 2.20, p < .01, on this suite.", "Our code is available at https://github.com/example/tracer for anyone to use.", "10. Future Work", "We plan to support more ways of linking traces together in later versions.",
          "References", "[1] V. Bala, E. Duesterwald. Dynamo: A transparent dynamic optimization system. 2000.", "[2] Mozilla. Firefox web browser. http://www.mozilla.com."]])
}

struct Running(Child);
impl Drop for Running { fn drop(&mut self) { let _ = self.0.kill(); let _ = self.0.wait(); } }

async fn start(port: u16) -> (String, tempfile::TempDir, Running, String) {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let up = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(axum::serve(l, mock(up.clone(), sample_pdf())).into_future());
    let dir = tempfile::tempdir().unwrap();
    let (base, run) = launch(port, dir.path(), &up).await;
    (base, dir, run, up)
}
async fn launch(port: u16, dir: &std::path::Path, up: &str) -> (String, Running) {
    let mut c = Command::new(env!("CARGO_BIN_EXE_papercow"));
    c.args(["--no-open", "--port", &port.to_string(), "--data-dir"]).arg(dir).stdout(Stdio::null()).env("PAPERCOW_ALLOW_LOCAL", "1").env("NO_PROXY", "127.0.0.1");
    for k in ["OPENALEX", "S2", "ARXIV_API", "ARXIV_WEB", "CROSSREF", "GOOGLE_NEWS", "HN", "GITHUB", "GITLAB", "ZENODO", "HF", "OSF", "ANTHROPIC", "ZOTERO", "OCR_DATA"] { c.env(format!("PAPERCOW_{k}_URL"), up); }
    for k in ["ANTHROPIC_API_KEY", "OPENAI_API_KEY", "OPENALEX_API_KEY", "S2_API_KEY", "ZOTERO_API_KEY"] { c.env_remove(k); }
    let run = Running(c.spawn().unwrap());
    let base = format!("http://127.0.0.1:{port}/api");
    for _ in 0..100 { if client().get(format!("{base}/library")).send().await.is_ok() { return (base, run) } tokio::time::sleep(Duration::from_millis(50)).await }
    panic!("the program did not start");
}
fn client() -> reqwest::Client { reqwest::Client::builder().no_proxy().build().unwrap() }
async fn g(u: String) -> Value { client().get(&u).send().await.unwrap().error_for_status().unwrap_or_else(|e| panic!("{e}")).json().await.unwrap() }
async fn p(u: String, b: Value) -> (u16, Value) { let r = client().post(u).header("x-papercow", "1").json(&b).send().await.unwrap(); (r.status().as_u16(), r.json().await.unwrap()) }

#[tokio::test]
async fn opens_a_doi_and_fills_every_panel() {
    let (b, _d, _r, up) = start(7491).await;
    let (st, v) = p(format!("{b}/open"), json!({"input": "https://doi.org/10.1145/1542476.1542528"})).await;
    assert_eq!(st, 200, "{v}");
    let paper = &v["paper"];
    assert_eq!(paper["work"]["title"], TITLE);
    assert_eq!(paper["has_pdf"], true, "{}", v["notes"]);
    assert!(paper["text_chars"].as_u64().unwrap() > 500);
    assert!(v["bibtex"].as_str().unwrap().starts_with("@inproceedings{12009trace"));
    let u = format!("{b}/papers/{}", paper["id"]);

    // The same paper through a web page and a title does not create copies.
    for i in ["10.1145/1542476.1542528", TITLE, &format!("{up}/landing"), &format!("{up}/files/paper.pdf")] { assert_eq!(p(format!("{b}/open"), json!({"input": i})).await.1["paper"]["id"], paper["id"]) }
    assert_eq!(g(format!("{b}/library")).await["papers"].as_array().unwrap().len(), 1);

    let r = g(format!("{u}/references")).await;
    assert_eq!(r["items"].as_array().unwrap().len(), 6);
    assert_eq!(r["items"][0]["ref_no"], 1);
    assert_eq!(r["items"][0]["title"], REFS[0]);
    assert_eq!(r["unmatched"][0]["no"], 2);

    let c = g(format!("{u}/citations")).await;
    assert_eq!(c["total"], 45);
    assert_eq!(c["items"][0]["context"], "We build on their trace trees.");
    assert_eq!(c["items"][0]["influential"], true);

    let s = g(format!("{u}/similar")).await;
    assert_eq!(s["items"][0]["title"], "Tracing the meta-level: a tracing JIT compiler");
    assert_eq!(s["items"][0]["reasons"][0], "Shares 3 references");

    assert_eq!(g(format!("{u}/people")).await["items"][0]["h_index"], 12);
    let res = g(format!("{u}/researchers")).await;
    assert_eq!(res["items"][0]["id"], "A10");
    assert!(res["items"].as_array().unwrap().iter().all(|a| a["id"] != "A1"), "the paper's own authors are left out");
    assert_eq!(g(format!("{b}/authors/A10")).await["items"].as_array().unwrap().len(), 8);

    let n = g(format!("{u}/news")).await;
    assert_eq!(n["news"][0]["title"], "Browsers get faster");
    assert_eq!(n["warnings"].as_array().unwrap().len(), 1, "one failing source is reported, the rest still shows");
    let a = g(format!("{u}/activity?q=tracing%20jit")).await;
    assert_eq!(a["repos"][0]["stars"], 1200);
    assert_eq!(g(u.clone()).await["paper"]["topic_query"], "tracing jit");

    let t = g(format!("{u}/timeline")).await;
    assert_eq!(t["events"][0]["label"], "Received by the journal");
    assert_eq!(t["events"][0]["date"], "2008-11-14");

    let m = g(format!("{u}/method")).await;
    assert_eq!(m["mode"], "rules");
    assert!(m["sections"]["future_work"][0]["text"].as_str().unwrap().contains("linking traces"));
    assert_eq!(m["sections"]["research_questions"][0]["page"], 1);
    let sc = g(format!("{u}/score")).await;
    assert!((1.0..=100.0).contains(&sc["total"].as_f64().unwrap()));

    assert_eq!(sc["retracted"], false, "a correction is not a retraction");

    // Checks: notices from Crossref, recomputed statistics, and the code link.
    let n = g(format!("{u}/notices")).await;
    assert_eq!(n["notices"][0]["label"], "Correction");
    assert_eq!(n["notices"][0]["date"], "2010-01-05");
    assert_eq!(n["refs"].as_array().unwrap().len(), 1, "{n}");
    assert_eq!(n["refs"][0]["work"]["title"], REFS[3]);
    assert_eq!(n["refs"][0]["notices"][0]["kind"], "retraction");
    assert_eq!(n["refs_checked"], 6);
    let st = g(format!("{u}/stats")).await;
    assert_eq!(st["tests"][0]["printed"], "t(25) = 2.20, p < .01");
    assert_eq!(st["tests"][0]["verdict"], "inconsistent");
    assert_eq!(st["tests"][0]["page"], 2);
    let av = g(format!("{u}/availability")).await;
    assert_eq!(av["links"][0]["url"], "https://github.com/example/tracer");
    assert_eq!(av["links"][0]["status"], "ok", "{av}");
    assert!(av["links"][0]["detail"].as_str().unwrap().contains("1200 stars"));
    assert!(av["statements"][0]["text"].as_str().unwrap().contains("Our code is available"));

    // How citing papers use it.
    let sn = g(format!("{u}/stance")).await;
    assert_eq!(sn["mode"], "rules");
    assert_eq!(sn["counts"], json!({"supports": 0, "disputes": 1, "mentions": 1}));
    assert_eq!(sn["items"][0]["title"], "Follow-up study 1 on tracing compilers");
    assert!(sn["items"][0]["context"].as_str().unwrap().starts_with("In contrast"), "the deciding sentence is shown");
    let c = g(format!("{u}/citations")).await;
    assert_eq!(c["items"][0]["stance"], "mentions");
    assert_eq!(c["items"][1]["stance"], "disputes");
    let (st, _) = p(format!("{u}/stance"), json!({})).await;
    assert_eq!(st, 400, "sorting with AI needs a model");

    let (_, ch) = p(format!("{u}/chat"), json!({"input": "Which benchmark suite was used?"})).await;
    assert_eq!(ch["meta"]["passages"][0]["page"], 2);

    let (st, _) = p(format!("{b}/open"), json!({"input": "10.9999/nothing"})).await;
    assert_eq!(st, 400);

    // Across the library: two more papers, one citing the first and one building on the same references.
    let id = paper["id"].as_i64().unwrap();
    let meta = p(format!("{b}/open"), json!({"input": "10.5555/301"})).await.1["paper"]["id"].as_i64().unwrap();
    let follow = p(format!("{b}/open"), json!({"input": "10.5555/200"})).await.1["paper"]["id"].as_i64().unwrap();

    let s = g(format!("{b}/search?q=SunSpider%20benchmark")).await;
    assert_eq!(s["items"].as_array().unwrap().len(), 1, "{s}");
    assert_eq!(s["items"][0]["id"], id);
    assert_eq!(s["items"][0]["hits"][0]["page"], 2);
    assert!(s["items"][0]["hits"][0]["snippet"].as_str().unwrap().contains("\u{2}SunSpider\u{3}"), "matched words are marked");
    let s = g(format!("{b}/search?q=%22meta-level%22")).await;
    assert_eq!((s["items"][0]["id"].as_i64(), s["items"][0]["in_details"].as_bool()), (Some(meta), Some(true)), "titles are searched too");
    let s = g(format!("{b}/search?q=SunSpider%20zebra")).await;
    assert_eq!(s["mode"], "any", "falls back to some of the words");
    assert_eq!(client().get(format!("{b}/search?q=%20")).send().await.unwrap().status(), 400);

    let c = g(format!("{b}/compare?ids={id},{meta}")).await;
    assert_eq!(c["papers"].as_array().unwrap().len(), 2);
    assert_eq!(c["papers"][0]["mode"], "rules");
    assert_eq!(c["papers"][0]["facts"]["inconsistent"], 1);
    assert_eq!(c["papers"][0]["facts"]["links"][0]["kind"], "GitHub repository");
    assert_eq!(c["papers"][1]["has_text"], false);
    assert_eq!(client().get(format!("{b}/compare?ids=1,2,3,4,5,6,7,8,9")).send().await.unwrap().status(), 400);

    let (st, a) = p(format!("{b}/ask"), json!({"ids": [id, meta], "input": "Which benchmark suite was used?"})).await;
    assert_eq!(st, 200, "{a}");
    assert_eq!(a["meta"]["mode"], "passages");
    assert_eq!((a["meta"]["passages"][0]["tag"].as_str(), a["meta"]["passages"][0]["page"].as_u64()), (Some("P1"), Some(2)));
    assert_eq!(a["meta"]["skipped"][0], "Tracing the meta-level: a tracing JIT compiler", "papers without text are left out");
    assert_eq!(p(format!("{b}/ask"), json!({"ids": [meta], "input": "Why?"})).await.0, 400);

    let m = g(format!("{b}/map")).await;
    assert_eq!(m["nodes"].as_array().unwrap().len(), 3, "{m}");
    assert_eq!(m["groups"][0]["size"], 3, "linked by a citation and by shared references: {m}");
    let node = |pid: i64| m["nodes"].as_array().unwrap().iter().position(|n| n["id"] == pid).unwrap();
    assert!(m["edges"].as_array().unwrap().iter().any(|e| e["cites"] == true && e["from"] == node(follow) && e["to"] == node(id)), "the newer paper cites the older");
    assert_eq!(m["nodes"][node(id)]["cited_in"], 1);
    assert_eq!(m["missing"][0]["work"]["title"], REFS[0], "cited by all three, but not in the library");
    assert_eq!(m["missing"][0]["by"].as_array().unwrap().len(), 3);
    assert_eq!(m["missing"].as_array().unwrap().len(), 3);
}

#[tokio::test]
async fn ai_answers_are_checked_against_the_pdf() {
    let (b, d, _r, _) = start(7492).await;
    let form = reqwest::multipart::Form::new().part("file", reqwest::multipart::Part::bytes(sample_pdf()).file_name("x.pdf"));
    let v: Value = client().post(format!("{b}/upload")).header("x-papercow", "1").multipart(form).send().await.unwrap().json().await.unwrap();
    assert_eq!(v["paper"]["matched"], true, "an uploaded PDF is recognised by its title: {v}");
    let u = format!("{b}/papers/{}", v["paper"]["id"]);

    let (_, s) = p(format!("{b}/settings"), json!({"provider": "anthropic", "anthropic_key": "test-key"})).await;
    assert_eq!(s["ai_ready"], true);
    assert!(!s.to_string().contains("test-key"), "keys never go back to the page");
    #[cfg(not(unix))]
    let _ = &d;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(d.path().join("settings.json")).unwrap().permissions().mode() & 0o777, 0o600);
    }

    let (st, m) = p(format!("{u}/method"), json!({})).await;
    assert_eq!(st, 200, "{m}");
    assert_eq!(m["sections"]["methodology"][0]["page"], 1);
    assert!(m["sections"]["methodology"][1]["page"].is_null(), "an invented quote has no page");

    let t = client().post(format!("{u}/chat")).header("x-papercow", "1").json(&json!({"input": "How?"})).send().await.unwrap().text().await.unwrap();
    let done = t.split("event: done\ndata: ").nth(1).unwrap_or_else(|| panic!("{t}"));
    let meta: Value = serde_json::from_str(done.lines().next().unwrap()).unwrap();
    assert_eq!(meta["quotes"][0]["page"], 1);
    assert!(meta["quotes"][1]["page"].is_null());
    assert_eq!(g(format!("{u}/chat")).await["messages"].as_array().unwrap().len(), 2);

    let id = v["paper"]["id"].as_i64().unwrap();
    let t = client().post(format!("{b}/ask")).header("x-papercow", "1").json(&json!({"ids": [id], "input": "How?", "history": [["user", "Hi"], ["assistant", "Hello"]]})).send().await.unwrap().text().await.unwrap();
    let done = t.split("event: done\ndata: ").nth(1).unwrap_or_else(|| panic!("{t}"));
    let meta: Value = serde_json::from_str(done.lines().next().unwrap()).unwrap();
    assert_eq!((meta["quotes"][0]["tag"].as_str(), meta["quotes"][0]["page"].as_u64()), (Some("P1"), Some(1)), "{meta}");
    assert!(meta["quotes"][1]["page"].is_null());
    assert_eq!(meta["papers"][0]["whole"], true);

    let (st, sn) = p(format!("{u}/stance"), json!({})).await;
    assert_eq!(st, 200, "{sn}");
    assert_eq!(sn["mode"], "ai");
    assert_eq!(sn["counts"]["supports"], 1, "the model's answer is used: {sn}");
    assert_eq!(sn["counts"]["disputes"], 1, "papers the model skipped keep the rules' answer");
    assert_eq!(g(format!("{u}/stance")).await["mode"], "ai", "the sorting is kept");

    let (st, e) = p(format!("{b}/settings"), json!({"anthropic_key": "wrong"})).await;
    assert_eq!(st, 200, "{e}");
    let (st, e) = p(format!("{u}/chat"), json!({"input": "Again?"})).await;
    assert_eq!(st, 400);
    assert!(e["error"].as_str().unwrap().contains("did not accept your key"));
}

/// Figures, terms, explaining a passage, and text recognition.
#[tokio::test]
async fn helps_with_reading() {
    let (b, d, _r, _) = start(7490).await;
    let send = |u: String, pdf: Vec<u8>| async move {
        let form = reqwest::multipart::Form::new().part("file", reqwest::multipart::Part::bytes(pdf).file_name("x.pdf"));
        client().post(u).header("x-papercow", "1").multipart(form).send().await.unwrap().json::<Value>().await.unwrap()
    };
    let v = send(format!("{b}/upload"), make_pdf(&[&["A paper about nothing in particular", "We study just-in-time (JIT) compilers, and a tracing JIT finds hot loops.", "Let us say more, where t is the length of a trace.", "Figure 1: How the parts fit together.",
        "This paragraph is here so that the page has enough text to be read properly by the tool.", "More of the same follows, only to make the paper long enough for a model to read through it.", "It keeps on for one more line, and then for another, until there is enough of it to go by.", "Table 1. Speedups by program."], &["", "3"]])).await;
    let u = format!("{b}/papers/{}", v["paper"]["id"]);
    assert_eq!((&v["scan"]["blank"], &v["scan"]["read"]), (&json!([2]), &json!([])), "{v}");

    let f = g(format!("{u}/figures")).await;
    assert_eq!((f["items"][0]["label"].as_str(), f["items"][1]["kind"].as_str()), (Some("Figure 1"), Some("table")), "{f}");
    let t = g(format!("{u}/terms")).await;
    assert_eq!((t["abbreviations"][0]["long"].as_str(), t["symbols"][0]["symbol"].as_str(), t["mode"].as_str()), (Some("just-in-time"), Some("t"), Some("rules")), "{t}");

    // Without a model, the paper's own words help.
    let ask = |mode: &str| json!({"passage": "a tracing JIT", "page": 1, "mode": mode, "language": "German"});
    let (st, e) = p(format!("{u}/explain"), ask("explain")).await;
    assert_eq!((st, e["meta"]["terms"][0]["short"].as_str()), (200, Some("JIT")), "{e}");
    assert_eq!(p(format!("{u}/explain"), json!({"passage": " ", "page": 1, "mode": "explain"})).await.0, 400);
    assert_eq!(p(format!("{u}/explain"), json!({"passage": "x", "page": 1, "mode": "explain", "image": "\"}"})).await.0, 400);

    // Text recognition: the page sends the words it read.
    let words = json!({"page": 2, "total": 2, "lang": "eng", "confidence": 91.5, "lines": [{"h": 0.012, "words": [["Zebras", 0.1, 0.2, 0.3], ["graze", 0.21, 0.3, 0.3], ["on the open plains", 0.31, 0.5, 0.3]]}]});
    assert_eq!(p(format!("{u}/ocr"), words.clone()).await.0, 200);
    let v = g(u.clone()).await;
    assert_eq!((&v["scan"]["blank"], &v["scan"]["read"]), (&json!([]), &json!([2])), "{v}");
    assert_eq!(g(format!("{b}/search?q=zebra")).await["items"].as_array().unwrap().len(), 1);
    assert_eq!(g(format!("{u}/ocr")).await["2"][0]["words"][1][0], "graze");
    let data = |l: &str| client().get(format!("{b}/ocr/{l}.traineddata.gz")).send();
    assert!(data("eng").await.unwrap().bytes().await.unwrap().len() > 1_000_000, "English comes with the program");
    assert_eq!(data("deu").await.unwrap().bytes().await.unwrap().len(), 4);
    assert!(d.path().join("ocr").join("deu.traineddata.gz").exists(), "and is kept");
    assert_eq!(data("fra").await.unwrap().status(), 400, "a web page is not language data");
    assert_eq!(data("..%2Fsettings").await.unwrap().status(), 400);

    p(format!("{b}/settings"), json!({"provider": "anthropic", "anthropic_key": "test-key"})).await;
    let (_, t) = p(format!("{u}/terms"), json!({})).await;
    assert_eq!((t["mode"].as_str(), t["symbols"][0]["page"].as_u64()), (Some("ai"), Some(1)), "{t}");
    assert!(t["symbols"][1]["page"].is_null(), "an invented quote has no page");
    let stream = |v: Value| { let u = u.clone(); async move { client().post(format!("{u}/explain")).header("x-papercow", "1").json(&v).send().await.unwrap().text().await.unwrap() } };
    let e = stream(json!({"passage": "finds hot loops", "page": 1, "mode": "explain", "image": "iVBORw0K"})).await;
    assert!(e.contains("Saw the picture") && e.contains("event: done"), "{e}");
    assert!(stream(ask("translate")).await.contains("event: done"));
    assert!(g(format!("{u}/chat")).await["messages"].as_array().unwrap().is_empty(), "explaining leaves the chat alone");

    // Another PDF: what was read from the old one is gone.
    let v = send(format!("{u}/pdf"), sample_pdf()).await;
    assert_eq!(v["scan"]["read"], json!([]), "{v}");
    assert_eq!(g(format!("{u}/terms")).await["mode"], "rules");
}

#[tokio::test]
async fn brings_in_a_zotero_collection() {
    let (b, _d, _r, _) = start(7494).await;
    let (st, _) = p(format!("{b}/zotero/sync"), json!({})).await;
    assert_eq!(st, 400, "nothing is linked yet");
    assert_eq!(p(format!("{b}/settings"), json!({"zotero_mode": "web", "zotero_user": "abc"})).await.0, 400, "user IDs are numbers");

    let (st, s) = p(format!("{b}/settings"), json!({"zotero_mode": "web", "zotero_user": "123", "zotero_key": "zkey"})).await;
    assert_eq!(st, 200, "{s}");
    assert_eq!(s["zotero"]["has_key"], true);
    assert!(!s.to_string().contains("zkey"), "keys never go back to the page");
    let c = g(format!("{b}/zotero/collections")).await;
    assert_eq!(c["collections"][1]["name"], "Tracing / Old", "nested collections show their parents");
    assert_eq!(c["collections"][0]["key"], "COLL0001");
    assert_eq!(p(format!("{b}/settings"), json!({"zotero_collection": "../../x"})).await.0, 400);
    let (_, s) = p(format!("{b}/settings"), json!({"zotero_collection": "COLL0001", "zotero_collection_name": "Tracing"})).await;
    assert_eq!(s["zotero"]["collection_name"], "Tracing");

    let sync = || async { client().post(format!("{b}/zotero/sync")).header("x-papercow", "1").send().await.unwrap().text().await.unwrap() };
    let done = |t: &str| -> Value { serde_json::from_str(t.split("event: done\ndata: ").nth(1).unwrap_or_else(|| panic!("{t}")).lines().next().unwrap()).unwrap() };
    let t = sync().await;
    assert!(t.contains("event: item"), "{t}");
    let d = done(&t);
    assert_eq!(d["added"], 2, "{d}");
    assert_eq!(d["total"], 3, "the note is skipped");
    assert_eq!(d["missing"][0]["title"], "Unfindable book");
    assert!(d["problem"].is_null());

    let lib = g(format!("{b}/library")).await;
    let papers = lib["papers"].as_array().unwrap();
    let main = papers.iter().find(|p| p["work"]["title"] == TITLE).unwrap();
    assert_eq!(main["has_pdf"], true, "the PDF comes through Zotero's redirect");
    assert!(papers.iter().any(|p| p["matched"] == false && p["has_pdf"] == true), "a lone PDF in Zotero is added and read");

    let tags = |l: &Value, id: &Value| l["labels"][id.to_string()]["tags"].clone();
    assert_eq!(tags(&lib, &main["id"]), json!(["Compilers"]), "the user's own tags come along");
    p(format!("{b}/labels"), json!({"ids": [main["id"]], "untag": ["Compilers"]})).await;

    let d = done(&sync().await);
    assert!(tags(&g(format!("{b}/library")).await, &main["id"]).as_array().is_none_or(|t| t.is_empty()), "a tag taken off here stays off");
    assert_eq!(d["added"], 0, "a second sync brings in nothing twice");
    assert_eq!(g(format!("{b}/library")).await["papers"].as_array().unwrap().len(), 2);

    // Removed papers stay away from a plain sync, and come back when everything is asked for again.
    let ids = |l: &Value| l["papers"].as_array().unwrap().iter().map(|p| p["id"].clone()).collect::<Vec<_>>();
    let wipe = |ids: Vec<Value>| client().delete(format!("{b}/papers")).header("x-papercow", "1").json(&json!({"ids": ids})).send();
    let again = || async { client().post(format!("{b}/zotero/sync?again=1")).header("x-papercow", "1").send().await.unwrap().text().await.unwrap() };
    assert_eq!(done(&again().await)["added"], 0, "papers still here are not brought in twice");
    del(format!("{b}/papers/{}", main["id"])).await;
    assert_eq!(done(&sync().await)["added"], 0);
    assert_eq!(done(&again().await)["added"], 1, "only the missing one");
    wipe(ids(&g(format!("{b}/library")).await)).await.unwrap().error_for_status().unwrap();
    // This one gets the number of a removed paper.
    let other = p(format!("{b}/open"), json!({"input": "10.5555/400"})).await.1["paper"]["id"].clone();
    assert_eq!(done(&again().await)["added"], 2, "all of them after clearing the library");
    let l = g(format!("{b}/library")).await;
    let back = l["papers"].as_array().unwrap().iter().find(|p| p["work"]["title"] == TITLE).unwrap();
    assert_eq!(tags(&l, &back["id"]), json!(["Compilers"]), "with their tags");
    del(format!("{b}/papers/{other}")).await;

    // A group library.
    assert_eq!(g(format!("{b}/zotero/groups")).await["groups"][0], json!({"id": "555", "name": "Compiler Lab"}));
    assert_eq!(g(format!("{b}/zotero/collections?group=555")).await["collections"][0]["name"], "Shared");
    assert_eq!(client().get(format!("{b}/zotero/collections?group=5/../x")).send().await.unwrap().status(), 400);
    let (_, s) = p(format!("{b}/settings"), json!({"zotero_group": "555", "zotero_group_name": "Compiler Lab", "zotero_collection": "GCOL0001", "zotero_collection_name": "Shared"})).await;
    assert_eq!(s["zotero"]["group_name"], "Compiler Lab");
    let d = done(&sync().await);
    assert_eq!(d["added"], 1, "an item key already seen in another library is still new: {d}");
    assert_eq!(g(format!("{b}/library")).await["papers"].as_array().unwrap().len(), 3);

    let (_, s) = p(format!("{b}/settings"), json!({"zotero_mode": "local"})).await;
    assert_eq!(s["zotero"]["collection"], "", "another account forgets the old collection");
    assert_eq!(s["zotero"]["group"], "");
}

#[tokio::test]
async fn a_refused_semantic_scholar_key_is_set_aside() {
    let (b, _d, _r, _) = start(7495).await;
    let (_, s) = p(format!("{b}/settings"), json!({"s2_key": "revoked"})).await;
    assert_eq!(s["s2_key_refused"], false, "not known until it is tried");
    let (_, v) = p(format!("{b}/open"), json!({"input": "10.1145/1542476.1542528"})).await;
    let u = format!("{b}/papers/{}", v["paper"]["id"]);

    let sim = g(format!("{u}/similar")).await;
    assert_eq!(sim["items"][0]["title"], "Tracing the meta-level: a tracing JIT compiler", "asked again without the key: {sim}");
    let w = sim["warnings"].as_array().unwrap();
    assert_eq!(w.len(), 1, "{w:?}");
    assert!(w[0].as_str().unwrap().contains("didn't accept your API key"));
    assert_eq!(g(format!("{u}/citations")).await["items"][0]["context"], "We build on their trace trees.");
    assert_eq!(g(format!("{b}/settings")).await["s2_key_refused"], true);

    // A new key is tried afresh; removing it drops the warning.
    let (_, s) = p(format!("{b}/settings"), json!({"s2_key": "fresh"})).await;
    assert_eq!(s["s2_key_refused"], false);
    let (_, s) = p(format!("{b}/settings"), json!({"s2_key": "revoked"})).await;
    assert_eq!(s["s2_key_refused"], false);
    let (_, s) = p(format!("{b}/settings"), json!({"s2_key": ""})).await;
    assert_eq!(s["s2_key_refused"], false);
}

async fn text(u: String) -> (String, String) {
    let r = client().get(&u).send().await.unwrap().error_for_status().unwrap();
    (r.headers().get("content-disposition").map(|v| v.to_str().unwrap().to_string()).unwrap_or_default(), r.text().await.unwrap())
}
async fn del(u: String) -> Value { client().delete(u).header("x-papercow", "1").send().await.unwrap().error_for_status().unwrap().json().await.unwrap() }

#[tokio::test]
async fn follows_preprints_notes_and_citations() {
    let (b, d, _r, _) = start(7496).await;
    let open = |i: &'static str| { let b = b.clone(); async move { p(format!("{b}/open"), json!({"input": i})).await.1 } };
    let v = open("10.1145/1542476.1542528").await;
    let id = v["paper"]["id"].as_i64().unwrap();
    let u = format!("{b}/papers/{id}");

    // Watch lists: what is out already is not news; what turns up later is.
    let (st, f) = p(format!("{b}/following"), json!({"kind": "paper", "target": "W1", "label": TITLE})).await;
    assert_eq!(st, 200, "{f}");
    let w = &f["watches"][0];
    assert_eq!((w["new_count"].as_i64(), w["earlier"].as_array().unwrap().len()), (Some(0), 5), "{f}");
    assert_eq!(p(format!("{b}/following"), json!({"kind": "topic", "target": "Tracing, JIT"})).await.1["watches"][1]["target"], "tracing jit");
    assert_eq!(p(format!("{b}/following"), json!({"kind": "author", "target": "x"})).await.0, 400);
    assert_eq!(g(u.clone()).await["watch"], w["id"]);
    let (_, f) = p(format!("{b}/following/check"), json!({})).await;
    assert_eq!(f["watches"][0]["new_count"], 2, "{f}");
    assert_eq!(f["watches"][1]["new_count"], 0);
    assert_eq!(g(format!("{b}/updates")).await["new"], 2);
    let (_, f) = p(format!("{b}/following/seen"), json!({"id": w["id"]})).await;
    assert_eq!((f["watches"][0]["new_count"].as_i64(), f["checking"].as_bool()), (Some(0), Some(false)));
    assert_eq!(del(format!("{b}/following/{}", w["id"])).await["watches"].as_array().unwrap().len(), 1);

    // A .bib file that follows the library, and never replaces somebody's own.
    let bib = d.path().join("thesis.bib");
    let own = d.path().join("own.bib");
    std::fs::write(&own, "@book{mine}").unwrap();
    assert_eq!(p(format!("{b}/settings"), json!({"bib_file": own})).await.0, 400);
    assert_eq!(std::fs::read_to_string(&own).unwrap(), "@book{mine}");
    assert_eq!(p(format!("{b}/settings"), json!({"bib_file": "library.bib"})).await.0, 400, "needs a full path");
    let (st, s) = p(format!("{b}/settings"), json!({"bib_file": bib})).await;
    assert_eq!((st, &s["bib_problem"]), (200, &Value::Null), "{s}");
    assert!(std::fs::read_to_string(&bib).unwrap().contains("@inproceedings{12009trace"));

    // A preprint that has come out: switching keeps the key and the notes.
    let v = open("10.5555/400").await;
    assert_eq!(v["preprint"], true, "{v}");
    let pre = format!("{b}/papers/{}", v["paper"]["id"]);
    assert!(std::fs::read_to_string(&bib).unwrap().contains("@misc{12023tracing"), "the file follows a new paper");
    p(format!("{pre}/notes"), json!({"note": "Compare with ours"})).await;
    let n = g(format!("{pre}/published")).await;
    assert_eq!(n["work"]["doi"], "10.5555/401", "{n}");
    assert_eq!(g(format!("{b}/updates")).await["published"][0]["venue"], "Test Conference on Languages");
    let (st, n) = p(format!("{pre}/published"), json!({"use": true})).await;
    assert_eq!((st, n["paper"]["work"]["year"].as_i64(), n["preprint"].as_bool()), (200, Some(2024), Some(false)), "{n}");
    assert_eq!(g(format!("{pre}/notes")).await["notes"][0]["note"], "Compare with ours");
    let t = std::fs::read_to_string(&bib).unwrap();
    assert!(t.contains("@inproceedings{12023tracing") && t.contains("pages = {21--40}"), "{t}");
    assert!(g(format!("{b}/updates")).await["published"].as_array().unwrap().is_empty());

    // Highlights and notes.
    let (st, n) = p(format!("{u}/notes"), json!({"page": 1, "quote": "finds hot loops", "color": "green", "note": "The core idea"})).await;
    assert_eq!(st, 200, "{n}");
    let nid = &n["id"];
    assert_eq!(p(format!("{u}/notes"), json!({"page": 1, "quote": "x", "color": "url(x)"})).await.0, 400);
    assert_eq!(p(format!("{u}/notes/{nid}"), json!({"color": "pink"})).await.1["notes"][0]["note"], "The core idea");
    let (name, md) = text(format!("{u}/notes.md")).await;
    assert!(name.contains("12009tracebased.md") && md.contains("> finds hot loops") && md.contains("citekey: \"12009tracebased\""), "{name} {md}");
    assert!(text(format!("{b}/notes.md")).await.1.contains("Compare with ours"));
    assert!(del(format!("{u}/notes/{nid}")).await["notes"].as_array().unwrap().is_empty());

    // Drawings.
    let (st, l) = p(format!("{u}/ink"), json!({"page": 1, "color": "blue", "width": 3, "points": [0.1, 0.1, 0.5, 0.2, 0.2, 0.7]})).await;
    assert_eq!(st, 200, "{l}");
    assert_eq!(p(format!("{u}/ink"), json!({"page": 1, "color": "blue", "width": 3, "points": [0.1, 7, 0.5]})).await.0, 400);
    assert_eq!(g(format!("{u}/ink")).await["lines"][0]["points"][5], 0.7);
    del(format!("{u}/ink/{}", l["id"])).await;
    assert!(g(format!("{u}/ink")).await["lines"].as_array().unwrap().is_empty());

    // Citations in other formats.
    assert_eq!(g(format!("{b}/export?format=ris")).await["count"], 2);
    let a = g(format!("{b}/export?format=apa&ids={id}")).await;
    assert!(a["text"].as_str().unwrap().contains("(2009). Trace-based"), "{a}");
    assert!(text(format!("{b}/export?format=bib&save=1")).await.0.contains("papercow.bib"));
    del(pre).await;
    assert!(!std::fs::read_to_string(&bib).unwrap().contains("tracing"), "and a removed one");
}

#[tokio::test]
async fn sorts_the_library_and_moves_it_by_backup() {
    let (b, d, run, up) = start(7498).await;
    let a = p(format!("{b}/open"), json!({"input": "10.1145/1542476.1542528"})).await.1["paper"]["id"].as_i64().unwrap();
    let z = p(format!("{b}/open"), json!({"input": "10.5555/301"})).await.1["paper"]["id"].as_i64().unwrap();
    let k = p(format!("{b}/collections"), json!({"name": "Thesis"})).await.1["id"].as_i64().unwrap();
    assert_eq!(p(format!("{b}/collections"), json!({"name": "thesis"})).await.0, 400);
    let (st, l) = p(format!("{b}/labels"), json!({"ids": [z], "add": [k], "tag": ["jit"], "status": "done"})).await;
    assert_eq!((st, &l["labels"][z.to_string()]), (200, &json!({"collections": [k], "tags": ["jit"], "status": "done"})), "{l}");
    assert_eq!(l["collections"][0]["count"], 1);
    assert_eq!(g(format!("{b}/papers/{z}")).await["labels"]["status"], "done");

    // Search, map and citations of one collection; and its own .bib file.
    p(format!("{b}/papers/{a}/notes"), json!({"page": 1, "quote": "finds hot loops", "note": "Compare with zebra stripes"})).await;
    let s = g(format!("{b}/search?q=zebra")).await;
    assert_eq!((s["items"][0]["id"].as_i64(), s["items"][0]["notes"][0]["marked_note"].as_str()), (Some(a), Some("Compare with \u{2}zebra\u{3} stripes")), "{s}");
    assert!(g(format!("{b}/search?q=zebra&collection={k}")).await["items"].as_array().unwrap().is_empty());
    assert!(g(format!("{b}/search?q=SunSpider&tag=jit")).await["items"].as_array().unwrap().is_empty());
    assert_eq!(g(format!("{b}/map?collection={k}")).await["nodes"].as_array().unwrap().len(), 1);
    assert_eq!(g(format!("{b}/export?format=bib&status=unread")).await["count"], 1);
    let bib = d.path().join("thesis.bib");
    assert_eq!(p(format!("{b}/collections/{k}"), json!({"bib_file": bib})).await.0, 200);
    let read = || std::fs::read_to_string(&bib).unwrap();
    assert_eq!(read().matches("@inproceedings").count(), 1);
    assert_eq!(p(format!("{b}/settings"), json!({"bib_file": bib})).await.0, 400, "one file can't follow two lists");
    p(format!("{b}/labels"), json!({"ids": [a], "add": [k]})).await;
    assert_eq!(read().matches("@inproceedings").count(), 2);

    // Back up, change the library, restore, and start again.
    let r = client().get(format!("{b}/backup")).send().await.unwrap().error_for_status().unwrap();
    assert!(r.headers()["content-disposition"].to_str().unwrap().contains("papercow-backup-"));
    let zip = r.bytes().await.unwrap().to_vec();
    del(format!("{b}/papers/{a}")).await;
    let send = |bytes: Vec<u8>| { let b = b.clone(); async move {
        let form = reqwest::multipart::Form::new().part("file", reqwest::multipart::Part::bytes(bytes).file_name("b.zip"));
        client().post(format!("{b}/restore")).header("x-papercow", "1").multipart(form).send().await.unwrap()
    } };
    assert_eq!(send(b"junk".to_vec()).await.status(), 400);
    let r: Value = send(zip).await.json().await.unwrap();
    assert_eq!(r["papers"], 2, "{r}");
    assert_eq!(g(format!("{b}/settings")).await["restore_pending"], true);
    assert_eq!(g(format!("{b}/library")).await["papers"].as_array().unwrap().len(), 1, "not until the next start");
    drop(run);
    let (b, _run) = launch(7498, d.path(), &up).await;
    let l = g(format!("{b}/library")).await;
    // `launch` asked once already, and the message is shown only once.
    assert_eq!((l["papers"].as_array().unwrap().len(), l["collections"][0]["bib_file"].as_str()), (2, Some("")), "{}", l["collections"]);
    assert_eq!(g(format!("{b}/search?q=zebra")).await["items"][0]["notes"].as_array().unwrap().len(), 1);
    assert!(client().get(format!("{b}/papers/{a}/pdf")).send().await.unwrap().status().is_success());
    assert_eq!(g(format!("{b}/settings")).await["restore_pending"], false);

    // Remove several at once. The collection stays, and so does everything when nothing is chosen.
    let wipe = |ids: Value| client().delete(format!("{b}/papers")).header("x-papercow", "1").json(&json!({"ids": ids})).send();
    assert_eq!(wipe(json!([])).await.unwrap().status(), 400);
    assert_eq!(g(format!("{b}/library")).await["papers"].as_array().unwrap().len(), 2);
    assert_eq!(wipe(json!([a, z])).await.unwrap().status(), 200);
    let l = g(format!("{b}/library")).await;
    assert_eq!((l["papers"].as_array().unwrap().len(), l["collections"][0]["count"].as_i64()), (0, Some(0)), "{l}");
    assert!(g(format!("{b}/search?q=SunSpider")).await["items"].as_array().unwrap().is_empty());
    assert!(!d.path().join("pdf").join(format!("{a}.pdf")).exists());
}

#[tokio::test]
async fn runs_a_systematic_review() {
    let (b, _d, _r, _) = start(7497).await;
    p(format!("{b}/open"), json!({"input": "10.5555/301"})).await;
    let (st, r) = p(format!("{b}/reviews"), json!({"title": "Tracing", "question": "Does it help?"})).await;
    assert_eq!(st, 200, "{r}");
    let u = format!("{b}/reviews/{}", r["id"]);
    let import = |t: &'static str, source: &'static str| { let u = u.clone(); async move {
        let form = reqwest::multipart::Form::new().part("file", reqwest::multipart::Part::bytes(t.as_bytes()).file_name("x.ris"));
        let r = client().post(format!("{u}/import?source={source}&kind=database")).header("x-papercow", "1").multipart(form).send().await.unwrap();
        (r.status().as_u16(), r.json::<Value>().await.unwrap())
    } };
    let one = "TY  - JOUR\nTI  - A study of tracing compilers\nDO  - 10.5555/900\nER  - \nTY  - JOUR\nTI  - =HYPERLINK(1) and gardens\nER  - \n";
    assert_eq!(import(one, "Scopus").await, (200, json!({"added": 2, "duplicates": 0})));
    assert_eq!(import("@article{a, title={A study of tracing compilers}, doi={10.5555/900}}", "ACM").await.1["duplicates"], 1);
    assert_eq!(import("nothing here", "ACM").await.0, 400);
    assert_eq!(p(format!("{u}/add?source=My%20library&kind=other"), json!({"ids": null})).await.1["added"], 1);

    let items = g(format!("{u}/items?view=screen")).await["items"].clone();
    assert_eq!(items.as_array().unwrap().len(), 2, "the duplicate and the hand-picked paper are not screened: {items}");
    let dec = |i: &Value, v: Value| p(format!("{u}/items/{}", i["id"]), v);
    dec(&items[0], json!({"stage": "screen", "decision": "include"})).await;
    dec(&items[1], json!({"stage": "screen", "decision": "exclude"})).await;
    assert_eq!(dec(&items[0], json!({"stage": "full", "decision": "exclude"})).await.0, 400, "a reason is needed");
    let (_, r) = dec(&items[0], json!({"stage": "full", "decision": "include"})).await;
    assert_eq!(r["views"], json!({"screen": 0, "full": 1, "included": 1, "excluded": 1, "duplicates": 1}), "{r}");
    assert!(r["second"].is_null());
    // The colleague's side of this is covered by the unit tests; here, that the file leaves and is recognised.
    let (name, shared) = text(format!("{u}/share.json?name=Ann")).await;
    assert!(name.contains("review-decisions.papercow.json") && shared.contains("\"reviewer\":\"Ann\""));
    let form = reqwest::multipart::Form::new().part("file", reqwest::multipart::Part::bytes(shared.replace(r#""copy":""#, r#""copy":"x"#).into_bytes()).file_name("x.json"));
    let got: Value = client().post(format!("{b}/reviews/shared")).header("x-papercow", "1").multipart(form).send().await.unwrap().json().await.unwrap();
    assert_eq!(got["decisions"], true, "{got}");
    assert_eq!(g(u.clone()).await["second"]["conflicts"], 0);
    let (_, svg) = text(format!("{u}/prisma.svg")).await;
    assert!(svg.starts_with("<svg") && svg.contains("Duplicate records (n = 1)") && svg.contains("My library (n = 1)"), "{svg}");
    assert!(text(format!("{u}/decisions.csv")).await.1.contains("\"'=HYPERLINK(1) and gardens\""), "no formulas in spreadsheets");
    assert_eq!(g(format!("{b}/export?review={}&format=bib", r["id"])).await["count"], 1);
    // A meta-analysis starts with the included study; the rest is typed in.
    let (_, m) = p(format!("{u}/meta"), json!({"name": "Speed", "measure": "RR"})).await;
    let mu = format!("{u}/meta/{}", m["id"]);
    let mut v = g(mu.clone()).await;
    assert_eq!((v["analysis"]["rows"].as_array().unwrap().len(), &v["result"]["pool"]), (1, &Value::Null), "{v}");
    let mut a = v["analysis"].take();
    a["rows"][0]["v"] = json!({"e1": 4, "n1": 123, "e2": 11, "n2": 139});
    a["rows"].as_array_mut().unwrap().extend([json!({"label": "B", "v": {"e1": 6, "n1": 306, "e2": 29, "n2": 303}}), json!({"label": "C", "v": {"e1": 9, "n1": 3}})]);
    let (st, v) = p(mu.clone(), a.clone()).await;
    assert_eq!((st, v["result"]["pool"]["k"].as_i64(), v["result"]["studies"][1]["text"].as_str()), (200, Some(2), Some("0.20 (0.086 to 0.49)")), "{v}");
    assert!(text(format!("{mu}/forest.svg")).await.1.contains("All studies (random effects)"));
    assert!(text(format!("{mu}/data.csv")).await.1.contains("\"B\",\"\",yes,6,306,29,303,-1.58"));
    assert_eq!(client().get(format!("{mu}/funnel.svg")).header("x-papercow", "1").send().await.unwrap().status(), 400, "too few studies");
    a["measure"] = json!("nonsense");
    assert_eq!(p(mu, a).await.0, 400);
    assert_eq!(g(format!("{u}/meta")).await["analyses"][0]["studies"], 2);
    del(u).await;
    assert!(g(format!("{b}/reviews")).await["reviews"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn other_websites_cannot_use_the_server() {
    let (b, _d, _r, _) = start(7493).await;
    let r = client().post(format!("{b}/open")).json(&json!({"input": "x"})).send().await.unwrap();
    assert_eq!(r.status(), 403, "no custom header");
    let r = client().get(format!("{b}/library")).header("host", "evil.example").send().await.unwrap();
    assert_eq!(r.status(), 403, "DNS rebinding");
}

#[tokio::test]
#[ignore = "keeps running; for trying the app offline"]
async fn hold() {
    let l = tokio::net::TcpListener::bind("127.0.0.1:7499").await.unwrap();
    let pdf = std::env::var("MOCK_PDF").ok().map_or_else(sample_pdf, |p| std::fs::read(p).unwrap());
    axum::serve(l, mock("http://127.0.0.1:7499".into(), pdf)).await.unwrap();
}
