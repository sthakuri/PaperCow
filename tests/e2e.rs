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
        301 => Some(oa(301, "Tracing the meta-level: a tracing JIT compiler", 2009, 200, &[10], &[100, 102, 104])), 302 => Some(oa(302, "Unrelated gardening paper", 2001, 3, &[77], &[])), _ => None }
}

async fn works(Query(q): Query<HashMap<String, String>>, base: String) -> Response {
    let f = q.get("filter").cloned().unwrap_or_default();
    if q.get("group_by").is_some_and(|g| g.contains("author")) {
        return Json(json!({"group_by": [{"key": "https://openalex.org/A10", "key_display_name": "Test Author 10", "count": 11}, {"key": "https://openalex.org/A1", "key_display_name": "Test Author 1", "count": 9}, {"key": "https://openalex.org/A21", "key_display_name": "Test Author 21", "count": 4}]})).into_response();
    }
    if q.contains_key("group_by") { return Json(json!({"group_by": (2010..=2026).map(|y| json!({"key": y.to_string(), "count": 40 + (y - 2010) * 9})).collect::<Vec<_>>()})).into_response() }
    let list: Vec<Value> = if let Some(ids) = f.strip_prefix("openalex:") { ids.split('|').filter_map(|i| any(&base, i[1..].parse().ok()?)).collect() }
        else if let Some(d) = f.strip_prefix("doi:") { d.split('|').filter_map(|i| any(&base, i.rsplit('/').next()?.parse().ok()?)).collect() }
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
        let parts = ["It uses trace-based compilation [p. 1]. The authors say \"We present a trace-based compilation ", "technique for dynamic languages\" [p. 1].\n\n- **Gap:** they never say \"this works for every program ever written\"."];
        let mut s = String::from("event: message_start\ndata: {\"type\":\"message_start\"}\n\n");
        for p in parts { s += &format!("event: content_block_delta\ndata: {}\n\n", json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": p}})) }
        s += "event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"}}\n\n";
        return ([("content-type", "text/event-stream")], s).into_response();
    }
    let mut out = serde_json::Map::new();
    for k in b["output_config"]["format"]["schema"]["required"].as_array().unwrap() { out.insert(k.as_str().unwrap().into(), json!([])); }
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
            Json(json!([item("ITEM0001", json!({"itemType": "conferencePaper", "title": TITLE, "DOI": "10.1145/1542476.1542528"})),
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

fn mock(base: String, pdf: Vec<u8>) -> Router {
    let (b1, b2) = (base.clone(), base.clone());
    Router::new()
        .merge(zotero(base))
        .route("/works", get(move |q| works(q, b1)))
        .route("/works/{*id}", get(move |Path(id): Path<String>| async move {
            if id == "10.1145/1542476.1542528" { return Json(json!({"message": {"assertion": [{"name": "received", "value": "14 November 2008"}], "published-online": {"date-parts": [[2009, 6, 15]]}}})).into_response() }
            let n = if id == "doi:10.1145/1542476.1542528" { Some(1) } else { id.trim_start_matches("doi:10.5555/").trim_start_matches('W').parse().ok() };
            n.and_then(|n| any(&b2, n)).map_or(StatusCode::NOT_FOUND.into_response(), |w| Json(w).into_response())
        }))
        .route("/authors", get(|Query(q): Query<HashMap<String, String>>| async move { Json(json!({"results": q["filter"][9..].split('|').map(|i| profile(i[1..].parse().unwrap())).collect::<Vec<_>>()})) }))
        .route("/authors/{id}", get(|Path(id): Path<String>| async move { Json(profile(id[1..].parse().unwrap())) }))
        .route("/graph/v1/paper/{*p}", get(|Path(p): Path<String>| async move {
            if p.ends_with("/references") { Json(json!({"data": [{"citedPaper": s2_paper(100, REFS[0]), "contexts": [], "isInfluential": false}]})).into_response() }
            else if p.ends_with("/citations") { Json(json!({"data": [{"citingPaper": s2_paper(200, "Follow-up study 0 on tracing compilers"), "contexts": ["We build on their <b>trace trees</b>."], "isInfluential": true}]})).into_response() }
            else { StatusCode::NOT_FOUND.into_response() }
        }))
        .route("/recommendations/v1/papers/forpaper/{*p}", get(|| async { Json(json!({"recommendedPapers": [s2_paper(301, "Tracing the meta-level: a tracing JIT compiler")]})) }))
        .route("/rss/search", get(|| async { r#"<rss><channel><item><title>Browsers get faster - Example Times</title><link>https://example.com/a</link><pubDate>Tue, 03 Mar 2026 08:00:00 GMT</pubDate><source url="x">Example Times</source></item></channel></rss>"# }))
        .route("/api/v1/search", get(|| async { StatusCode::BAD_REQUEST }))
        .route("/search/repositories", get(|| async { Json(json!({"items": [{"full_name": "example/tracer", "html_url": "https://github.com/example/tracer", "description": "A tracing JIT", "stargazers_count": 1200, "language": "Rust", "pushed_at": "2026-11-02T00:00:00Z"}]})) }))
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
          "All reported numbers are averaged over 10 runs, and the mean speedup is 2.9x on this suite.", "10. Future Work", "We plan to support more ways of linking traces together in later versions.",
          "References", "[1] V. Bala, E. Duesterwald. Dynamo: A transparent dynamic optimization system. 2000.", "[2] Mozilla. Firefox web browser. http://www.mozilla.com."]])
}

struct Running(Child);
impl Drop for Running { fn drop(&mut self) { let _ = self.0.kill(); let _ = self.0.wait(); } }

async fn start(port: u16) -> (String, tempfile::TempDir, Running, String) {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let up = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(axum::serve(l, mock(up.clone(), sample_pdf())).into_future());
    let dir = tempfile::tempdir().unwrap();
    let mut c = Command::new(env!("CARGO_BIN_EXE_paperdesk"));
    c.args(["--no-open", "--port", &port.to_string(), "--data-dir"]).arg(dir.path()).stdout(Stdio::null()).env("PAPERDESK_ALLOW_LOCAL", "1").env("NO_PROXY", "127.0.0.1");
    for k in ["OPENALEX", "S2", "ARXIV_API", "ARXIV_WEB", "CROSSREF", "GOOGLE_NEWS", "HN", "GITHUB", "ANTHROPIC", "ZOTERO"] { c.env(format!("PAPERDESK_{k}_URL"), &up); }
    for k in ["ANTHROPIC_API_KEY", "OPENAI_API_KEY", "OPENALEX_API_KEY", "S2_API_KEY", "ZOTERO_API_KEY"] { c.env_remove(k); }
    let run = Running(c.spawn().unwrap());
    let base = format!("http://127.0.0.1:{port}/api");
    for _ in 0..100 { if client().get(format!("{base}/library")).send().await.is_ok() { return (base, dir, run, up) } tokio::time::sleep(Duration::from_millis(50)).await }
    panic!("the program did not start");
}
fn client() -> reqwest::Client { reqwest::Client::builder().no_proxy().build().unwrap() }
async fn g(u: String) -> Value { client().get(&u).send().await.unwrap().error_for_status().unwrap_or_else(|e| panic!("{e}")).json().await.unwrap() }
async fn p(u: String, b: Value) -> (u16, Value) { let r = client().post(u).header("x-paperdesk", "1").json(&b).send().await.unwrap(); (r.status().as_u16(), r.json().await.unwrap()) }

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

    let (_, ch) = p(format!("{u}/chat"), json!({"input": "Which benchmark suite was used?"})).await;
    assert_eq!(ch["meta"]["passages"][0]["page"], 2);

    let (st, _) = p(format!("{b}/open"), json!({"input": "10.9999/nothing"})).await;
    assert_eq!(st, 400);
}

#[tokio::test]
async fn ai_answers_are_checked_against_the_pdf() {
    let (b, d, _r, _) = start(7492).await;
    let form = reqwest::multipart::Form::new().part("file", reqwest::multipart::Part::bytes(sample_pdf()).file_name("x.pdf"));
    let v: Value = client().post(format!("{b}/upload")).header("x-paperdesk", "1").multipart(form).send().await.unwrap().json().await.unwrap();
    assert_eq!(v["paper"]["matched"], true, "an uploaded PDF is recognised by its title: {v}");
    let u = format!("{b}/papers/{}", v["paper"]["id"]);

    let (_, s) = p(format!("{b}/settings"), json!({"provider": "anthropic", "anthropic_key": "test-key"})).await;
    assert_eq!(s["ai_ready"], true);
    assert!(!s.to_string().contains("test-key"), "keys never go back to the page");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(d.path().join("settings.json")).unwrap().permissions().mode() & 0o777, 0o600);
    }

    let (st, m) = p(format!("{u}/method"), json!({})).await;
    assert_eq!(st, 200, "{m}");
    assert_eq!(m["sections"]["methodology"][0]["page"], 1);
    assert!(m["sections"]["methodology"][1]["page"].is_null(), "an invented quote has no page");

    let t = client().post(format!("{u}/chat")).header("x-paperdesk", "1").json(&json!({"input": "How?"})).send().await.unwrap().text().await.unwrap();
    let done = t.split("event: done\ndata: ").nth(1).unwrap_or_else(|| panic!("{t}"));
    let meta: Value = serde_json::from_str(done.lines().next().unwrap()).unwrap();
    assert_eq!(meta["quotes"][0]["page"], 1);
    assert!(meta["quotes"][1]["page"].is_null());
    assert_eq!(g(format!("{u}/chat")).await["messages"].as_array().unwrap().len(), 2);

    let (st, e) = p(format!("{b}/settings"), json!({"anthropic_key": "wrong"})).await;
    assert_eq!(st, 200, "{e}");
    let (st, e) = p(format!("{u}/chat"), json!({"input": "Again?"})).await;
    assert_eq!(st, 400);
    assert!(e["error"].as_str().unwrap().contains("did not accept your key"));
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

    let sync = || async { client().post(format!("{b}/zotero/sync")).header("x-paperdesk", "1").send().await.unwrap().text().await.unwrap() };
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

    let d = done(&sync().await);
    assert_eq!(d["added"], 0, "a second sync brings in nothing twice");
    assert_eq!(g(format!("{b}/library")).await["papers"].as_array().unwrap().len(), 2);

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
