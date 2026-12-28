//! PaperDesk: a research-paper reader that runs on your own computer.

mod config;
mod db;
mod http;
mod ids;
mod insight;
mod llm;
mod model;
mod papers;
mod pdf;
mod score;
mod sources;
mod textscan;

use anyhow::{Context, anyhow};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Multipart, Path, Query, Request, State},
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response, Sse, sse::Event},
    routing::{delete, get, post},
};
use clap::Parser;
use config::{Endpoints, Settings};
use rusqlite::Connection;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::HashMap, path::PathBuf, sync::{Arc, Mutex, MutexGuard, RwLock, atomic::{AtomicBool, Ordering}}};

#[derive(Parser)]
#[command(version, about)]
struct Args {
    /// Paper to open at start: DOI, arXiv ID, link or title
    paper: Option<String>,
    /// Port to listen on
    #[arg(long, default_value_t = 7420)]
    port: u16,
    /// Folder for the library, PDFs and settings
    #[arg(long)]
    data_dir: Option<PathBuf>,
    /// Don't open the browser
    #[arg(long)]
    no_open: bool,
}

pub struct Inner {
    db: Arc<Mutex<Connection>>,
    pub http: http::Http,
    pub eps: Endpoints,
    settings: RwLock<Settings>,
    dir: PathBuf,
    /// One Zotero sync at a time.
    syncing: AtomicBool,
}
pub type App = Arc<Inner>;

impl Inner {
    pub fn db(&self) -> MutexGuard<'_, Connection> { self.db.lock().unwrap_or_else(|e| e.into_inner()) }
    pub fn settings(&self) -> Settings { self.settings.read().unwrap().effective() }
    pub fn pdf_path(&self, id: i64) -> PathBuf { self.dir.join("pdf").join(format!("{id}.pdf")) }
}

struct Fail(anyhow::Error);
impl<E: Into<anyhow::Error>> From<E> for Fail {
    fn from(e: E) -> Self { Fail(e.into()) }
}
impl IntoResponse for Fail {
    fn into_response(self) -> Response {
        (StatusCode::BAD_REQUEST, Json(json!({"error": self.0.to_string()}))).into_response()
    }
}
type Out<T = Json<Value>> = Result<T, Fail>;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args = Args::parse();
    let dir = match args.data_dir {
        Some(d) => d,
        None => directories::ProjectDirs::from("", "", "paperdesk").context("no home folder found; pass --data-dir")?.data_dir().to_path_buf(),
    };
    std::fs::create_dir_all(dir.join("pdf"))?;
    let conn = Arc::new(Mutex::new(db::open(&dir)?));
    let app: App = Arc::new(Inner {
        http: http::Http::new(conn.clone())?, db: conn, eps: Endpoints::from_env(),
        settings: RwLock::new(Settings::load(&dir)?), dir: dir.clone(), syncing: AtomicBool::new(false),
    });
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", args.port)).await
        .with_context(|| format!("port {} is taken; try --port {}", args.port, args.port.wrapping_add(1)))?;
    let mut url = format!("http://127.0.0.1:{}/", listener.local_addr()?.port());
    println!("PaperDesk is running at {url}\nLibrary: {}\nPress Ctrl+C to stop.", dir.display());
    if let Some(p) = args.paper { url += &format!("#open={}", urlencoding::encode(&p)) }
    if !args.no_open { let _ = open::that_detached(&url); }
    axum::serve(listener, router(app)).with_graceful_shutdown(async { let _ = tokio::signal::ctrl_c().await; }).await?;
    Ok(())
}

fn router(app: App) -> Router {
    Router::new()
        .route("/api/library", get(library))
        .route("/api/open", post(open_paper))
        .route("/api/upload", post(upload))
        .route("/api/papers/{id}", get(paper).delete(remove))
        .route("/api/papers/{id}/pdf", get(pdf_file).post(add_pdf))
        .route("/api/papers/{id}/fetch-pdf", post(fetch_pdf))
        .route("/api/papers/{id}/match", post(rematch))
        .route("/api/papers/{id}/text", post(add_text))
        .route("/api/papers/{id}/references", get(references))
        .route("/api/papers/{id}/citations", get(citations))
        .route("/api/papers/{id}/similar", get(similar))
        .route("/api/papers/{id}/people", get(people))
        .route("/api/papers/{id}/researchers", get(researchers))
        .route("/api/papers/{id}/news", get(news))
        .route("/api/papers/{id}/activity", get(activity))
        .route("/api/papers/{id}/timeline", get(timeline))
        .route("/api/papers/{id}/method", get(method).post(method_ai))
        .route("/api/papers/{id}/score", get(score_of))
        .route("/api/papers/{id}/chat", get(chat_log).post(chat).delete(chat_clear))
        .route("/api/authors/{id}", get(author))
        .route("/api/settings", get(settings).post(save_settings))
        .route("/api/cache", delete(clear_cache))
        .route("/api/zotero/groups", get(zotero_groups))
        .route("/api/zotero/collections", get(zotero_collections))
        .route("/api/zotero/sync", post(zotero_sync))
        .fallback(get(asset))
        .layer(DefaultBodyLimit::max(pdf::MAX_PDF + 1024 * 1024))
        .layer(middleware::from_fn(guard))
        .with_state(app)
}

/// Only this computer's own browser tab may talk to the server. The Host check
/// stops DNS rebinding; the custom header stops other websites from posting.
async fn guard(req: Request, next: Next) -> Response {
    let h = req.headers();
    let host = h.get(header::HOST).and_then(|v| v.to_str().ok()).unwrap_or("");
    let name = host.rsplit_once(':').map_or(host, |x| x.0);
    let safe = matches!(*req.method(), Method::GET | Method::HEAD);
    if !matches!(name, "127.0.0.1" | "localhost") || (!safe && !h.contains_key("x-paperdesk")) {
        return (StatusCode::FORBIDDEN, "Forbidden").into_response();
    }
    let mut r = next.run(req).await;
    let h = r.headers_mut();
    h.insert("content-security-policy", HeaderValue::from_static(
        "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self' data: blob:; worker-src 'self' blob:; frame-ancestors 'none'; base-uri 'none'"));
    h.insert("x-content-type-options", HeaderValue::from_static("nosniff"));
    h.insert("referrer-policy", HeaderValue::from_static("no-referrer"));
    r
}

#[derive(rust_embed::RustEmbed)]
#[folder = "web/"]
struct Web;

async fn asset(req: Request) -> Response {
    let path = req.uri().path().trim_start_matches('/');
    let path = if path.is_empty() { "index.html" } else { path };
    if path.starts_with("api/") { return (StatusCode::NOT_FOUND, Json(json!({"error": "No such address"}))).into_response() }
    match Web::get(path) {
        Some(f) => {
            let mime = if path.ends_with(".mjs") { "text/javascript" } else { f.metadata.mimetype() }.to_string();
            let cache = if path.starts_with("vendor/") { "max-age=86400" } else { "no-cache" };
            ([(header::CONTENT_TYPE, mime), (header::CACHE_CONTROL, cache.to_string())], f.data.into_owned()).into_response()
        }
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

// ---- library ----

async fn library(State(a): State<App>) -> Out { Ok(Json(json!({"papers": db::all(&a.db())?}))) }

fn one(a: &App, id: i64, notes: Vec<String>) -> Out {
    let p = db::get(&a.db(), id)?;
    let q = insight::topic_query(&p);
    let mut v = json!({"paper": p, "notes": notes, "bibtex": p.work.bibtex()});
    v["paper"]["topic_query"] = json!(q);
    v["paper"]["printed_refs"] = json!(textscan::references(&p.pages).len());
    v["paper"]["cite_style"] = json!(textscan::cite_style(&p.pages));
    Ok(Json(v))
}

#[derive(Deserialize)]
struct Input { input: String }

async fn open_paper(State(a): State<App>, Json(i): Json<Input>) -> Out {
    match papers::open(&a, i.input.trim()).await? {
        papers::Opened::Paper(id, notes) => one(&a, id, notes),
        papers::Opened::Choices(c) => Ok(Json(json!({"choices": c}))),
    }
}

async fn read_file(mut m: Multipart) -> anyhow::Result<(String, Vec<u8>)> {
    while let Some(f) = m.next_field().await? {
        if f.name() == Some("file") {
            let name = f.file_name().unwrap_or("paper.pdf").to_string();
            return Ok((name, f.bytes().await?.to_vec()));
        }
    }
    Err(anyhow!("No file was sent"))
}

async fn upload(State(a): State<App>, m: Multipart) -> Out {
    let (name, b) = read_file(m).await?;
    let (id, notes) = papers::upload(&a, b, &name).await?;
    one(&a, id, notes)
}
async fn paper(State(a): State<App>, Path(id): Path<i64>) -> Out { one(&a, id, vec![]) }

async fn remove(State(a): State<App>, Path(id): Path<i64>) -> Out {
    db::delete(&mut a.db(), id)?;
    let _ = std::fs::remove_file(a.pdf_path(id));
    Ok(Json(json!({})))
}

async fn pdf_file(State(a): State<App>, Path(id): Path<i64>) -> Response {
    match tokio::fs::read(a.pdf_path(id)).await {
        Ok(b) => ([(header::CONTENT_TYPE, "application/pdf"), (header::CACHE_CONTROL, "no-cache")], b).into_response(),
        Err(_) => (StatusCode::NOT_FOUND, Json(json!({"error": "No PDF saved for this paper"}))).into_response(),
    }
}
async fn add_pdf(State(a): State<App>, Path(id): Path<i64>, m: Multipart) -> Out {
    db::get(&a.db(), id)?;
    papers::attach(&a, id, read_file(m).await?.1).await?;
    one(&a, id, vec![])
}
async fn fetch_pdf(State(a): State<App>, Path(id): Path<i64>) -> Out {
    let p = db::get(&a.db(), id)?;
    papers::fetch_pdf(&a, id, &p.work).await?;
    one(&a, id, vec![])
}
async fn rematch(State(a): State<App>, Path(id): Path<i64>, Json(i): Json<Input>) -> Out {
    match papers::resolve(&a, i.input.trim()).await? {
        papers::Found::Work(w) => {
            if db::find(&a.db(), &w)?.is_some_and(|p| p.id != id) { return Err(anyhow!("“{}” is already in your library", w.title).into()) }
            db::set_work(&a.db(), id, &w)?;
            one(&a, id, vec![])
        }
        papers::Found::Choices(c) => Ok(Json(json!({"choices": c}))),
        papers::Found::Pdf(_) => Err(anyhow!("That link is a PDF. Give the DOI or title instead.").into()),
    }
}

#[derive(Deserialize)]
struct Pages { pages: Vec<String> }
/// Text read by the browser, used when the built-in reader finds none.
async fn add_text(State(a): State<App>, Path(id): Path<i64>, Json(t): Json<Pages>) -> Out {
    let p = db::get(&a.db(), id)?;
    let pages: Vec<String> = t.pages.iter().map(|x| pdf::tidy(x)).collect();
    if pages.iter().map(String::len).sum::<usize>() > p.text_chars { db::set_text(&mut a.db(), id, &pages)? }
    one(&a, id, vec![])
}

// ---- side panels ----

type Q = Query<HashMap<String, String>>;
fn pick<'a>(q: &'a HashMap<String, String>, k: &str, allowed: &[&'a str]) -> &'a str {
    q.get(k).map(String::as_str).filter(|v| allowed.contains(v)).unwrap_or(allowed[0])
}
fn page_no(q: &HashMap<String, String>) -> usize { q.get("page").and_then(|p| p.parse().ok()).unwrap_or(1).clamp(1, 200) }

async fn references(State(a): State<App>, Path(id): Path<i64>) -> Out {
    let p = db::get(&a.db(), id)?;
    let (items, unmatched, n) = insight::references(&a, &p).await;
    Ok(Json(json!({"items": items, "unmatched": unmatched, "warnings": n.0})))
}
async fn citations(State(a): State<App>, Path(id): Path<i64>, Query(q): Q) -> Out {
    let p = db::get(&a.db(), id)?;
    let sort = pick(&q, "sort", &["cited_by_count:desc", "publication_date:desc", "publication_date:asc"]);
    Ok(Json(insight::citations(&a, &p, sort, page_no(&q)).await?))
}
async fn similar(State(a): State<App>, Path(id): Path<i64>) -> Out {
    let p = db::get(&a.db(), id)?;
    let (items, n) = insight::similar(&a, &p).await;
    Ok(Json(json!({"items": items, "warnings": n.0})))
}
async fn people(State(a): State<App>, Path(id): Path<i64>) -> Out {
    let p = db::get(&a.db(), id)?;
    Ok(Json(insight::people(&a, &p).await))
}
async fn researchers(State(a): State<App>, Path(id): Path<i64>) -> Out {
    let p = db::get(&a.db(), id)?;
    Ok(Json(insight::researchers(&a, &p).await))
}

/// The topic to search for. A phrase the user typed is remembered for the paper.
fn topic(a: &App, id: i64, q: &HashMap<String, String>) -> anyhow::Result<String> {
    if let Some(t) = q.get("q").map(|t| t.trim()).filter(|t| !t.is_empty()) {
        db::set_topic(&a.db(), id, t)?;
        return Ok(t.chars().take(200).collect());
    }
    let t = insight::topic_query(&db::get(&a.db(), id)?);
    if t.is_empty() { Err(anyhow!("Type a topic to search for")) } else { Ok(t) }
}
async fn news(State(a): State<App>, Path(id): Path<i64>, Query(q): Q) -> Out {
    let t = topic(&a, id, &q)?;
    Ok(Json(insight::news(&a, &t).await))
}
async fn activity(State(a): State<App>, Path(id): Path<i64>, Query(q): Q) -> Out {
    let t = topic(&a, id, &q)?;
    Ok(Json(insight::activity(&a, &t).await))
}
async fn timeline(State(a): State<App>, Path(id): Path<i64>) -> Out {
    let p = db::get(&a.db(), id)?;
    Ok(Json(insight::timeline(&a, &p).await))
}
async fn method(State(a): State<App>, Path(id): Path<i64>) -> Out {
    let p = db::get(&a.db(), id)?;
    Ok(Json(insight::method_rules(&p)))
}
async fn method_ai(State(a): State<App>, Path(id): Path<i64>) -> Out {
    let p = db::get(&a.db(), id)?;
    Ok(Json(insight::method_ai(&a, &p).await?))
}
async fn score_of(State(a): State<App>, Path(id): Path<i64>) -> Out {
    let p = db::get(&a.db(), id)?;
    let (refs, _, _) = insight::references(&a, &p).await;
    Ok(Json(score::score(&p, &refs, &a.settings().weights, insight::this_year())))
}
async fn author(State(a): State<App>, Path(id): Path<String>, Query(q): Q) -> Out {
    if !id.starts_with('A') || !id[1..].bytes().all(|b| b.is_ascii_digit()) { return Err(anyhow!("Unknown author").into()) }
    let sort = pick(&q, "sort", &["publication_date:desc", "cited_by_count:desc"]);
    let (who, works) = tokio::join!(sources::openalex::author(&a, &id), sources::openalex::author_works(&a, &id, sort, page_no(&q)));
    let (total, items) = works?;
    Ok(Json(json!({"author": who?.ok_or_else(|| anyhow!("No profile found"))?, "total": total, "items": items})))
}

// ---- chat ----

async fn chat_log(State(a): State<App>, Path(id): Path<i64>) -> Out {
    Ok(Json(json!({"messages": db::chat_all(&a.db(), id)?, "ai": a.settings().ai_ready(), "model": a.settings().model})))
}
async fn chat_clear(State(a): State<App>, Path(id): Path<i64>) -> Out {
    db::chat_clear(&a.db(), id)?;
    Ok(Json(json!({})))
}

async fn chat(State(a): State<App>, Path(id): Path<i64>, Json(i): Json<Input>) -> Out<Response> {
    let q = i.input.trim().to_string();
    if q.is_empty() { return Err(anyhow!("Type a question first").into()) }
    let p = db::get(&a.db(), id)?;
    if p.text_chars < 500 { return Err(anyhow!("Chat needs the paper's text. Add a PDF with readable text first.").into()) }

    if !a.settings().ai_ready() {
        // Without a model, show the passages that match best.
        let hits: Vec<Value> = db::search(&a.db(), id, &q, 5)?.into_iter().map(|(n, t)| json!({"page": n, "text": t})).collect();
        let text = if hits.is_empty() { "No passage in the paper matches those words." } else { "These passages match your question best." };
        let meta = json!({"mode": "passages", "passages": hits});
        db::chat_add(&a.db(), id, "user", &q, &json!({"mode": "passages"}))?;
        db::chat_add(&a.db(), id, "assistant", text, &meta)?;
        return Ok(Json(json!({"text": text, "meta": meta})).into_response());
    }

    let (prompt, whole) = insight::chat_prompt(&a, &p, &q)?;
    let mut rx = llm::stream(&a, &prompt).await?;
    let (tx, out) = tokio::sync::mpsc::channel::<Result<Event, std::convert::Infallible>>(64);
    tokio::spawn(async move {
        let ev = |k: &str, v: Value| Ok(Event::default().event(k).data(v.to_string()));
        let (mut text, mut problem) = (String::new(), None);
        while let Some(x) = rx.recv().await {
            match x {
                Ok(t) => { text += &t; if tx.send(ev("delta", json!(t))).await.is_err() { return } }
                Err(e) => { problem = Some(e.to_string()); break }
            }
        }
        if text.trim().is_empty() {
            let _ = tx.send(ev("fail", json!(problem.unwrap_or_else(|| "The model sent an empty answer. Try again.".into())))).await;
            return;
        }
        let meta = json!({"mode": "ai", "whole": whole, "quotes": insight::check_quotes(&p, &text), "problem": problem});
        {
            let c = a.db();
            let _ = db::chat_add(&c, id, "user", &q, &json!({}));
            let _ = db::chat_add(&c, id, "assistant", &text, &meta);
        }
        let _ = tx.send(ev("done", meta)).await;
    });
    let stream = futures_util::stream::unfold(out, |mut r| async move { r.recv().await.map(|x| (x, r)) });
    Ok(Sse::new(stream).into_response())
}

// ---- settings ----

/// Keys are never sent back to the page, only whether one is set.
async fn settings(State(a): State<App>) -> Out {
    let s = a.settings.read().unwrap().clone();
    let e = s.effective();
    Ok(Json(json!({
        "provider": e.provider, "model": s.model, "default_claude_model": config::DEFAULT_CLAUDE_MODEL, "openai_base": s.openai_base, "context_chars": s.context_chars,
        "has": {"openalex_key": !e.openalex_key.is_empty(), "s2_key": !e.s2_key.is_empty(), "anthropic_key": !e.anthropic_key.is_empty(), "openai_key": !e.openai_key.is_empty()},
        "ai_ready": e.ai_ready(), "data_dir": a.dir.display().to_string(),
        "zotero": {"mode": s.zotero_mode, "user": s.zotero_user, "has_key": !e.zotero_key.is_empty(),
                   "group": s.zotero_group, "group_name": s.zotero_group_name,
                   "collection": s.zotero_collection, "collection_name": s.zotero_collection_name},
    })))
}

async fn save_settings(State(a): State<App>, _h: HeaderMap, Json(v): Json<Value>) -> Out {
    {
        let mut s = a.settings.write().unwrap();
        let mut n = s.clone();
        // A missing field stays as it is; an empty string clears it.
        for (k, slot) in [("openalex_key", &mut n.openalex_key), ("s2_key", &mut n.s2_key), ("anthropic_key", &mut n.anthropic_key),
                          ("openai_key", &mut n.openai_key), ("model", &mut n.model), ("openai_base", &mut n.openai_base)] {
            if let Some(x) = v[k].as_str() { *slot = x.trim().to_string() }
        }
        if !v["provider"].is_null() { n.provider = serde_json::from_value(v["provider"].clone()).map_err(|_| anyhow!("Unknown AI provider"))? }
        if let Some(c) = v["context_chars"].as_u64() { n.context_chars = if c == 0 { 0 } else { (c as usize).clamp(4_000, 3_000_000) } }
        let (mode, user) = (n.zotero_mode.clone(), n.zotero_user.clone());
        for (k, slot) in [("zotero_mode", &mut n.zotero_mode), ("zotero_user", &mut n.zotero_user), ("zotero_key", &mut n.zotero_key),
                          ("zotero_group", &mut n.zotero_group), ("zotero_group_name", &mut n.zotero_group_name),
                          ("zotero_collection", &mut n.zotero_collection), ("zotero_collection_name", &mut n.zotero_collection_name)] {
            if let Some(x) = v[k].as_str() { *slot = x.trim().to_string() }
        }
        if !matches!(n.zotero_mode.as_str(), "" | "local" | "web") { return Err(anyhow!("Unknown Zotero connection").into()) }
        if !n.zotero_user.bytes().all(|b| b.is_ascii_digit()) { return Err(anyhow!("The Zotero user ID is a number. It is shown on zotero.org/settings/keys.").into()) }
        if !n.zotero_collection.is_empty() && !sources::zotero::is_key(&n.zotero_collection) { return Err(anyhow!("Unknown Zotero collection").into()) }
        if !sources::zotero::is_group(&n.zotero_group) { return Err(anyhow!("A Zotero group ID is a number").into()) }
        // Another account: the old group and collection may not be in it.
        if (n.zotero_mode != mode || n.zotero_user != user) && v["zotero_collection"].is_null() {
            for f in [&mut n.zotero_group, &mut n.zotero_group_name, &mut n.zotero_collection, &mut n.zotero_collection_name] { f.clear() }
        }
        if n.zotero_group.is_empty() { n.zotero_group_name.clear() }
        if !n.openai_base.is_empty() && !n.openai_base.starts_with("http") { return Err(anyhow!("The server address must start with http:// or https://").into()) }
        if let Some(w) = v["weights"].as_object() {
            n.weights = w.iter().filter(|(k, _)| score::is_metric(k)).filter_map(|(k, x)| Some((k.clone(), x.as_f64()?.clamp(0.0, 100.0)))).collect();
        }
        n.save(&a.dir)?;
        *s = n;
    }
    settings(State(a)).await
}

// ---- Zotero ----

async fn zotero_groups(State(a): State<App>) -> Out {
    Ok(Json(json!({"groups": sources::zotero::groups(&a).await?})))
}

/// `?group=ID` lists a group's collections; without it, the user's own.
async fn zotero_collections(State(a): State<App>, Query(q): Q) -> Out {
    let g = q.get("group").map_or("", |g| g.trim());
    Ok(Json(json!({"collections": sources::zotero::collections(&a, g).await?})))
}

/// Bring in the linked collection's papers, reporting each one as it goes.
async fn zotero_sync(State(a): State<App>) -> Out<Response> {
    let st = a.settings();
    let (group, coll) = (st.zotero_group, st.zotero_collection);
    let items = sources::zotero::items(&a, &group, &coll).await?;
    if a.syncing.swap(true, Ordering::SeqCst) { return Err(anyhow!("A Zotero sync is already running").into()) }
    let (tx, out) = tokio::sync::mpsc::channel::<Result<Event, std::convert::Infallible>>(64);
    tokio::spawn(async move {
        let ev = |k: &str, v: Value| Ok(Event::default().event(k).data(v.to_string()));
        let before = db::all(&a.db()).map(|p| p.len()).unwrap_or(0);
        let (total, mut missing, mut problem) = (items.len(), vec![], None);
        for (i, it) in items.iter().enumerate() {
            // Keeps going if the page is closed; the next visit shows the result.
            let _ = tx.send(ev("item", json!({"n": i + 1, "total": total, "title": it.title}))).await;
            let seen = sources::zotero::seen_key(&group, &it.key);
            if db::zotero_seen(&a.db(), &seen).unwrap_or(false) { continue }
            match papers::from_zotero(&a, &group, it).await {
                Ok(papers::Brought::Paper(id)) => { let _ = db::zotero_mark(&a.db(), &seen, id); }
                Ok(papers::Brought::Missing(why)) => missing.push(json!({"title": it.title, "why": why})),
                Err(e) => { problem = Some(e.to_string()); break }
            }
        }
        let added = db::all(&a.db()).map(|p| p.len()).unwrap_or(0).saturating_sub(before);
        a.syncing.store(false, Ordering::SeqCst);
        let _ = tx.send(ev("done", json!({"total": total, "added": added, "missing": missing, "problem": problem}))).await;
    });
    let stream = futures_util::stream::unfold(out, |mut r| async move { r.recv().await.map(|x| (x, r)) });
    Ok(Sse::new(stream).into_response())
}

async fn clear_cache(State(a): State<App>) -> Out {
    a.db().execute("DELETE FROM http_cache", [])?;
    Ok(Json(json!({})))
}
