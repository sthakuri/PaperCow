//! PaperCow: a research-paper reader that runs on your own computer.
//! On Windows it opens in its own window; elsewhere, in the browser.

// A window program on Windows, so no console appears next to it.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod availability;
mod backup;
mod cite;
mod config;
mod db;
#[cfg(windows)]
mod desktop;
mod explain;
mod figures;
mod follow;
mod http;
mod ids;
mod ink;
mod insight;
mod library;
mod llm;
mod meta;
mod model;
mod notes;
mod ocr;
mod papers;
mod pdf;
mod review;
mod score;
mod second;
mod shelf;
mod sources;
mod stance;
mod statcheck;
mod terms;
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
    /// Don't open a window or the browser; only run the server
    #[arg(long)]
    no_open: bool,
    /// Open in your web browser instead of the PaperCow window (Windows)
    #[arg(long)]
    browser: bool,
}

pub struct Inner {
    db: Arc<Mutex<Connection>>,
    pub http: http::Http,
    pub eps: Endpoints,
    settings: RwLock<Settings>,
    dir: PathBuf,
    /// One Zotero sync at a time.
    syncing: AtomicBool,
    /// Semantic Scholar turned the saved key down; requests go without it until the key changes.
    pub s2_key_refused: AtomicBool,
    /// Looking for new papers and published versions right now.
    pub checking: AtomicBool,
    /// Why the .bib file could not be written, if so.
    pub bib_problem: Mutex<Option<String>>,
    /// Something to tell the user once, on the library page.
    notice: Mutex<Option<String>>,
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

fn main() {
    #[cfg(windows)]
    desktop::attach_console();
    if let Err(e) = run() {
        eprintln!("{e:#}");
        #[cfg(windows)]
        desktop::alert(&format!("{e:#}"));
        std::process::exit(1);
    }
}

fn run() -> anyhow::Result<()> {
    let args = Args::parse();
    let window = cfg!(windows) && !args.browser && !args.no_open;
    let place = |name| directories::ProjectDirs::from("", "", name).map(|d| d.data_dir().to_path_buf());
    let mut copy_from = None;
    let dir = match args.data_dir {
        Some(d) => d,
        None if store_app() => {
            copy_from = ["papercow", "paperdesk"].into_iter().filter_map(place).find(|p| p.join("library.db").exists());
            directories::UserDirs::new().context("no home folder found; pass --data-dir")?.home_dir().join("PaperCow Library")
        }
        None => {
            let dir = place("papercow").context("no home folder found; pass --data-dir")?;
            match place("paperdesk") { Some(old) => carry_over(&old, &dir), None => dir }
        }
    };
    let rt = tokio::runtime::Runtime::new()?;
    // The port comes first: when it is taken, the library is probably open there.
    let listener = rt.block_on(tokio::net::TcpListener::bind(("127.0.0.1", args.port)))
        .with_context(|| format!("Port {} is taken, perhaps by PaperCow already running. Close it, or start with --port {}.", args.port, args.port.wrapping_add(1)))?;
    let copied = match copy_from {
        Some(old) => bring_copy(&old, &dir).with_context(|| format!("Your library could not be copied from {} to {}", old.display(), dir.display()))?,
        None => None,
    };
    std::fs::create_dir_all(dir.join("pdf"))?;
    let notice = backup::apply(&dir).unwrap_or_else(|e| Some(format!("Your backup could not be restored yet: {e}. PaperCow will try again the next time it starts."))).or(copied);
    let conn = Arc::new(Mutex::new(db::open(&dir)?));
    let app: App = Arc::new(Inner {
        http: http::Http::new(conn.clone())?, db: conn, eps: Endpoints::from_env(),
        settings: RwLock::new(Settings::load(&dir)?), dir: dir.clone(), syncing: AtomicBool::new(false), s2_key_refused: AtomicBool::new(false),
        checking: AtomicBool::new(false), bib_problem: Mutex::new(None), notice: Mutex::new(notice),
    });
    let mut url = format!("http://127.0.0.1:{}/", listener.local_addr()?.port());
    let stop = if window { "Close the window to stop." } else { "Press Ctrl+C to stop." };
    println!("PaperCow is running at {url}\nLibrary: {}\n{stop}", dir.display());
    if let Some(p) = args.paper { url += &format!("#open={}", urlencoding::encode(&p)) }
    rt.spawn(follow::keep_checking(app.clone()));
    let server = axum::serve(listener, router(app));
    if window {
        let task = rt.spawn(server.into_future());
        #[cfg(windows)]
        desktop::show(&url, &dir)?;
        task.abort();
        return Ok(());
    }
    if !args.no_open { let _ = open::that_detached(&url); }
    rt.block_on(server.with_graceful_shutdown(async { let _ = tokio::signal::ctrl_c().await; }).into_future())?;
    Ok(())
}

/// The app was called PaperDesk before. Move a library kept under that name
/// to the new folder, once. If it can't be moved (for example, the old app is
/// still open), keep using it where it is.
fn carry_over(old: &std::path::Path, new: &std::path::Path) -> PathBuf {
    if new.exists() || !old.join("library.db").exists() { return new.to_path_buf() }
    let moved = new.parent().is_none_or(|p| std::fs::create_dir_all(p).is_ok()) && std::fs::rename(old, new).is_ok();
    if !moved { return old.to_path_buf() }
    println!("Moved your library from {} to {}", old.display(), new.display());
    // Tidy the old app's now-empty folder (Windows: %APPDATA%\paperdesk). Only an empty folder is removed.
    if let Some(p) = old.parent().filter(|p| p.file_name().is_some_and(|n| n == "paperdesk")) { let _ = std::fs::remove_dir(p); }
    new.to_path_buf()
}

/// Was PaperCow installed as a Windows package (from the Microsoft Store)?
/// Windows then puts new files under AppData in a private folder, edits the
/// ones already there in place, and deletes the private folder on uninstall.
/// A library there would be split and then lost, so it is kept elsewhere.
fn store_app() -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::{Foundation::APPMODEL_ERROR_NO_PACKAGE, Storage::Packaging::Appx::GetCurrentPackageFullName};
        let mut len = 0;
        unsafe { GetCurrentPackageFullName(&mut len, std::ptr::null_mut()) != APPMODEL_ERROR_NO_PACKAGE }
    }
    #[cfg(not(windows))]
    false
}

/// The first time the Store version starts, copy the library of the downloaded
/// version, which stays as it is. Returns what to tell the user, if anything was copied.
fn bring_copy(old: &std::path::Path, new: &std::path::Path) -> std::io::Result<Option<String>> {
    fn copy(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
        std::fs::create_dir_all(to)?;
        for e in std::fs::read_dir(from)? {
            let e = e?;
            if e.file_name() == "webview" { continue } // the browser's own cache
            let to = to.join(e.file_name());
            if e.file_type()?.is_dir() { copy(&e.path(), &to)? } else { std::fs::copy(e.path(), to)?; }
        }
        Ok(())
    }
    if new.exists() { return Ok(None) }
    // Under another name until complete, so that a copy cut short is never taken for the library.
    let part = new.with_extension("part");
    if part.exists() { std::fs::remove_dir_all(&part)? }
    copy(old, &part)?;
    std::fs::rename(&part, new)?;
    Ok(Some(format!("Your library was copied to {}. The one you had before is still in {}; changes made here don't appear there.", new.display(), old.display())))
}

fn router(app: App) -> Router {
    Router::new()
        .route("/api/library", get(library))
        .route("/api/labels", post(label))
        .route("/api/collections", post(collection_new))
        .route("/api/collections/{id}", post(collection_edit).delete(collection_delete))
        .route("/api/backup", get(backup_file))
        .route("/api/restore", post(restore).delete(restore_cancel).layer(DefaultBodyLimit::disable()))
        .route("/api/search", get(search_all))
        .route("/api/compare", get(compare))
        .route("/api/ask", post(ask))
        .route("/api/map", get(map))
        .route("/api/export", get(export))
        .route("/api/notes.md", get(all_notes))
        .route("/api/updates", get(updates))
        .route("/api/following", get(following).post(follow_new))
        .route("/api/following/check", post(follow_check))
        .route("/api/following/seen", post(follow_seen))
        .route("/api/following/{id}", delete(unfollow))
        .route("/api/reviews", get(reviews).post(review_new))
        .route("/api/reviews/{id}", get(review_get).post(review_edit).delete(review_delete))
        .route("/api/reviews/shared", post(review_shared))
        .route("/api/reviews/{id}/share.json", get(review_share))
        .route("/api/reviews/{id}/conflicts", get(review_conflicts))
        .route("/api/reviews/{id}/settle/{item}", post(review_settle))
        .route("/api/reviews/{id}/second", delete(review_alone))
        .route("/api/reviews/{id}/items", get(review_items))
        .route("/api/reviews/{id}/items/{item}", post(review_decide))
        .route("/api/reviews/{id}/add", post(review_add))
        .route("/api/reviews/{id}/import", post(review_import))
        .route("/api/reviews/{id}/source", delete(review_source))
        .route("/api/reviews/{id}/prisma.svg", get(review_svg))
        .route("/api/reviews/{id}/decisions.csv", get(review_csv))
        .route("/api/reviews/{id}/meta", get(meta_list).post(meta_new))
        .route("/api/reviews/{id}/meta/{meta}", get(meta_get).post(meta_save).delete(meta_delete))
        .route("/api/reviews/{id}/meta/{meta}/{file}", get(meta_file))
        .route("/api/open", post(open_paper))
        .route("/api/upload", post(upload))
        .route("/api/papers", delete(remove_many))
        .route("/api/papers/{id}", get(paper).delete(remove))
        .route("/api/papers/{id}/pdf", get(pdf_file).post(add_pdf))
        .route("/api/papers/{id}/fetch-pdf", post(fetch_pdf))
        .route("/api/papers/{id}/match", post(rematch))
        .route("/api/papers/{id}/text", post(add_text))
        .route("/api/papers/{id}/ocr", get(ocr_layout).post(ocr_page))
        .route("/api/ocr/{file}", get(ocr_language))
        .route("/api/papers/{id}/figures", get(figure_list))
        .route("/api/papers/{id}/terms", get(term_list).post(terms_ai))
        .route("/api/papers/{id}/explain", post(explain_passage))
        .route("/api/papers/{id}/notes", get(note_list).post(note_add))
        .route("/api/papers/{id}/notes/{note}", post(note_edit).delete(note_delete))
        .route("/api/papers/{id}/notes.md", get(note_file))
        .route("/api/papers/{id}/ink", get(ink_list).post(ink_add))
        .route("/api/papers/{id}/ink/{line}", delete(ink_delete))
        .route("/api/papers/{id}/published", get(published).post(published_choice))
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
        .route("/api/papers/{id}/notices", get(notices))
        .route("/api/papers/{id}/stats", get(stats))
        .route("/api/papers/{id}/availability", get(availability))
        .route("/api/papers/{id}/stance", get(stance_of).post(stance_ai))
        .route("/api/papers/{id}/chat", get(chat_log).post(chat).delete(chat_clear))
        .route("/api/authors/{id}", get(author))
        .route("/api/settings", get(settings).post(save_settings))
        .route("/api/cache", delete(clear_cache))
        .route("/api/zotero/groups", get(zotero_groups))
        .route("/api/zotero/collections", get(zotero_collections))
        .route("/api/zotero/sync", post(zotero_sync))
        .fallback(get(asset))
        .layer(middleware::from_fn_with_state(app.clone(), keep_bib))
        .layer(DefaultBodyLimit::max(pdf::MAX_PDF + 1024 * 1024))
        .layer(middleware::from_fn(guard))
        .with_state(app)
}

/// After anything that may have changed the library, bring the .bib file up to date.
async fn keep_bib(State(a): State<App>, req: Request, next: Next) -> Response {
    // Drawing saves every line on its own and never changes a citation.
    let changes = !matches!(*req.method(), Method::GET | Method::HEAD) && !req.uri().path().contains("/ink");
    let r = next.run(req).await;
    if changes && r.status().is_success() { cite::sync(&a) }
    r
}

/// Only this computer's own browser tab may talk to the server. The Host check
/// stops DNS rebinding; the custom header stops other websites from posting.
async fn guard(req: Request, next: Next) -> Response {
    let h = req.headers();
    let host = h.get(header::HOST).and_then(|v| v.to_str().ok()).unwrap_or("");
    let name = host.rsplit_once(':').map_or(host, |x| x.0);
    let safe = matches!(*req.method(), Method::GET | Method::HEAD);
    if !matches!(name, "127.0.0.1" | "localhost") || (!safe && !h.contains_key("x-papercow")) {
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

#[cfg(test)]
mod tests {
    #[test]
    fn an_old_paperdesk_library_moves_to_the_new_folder() {
        let t = tempfile::tempdir().unwrap();
        let (old, new) = (t.path().join("paperdesk").join("data"), t.path().join("papercow").join("data"));
        std::fs::create_dir_all(old.join("pdf")).unwrap();
        std::fs::write(old.join("library.db"), "x").unwrap();
        std::fs::write(old.join("pdf").join("1.pdf"), "y").unwrap();
        assert_eq!(super::carry_over(&old, &new), new);
        assert!(new.join("library.db").exists() && new.join("pdf").join("1.pdf").exists());
        assert!(!t.path().join("paperdesk").exists(), "the empty old folder is tidied away");

        // Once moved, or when there is nothing to move, the new folder is used as it is.
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("library.db"), "z").unwrap();
        assert_eq!(super::carry_over(&old, &new), new);
        assert_eq!(std::fs::read_to_string(new.join("library.db")).unwrap(), "x", "an existing new library is never replaced");
        let fresh = t.path().join("fresh");
        assert_eq!(super::carry_over(&t.path().join("none"), &fresh), fresh);
    }

    #[test]
    fn store_version_copies_the_library_once() {
        // Tests run outside any package.
        assert!(!super::store_app());

        let t = tempfile::tempdir().unwrap();
        let (old, new) = (t.path().join("data"), t.path().join("PaperCow Library"));
        for d in ["pdf", "webview"] { std::fs::create_dir_all(old.join(d)).unwrap() }
        for f in ["library.db", "pdf/1.pdf", "webview/cache"] { std::fs::write(old.join(f), "x").unwrap() }
        std::fs::create_dir_all(t.path().join("PaperCow Library.part/pdf")).unwrap();
        std::fs::write(t.path().join("PaperCow Library.part/pdf/half.pdf"), "cut short").unwrap();

        assert!(super::bring_copy(&old, &new).unwrap().is_some());
        assert!(new.join("library.db").exists() && new.join("pdf/1.pdf").exists() && old.join("library.db").exists());
        assert!(!new.join("webview").exists() && !new.join("pdf/half.pdf").exists() && !t.path().join("PaperCow Library.part").exists());

        std::fs::write(new.join("library.db"), "newer").unwrap();
        assert!(super::bring_copy(&old, &new).unwrap().is_none());
        assert_eq!(std::fs::read_to_string(new.join("library.db")).unwrap(), "newer", "a library already there is never replaced");
    }
}

// ---- library ----

async fn library(State(a): State<App>) -> Out {
    let c = a.db();
    Ok(Json(json!({"papers": db::all(&c)?, "labels": shelf::labels(&c)?, "collections": shelf::collections(&c)?, "notice": a.notice.lock().unwrap().take()})))
}

async fn label(State(a): State<App>, Json(x): Json<shelf::Change>) -> Out {
    shelf::change(&mut a.db(), &x)?;
    let c = a.db();
    Ok(Json(json!({"labels": shelf::labels(&c)?, "collections": shelf::collections(&c)?})))
}
async fn collection_new(State(a): State<App>, Json(v): Json<Value>) -> Out {
    let id = shelf::create(&a.db(), v["name"].as_str().unwrap_or(""))?;
    Ok(Json(json!({"id": id, "collections": shelf::collections(&a.db())?})))
}
async fn collection_edit(State(a): State<App>, Path(id): Path<i64>, Json(v): Json<Value>) -> Out {
    if let Some(n) = v["name"].as_str() { shelf::rename(&a.db(), id, n)? }
    if let Some(p) = v["bib_file"].as_str() {
        let p = p.trim().trim_matches('"');
        cite::check_place(p)?;
        cite::check_free(&a, p, Some(id))?;
        shelf::set_bib(&a.db(), id, p)?;
    }
    Ok(Json(json!({"collections": shelf::collections(&a.db())?})))
}
async fn collection_delete(State(a): State<App>, Path(id): Path<i64>) -> Out {
    shelf::delete(&a.db(), id)?;
    Ok(Json(json!({})))
}

// ---- backup ----

async fn backup_file(State(a): State<App>) -> Out<Response> {
    let dir = a.dir.clone();
    // Built on disk, in a file without a name that goes away by itself, so its size is known and errors show in time.
    let (f, len) = tokio::task::spawn_blocking(move || -> anyhow::Result<_> {
        use std::io::Seek;
        let mut f = tempfile::tempfile_in(&dir)?;
        backup::write(&dir, &mut f).context("The backup could not be made")?;
        let len = f.seek(std::io::SeekFrom::End(0))?;
        f.rewind()?;
        Ok((f, len))
    }).await?.map_err(|e| anyhow!("{e:#}"))?;
    let stream = futures_util::stream::unfold(tokio::fs::File::from_std(f), |mut f| async move {
        use tokio::io::AsyncReadExt;
        let mut b = vec![0; 256 * 1024];
        match f.read(&mut b).await { Ok(0) => None, Ok(n) => { b.truncate(n); Some((Ok(b), f)) } Err(e) => Some((Err(e), f)) }
    });
    let name = format!("attachment; filename=\"papercow-backup-{}.zip\"", insight::iso_day(http::now()));
    Ok(([(header::CONTENT_TYPE, "application/zip".to_string()), (header::CONTENT_LENGTH, len.to_string()), (header::CONTENT_DISPOSITION, name), (header::CACHE_CONTROL, "no-store".into())], axum::body::Body::from_stream(stream)).into_response())
}

/// Check a backup and keep it ready. It takes the library's place at the next start.
async fn restore(State(a): State<App>, mut m: Multipart) -> Out {
    use tokio::io::{AsyncSeekExt, AsyncWriteExt};
    while let Some(mut part) = m.next_field().await? {
        if part.name() != Some("file") { continue }
        let mut f = tokio::fs::File::from_std(tempfile::tempfile_in(&a.dir)?);
        while let Some(b) = part.chunk().await? { f.write_all(&b).await? }
        f.flush().await?;
        f.rewind().await?;
        let (f, dir) = (f.into_std().await, a.dir.clone());
        return Ok(Json(tokio::task::spawn_blocking(move || backup::stage(&dir, f)).await??));
    }
    Err(anyhow!("No file was sent").into())
}
async fn restore_cancel(State(a): State<App>) -> Out {
    backup::cancel(&a.dir)?;
    Ok(Json(json!({})))
}

fn one(a: &App, id: i64, notes: Vec<String>) -> Out {
    let p = db::get(&a.db(), id)?;
    let q = insight::topic_query(&p);
    let (key, w) = (db::cite_key(&a.db(), id, &p.work)?, &p.work);
    let watched = if w.id.is_empty() { None } else { follow::following(&a.db(), "paper", &w.id)? };
    let mut v = json!({"paper": p, "notes": notes, "bibtex": cite::bibtex(w, &key), "watch": watched, "labels": shelf::labels_of(&a.db(), id)?, "preprint": p.matched && w.is_preprint(), "scan": ocr::state(&a.db(), &p)?});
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
    remove_papers(&a, &[id])
}
#[derive(serde::Deserialize)]
struct Ids { ids: Vec<i64> }
async fn remove_many(State(a): State<App>, Json(x): Json<Ids>) -> Out {
    if x.ids.is_empty() { return Err(anyhow!("Choose at least one paper").into()) }
    remove_papers(&a, &x.ids)
}
fn remove_papers(a: &App, ids: &[i64]) -> Out {
    db::delete(&mut a.db(), ids)?;
    for id in ids { let _ = std::fs::remove_file(a.pdf_path(*id)); }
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
            db::forget_key(&a.db(), id)?; // it is another paper now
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

// ---- text recognition ----

async fn ocr_layout(State(a): State<App>, Path(id): Path<i64>) -> Out { Ok(Json(ocr::layout(&a.db(), id)?)) }
async fn ocr_page(State(a): State<App>, Path(id): Path<i64>, Json(p): Json<ocr::Page>) -> Out {
    ocr::save(&mut a.db(), id, &p)?;
    Ok(Json(json!({})))
}
/// Language data, asked for by the text recognition as `deu.traineddata.gz`.
async fn ocr_language(State(a): State<App>, Path(name): Path<String>) -> Out<Response> {
    let lang = name.strip_suffix(".traineddata.gz").unwrap_or("");
    let b = match Web::get(&format!("vendor/tesseract/{name}")) { Some(f) if lang == "eng" => f.data.into_owned(), _ => ocr::language(&a, lang).await? };
    Ok(([(header::CONTENT_TYPE, "application/gzip")], b).into_response())
}

// ---- figures, terms, explaining ----

async fn figure_list(State(a): State<App>, Path(id): Path<i64>) -> Out { Ok(Json(json!({"items": figures::list(&db::get(&a.db(), id)?.pages)}))) }
async fn term_list(State(a): State<App>, Path(id): Path<i64>) -> Out {
    let p = db::get(&a.db(), id)?;
    Ok(Json(terms::all(&a, &p)?))
}
async fn terms_ai(State(a): State<App>, Path(id): Path<i64>) -> Out {
    let p = db::get(&a.db(), id)?;
    Ok(Json(terms::symbols_ai(&a, &p).await?))
}
/// Streams like the chat. Without a model: what the paper itself says about the words in the passage.
async fn explain_passage(State(a): State<App>, Path(id): Path<i64>, Json(q): Json<explain::Ask>) -> Out<Response> {
    explain::check(&q)?;
    let p = db::get(&a.db(), id)?;
    if !a.settings().ai_ready() {
        let hits: Vec<Value> = db::search(&a.db(), id, &q.passage, 6)?.into_iter().filter(|(n, _)| *n != q.page).take(3).map(|(n, t)| json!({"page": n, "text": t})).collect();
        return Ok(Json(json!({"text": "", "meta": {"mode": "passages", "terms": terms::within(&p.pages, &q.passage), "passages": hits}})).into_response());
    }
    let (prompt, whole) = explain::prompt(&a, &p, &q)?;
    let rx = llm::stream(&a, &prompt).await?;
    // A translation quotes nothing from the paper word for word.
    let check = q.mode == "explain";
    Ok(answer(rx, move |text, problem| json!({"mode": "ai", "whole": whole, "problem": problem, "quotes": if check { insight::check_quotes(&p, text) } else { vec![] }})))
}

/// Pass a model's answer on as it comes in. `finish` gets the whole text, and why it stopped early if it did, and says what goes with it.
fn answer(mut rx: tokio::sync::mpsc::Receiver<anyhow::Result<String>>, finish: impl FnOnce(&str, Option<String>) -> Value + Send + 'static) -> Response {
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
        let _ = tx.send(ev("done", finish(&text, problem))).await;
    });
    let stream = futures_util::stream::unfold(out, |mut r| async move { r.recv().await.map(|x| (x, r)) });
    Sse::new(stream).into_response()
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
    Ok(Json(json!({"items": items, "unmatched": unmatched, "warnings": sources::s2::with_note(&a, n.0)})))
}
async fn citations(State(a): State<App>, Path(id): Path<i64>, Query(q): Q) -> Out {
    let p = db::get(&a.db(), id)?;
    let sort = pick(&q, "sort", &["cited_by_count:desc", "publication_date:desc", "publication_date:asc"]);
    Ok(Json(insight::citations(&a, &p, sort, page_no(&q)).await?))
}
async fn similar(State(a): State<App>, Path(id): Path<i64>) -> Out {
    let p = db::get(&a.db(), id)?;
    let (items, n) = insight::similar(&a, &p).await;
    Ok(Json(json!({"items": items, "warnings": sources::s2::with_note(&a, n.0)})))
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
    let mut p = db::get(&a.db(), id)?;
    let (refs, _, _) = insight::references(&a, &p).await;
    p.work.retracted = insight::retracted(&a, &p).await;
    Ok(Json(score::score(&p, &refs, &a.settings().weights, insight::this_year())))
}

// ---- checks ----

async fn notices(State(a): State<App>, Path(id): Path<i64>) -> Out {
    let p = db::get(&a.db(), id)?;
    Ok(Json(insight::notices(&a, &p).await))
}
async fn stats(State(a): State<App>, Path(id): Path<i64>) -> Out {
    let p = db::get(&a.db(), id)?;
    let mut v = statcheck::check(&p.pages);
    v["has_text"] = json!(p.text_chars > 2000);
    Ok(Json(v))
}
async fn availability(State(a): State<App>, Path(id): Path<i64>) -> Out {
    let p = db::get(&a.db(), id)?;
    Ok(Json(availability::check(&a, &p).await))
}
async fn stance_of(State(a): State<App>, Path(id): Path<i64>) -> Out {
    let p = db::get(&a.db(), id)?;
    Ok(Json(stance::summary(&a, &p).await?))
}
async fn stance_ai(State(a): State<App>, Path(id): Path<i64>) -> Out {
    let p = db::get(&a.db(), id)?;
    Ok(Json(stance::sort_with_ai(&a, &p).await?))
}
async fn author(State(a): State<App>, Path(id): Path<String>, Query(q): Q) -> Out {
    if !id.starts_with('A') || !id[1..].bytes().all(|b| b.is_ascii_digit()) { return Err(anyhow!("Unknown author").into()) }
    let sort = pick(&q, "sort", &["publication_date:desc", "cited_by_count:desc"]);
    let (who, works) = tokio::join!(sources::openalex::author(&a, &id), sources::openalex::author_works(&a, &id, sort, page_no(&q)));
    let (total, items) = works?;
    let watch = follow::following(&a.db(), "author", &id)?;
    Ok(Json(json!({"watch": watch, "author": who?.ok_or_else(|| anyhow!("No profile found"))?, "total": total, "items": items})))
}

// ---- highlights and notes ----

/// Text to save as a file.
fn file(name: &str, mime: &str, text: String) -> Response {
    let name: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || "-_.".contains(c) { c } else { '-' }).collect();
    ([(header::CONTENT_TYPE, format!("{mime}; charset=utf-8")), (header::CONTENT_DISPOSITION, format!("attachment; filename=\"{name}\"")), (header::CACHE_CONTROL, "no-store".into())], text).into_response()
}

async fn note_list(State(a): State<App>, Path(id): Path<i64>) -> Out { Ok(Json(json!({"notes": notes::all(&a.db(), id)?}))) }
async fn note_add(State(a): State<App>, Path(id): Path<i64>, Json(n): Json<notes::Note>) -> Out {
    let new = notes::add(&a.db(), id, &n)?;
    Ok(Json(json!({"id": new, "notes": notes::all(&a.db(), id)?})))
}
async fn note_edit(State(a): State<App>, Path((id, note)): Path<(i64, i64)>, Json(v): Json<Value>) -> Out {
    notes::edit(&a.db(), id, note, v["note"].as_str(), v["color"].as_str())?;
    note_list(State(a), Path(id)).await
}
async fn note_delete(State(a): State<App>, Path((id, note)): Path<(i64, i64)>) -> Out {
    notes::delete(&a.db(), id, note)?;
    note_list(State(a), Path(id)).await
}
async fn note_file(State(a): State<App>, Path(id): Path<i64>) -> Out<Response> {
    let c = a.db();
    let w = db::get(&c, id)?.work;
    let key = db::cite_key(&c, id, &w)?;
    Ok(file(&format!("{key}.md"), "text/markdown", notes::markdown(&w, &key, &notes::all(&c, id)?, true)))
}
async fn all_notes(State(a): State<App>) -> Out<Response> { Ok(file("papercow-notes.md", "text/markdown", notes::everything(&a.db())?)) }

async fn ink_list(State(a): State<App>, Path(id): Path<i64>) -> Out { Ok(Json(json!({"lines": ink::all(&a.db(), id)?}))) }
async fn ink_add(State(a): State<App>, Path(id): Path<i64>, Json(l): Json<ink::Line>) -> Out { Ok(Json(json!({"id": ink::add(&a.db(), id, &l)?}))) }
async fn ink_delete(State(a): State<App>, Path((id, line)): Path<(i64, i64)>) -> Out {
    ink::delete(&a.db(), id, line)?;
    Ok(Json(json!({})))
}

// ---- citations ----

/// `?format=bib` and so on, for the whole library or a `&collection=1`, `&tag=x` or `&status=done` of it, `&ids=1,2`, or what a `&review=1` included. `&save=1` downloads a file.
async fn export(State(a): State<App>, Query(q): Q) -> Out<Response> {
    let format = pick(&q, "format", &cite::FORMATS);
    let list = match (q.get("review"), q.get("ids")) {
        (Some(r), _) => cite::with_keys(review::included(&a.db(), r.parse().map_err(|_| anyhow!("Unknown review"))?)?),
        (_, Some(l)) => {
            let ids: Vec<i64> = l.split(',').map(|x| x.trim().parse()).collect::<Result<_, _>>().map_err(|_| anyhow!("Unknown paper"))?;
            cite::from_library(&a.db(), Some(&ids))?
        }
        _ => { let c = a.db(); cite::from_library(&c, shelf::scope(&c, &q)?.as_deref())? }
    };
    if list.is_empty() { return Err(anyhow!("There are no papers to cite").into()) }
    let text = cite::export(&list, format)?;
    if !q.contains_key("save") { return Ok(Json(json!({"text": text, "count": list.len()})).into_response()) }
    let name = if list.len() == 1 { list[0].0.clone() } else { "papercow".into() };
    Ok(match format {
        "bib" => file(&format!("{name}.bib"), "application/x-bibtex", text),
        "ris" => file(&format!("{name}.ris"), "application/x-research-info-systems", text),
        _ => file(&format!("{name}-{format}.txt"), "text/plain", text),
    })
}

// ---- keeping up ----

async fn updates(State(a): State<App>) -> Out { Ok(Json(follow::brief(&a)?)) }
async fn following(State(a): State<App>) -> Out { Ok(Json(follow::overview(&a)?)) }

#[derive(Deserialize)]
struct Follow { kind: String, target: String, #[serde(default)] label: String }
async fn follow_new(State(a): State<App>, Json(f): Json<Follow>) -> Out {
    follow::add(&a, &f.kind, &f.target, &f.label).await?;
    following(State(a)).await
}
async fn unfollow(State(a): State<App>, Path(id): Path<i64>) -> Out {
    follow::remove(&a.db(), id)?;
    following(State(a)).await
}
async fn follow_seen(State(a): State<App>, Json(v): Json<Value>) -> Out {
    follow::seen(&a.db(), v["id"].as_i64())?;
    following(State(a)).await
}
async fn follow_check(State(a): State<App>) -> Out {
    follow::check(&a, true).await?;
    following(State(a)).await
}
async fn published(State(a): State<App>, Path(id): Path<i64>) -> Out {
    let p = db::get(&a.db(), id)?;
    Ok(Json(json!({"work": follow::published(&a, &p).await?})))
}
async fn published_choice(State(a): State<App>, Path(id): Path<i64>, Json(v): Json<Value>) -> Out {
    if v["use"] == true { follow::use_published(&a.db(), id)? } else { follow::keep_preprint(&a.db(), id)? }
    one(&a, id, vec![])
}

// ---- systematic reviews ----

async fn reviews(State(a): State<App>) -> Out { Ok(Json(json!({"reviews": review::list(&a.db())?}))) }
#[derive(Deserialize)]
struct Heading { title: String, #[serde(default)] question: String }
async fn review_new(State(a): State<App>, Json(h): Json<Heading>) -> Out {
    let id = review::create(&a.db(), &h.title, &h.question)?;
    review_get(State(a), Path(id)).await
}
async fn review_get(State(a): State<App>, Path(id): Path<i64>) -> Out {
    let c = a.db();
    let mut v = review::get(&c, id)?;
    v["reasons"] = json!(review::reasons(&c, id)?);
    Ok(Json(v))
}
async fn review_edit(State(a): State<App>, Path(id): Path<i64>, Json(h): Json<Heading>) -> Out {
    review::rename(&a.db(), id, &h.title, &h.question)?;
    review_get(State(a), Path(id)).await
}
async fn review_delete(State(a): State<App>, Path(id): Path<i64>) -> Out {
    review::delete(&a.db(), id)?;
    Ok(Json(json!({})))
}
async fn review_items(State(a): State<App>, Path(id): Path<i64>, Query(q): Q) -> Out {
    let offset = q.get("offset").and_then(|o| o.parse().ok()).unwrap_or(0);
    Ok(Json(json!({"items": review::items(&a.db(), id, q.get("view").map_or("screen", |v| v.as_str()), offset)?})))
}
async fn review_decide(State(a): State<App>, Path((id, item)): Path<(i64, i64)>, Json(d): Json<review::Decision>) -> Out {
    review::decide(&a.db(), id, item, &d)?;
    review_get(State(a), Path(id)).await
}
/// The records for a colleague; with `&name=`, the decisions made here too.
async fn review_share(State(a): State<App>, Path(id): Path<i64>, Query(q): Q) -> Out<Response> {
    let name = q.get("name").map(String::as_str);
    let text = second::share(&a.db(), id, name)?;
    Ok(file(if name.is_some() { "review-decisions.papercow.json" } else { "review-records.papercow.json" }, "application/json", text))
}
async fn review_shared(State(a): State<App>, m: Multipart) -> Out {
    let b = read_file(m).await?.1;
    Ok(Json(second::import(&mut a.db(), &b)?))
}
async fn review_conflicts(State(a): State<App>, Path(id): Path<i64>) -> Out { Ok(Json(json!({"items": second::conflicts(&a.db(), id)?}))) }
async fn review_settle(State(a): State<App>, Path((id, item)): Path<(i64, i64)>, Json(d): Json<review::Decision>) -> Out {
    second::settle(&mut a.db(), id, item, &d)?;
    review_get(State(a), Path(id)).await
}
async fn review_alone(State(a): State<App>, Path(id): Path<i64>) -> Out {
    second::forget(&a.db(), id)?;
    review_get(State(a), Path(id)).await
}

fn source_of(q: &HashMap<String, String>) -> (&str, &str) { let g = |k: &str| q.get(k).map_or("", |v| v.as_str()); (g("source"), g("kind")) }

/// Papers of the library, all or `ids`, as records of the review.
async fn review_add(State(a): State<App>, Path(id): Path<i64>, Query(q): Q, Json(v): Json<Value>) -> Out {
    let ids: Option<Vec<i64>> = v["ids"].as_array().map(|l| l.iter().filter_map(Value::as_i64).collect());
    let mut c = a.db();
    let works = review::from_library(&c, ids.as_deref())?;
    let (source, kind) = source_of(&q);
    Ok(Json(review::add(&mut c, id, &works, source, kind)?))
}
/// A file of search results exported from a database.
async fn review_import(State(a): State<App>, Path(id): Path<i64>, Query(q): Q, m: Multipart) -> Out {
    let works = review::read(&read_file(m).await?.1)?;
    let (source, kind) = source_of(&q);
    Ok(Json(review::add(&mut a.db(), id, &works, source, kind)?))
}
async fn review_source(State(a): State<App>, Path(id): Path<i64>, Query(q): Q) -> Out {
    let (source, kind) = source_of(&q);
    review::remove_source(&mut a.db(), id, source, kind)?;
    review_get(State(a), Path(id)).await
}
async fn review_svg(State(a): State<App>, Path(id): Path<i64>, Query(q): Q) -> Out<Response> {
    let s = review::svg(&a.db(), id)?;
    if q.contains_key("save") { return Ok(file("prisma-flow-diagram.svg", "image/svg+xml", s)) }
    Ok(([(header::CONTENT_TYPE, "image/svg+xml"), (header::CACHE_CONTROL, "no-store")], s).into_response())
}
async fn review_csv(State(a): State<App>, Path(id): Path<i64>) -> Out<Response> { Ok(file("review-decisions.csv", "text/csv", review::csv(&a.db(), id)?)) }

// ---- meta-analysis ----

async fn meta_list(State(a): State<App>, Path(id): Path<i64>) -> Out { Ok(Json(meta::list(&a.db(), id)?)) }
#[derive(Deserialize)]
struct NewMeta { name: String, measure: String }
async fn meta_new(State(a): State<App>, Path(id): Path<i64>, Json(n): Json<NewMeta>) -> Out {
    let m = meta::create(&a.db(), id, &n.name, &n.measure)?;
    Ok(Json(json!({"id": m})))
}
async fn meta_get(State(a): State<App>, Path((id, m)): Path<(i64, i64)>) -> Out { Ok(Json(meta::view(&a.db(), id, m)?)) }
async fn meta_save(State(a): State<App>, Path((id, m)): Path<(i64, i64)>, Json(v): Json<meta::Analysis>) -> Out {
    meta::save(&a.db(), id, m, v)?;
    meta_get(State(a), Path((id, m))).await
}
async fn meta_delete(State(a): State<App>, Path((id, m)): Path<(i64, i64)>) -> Out {
    meta::delete(&a.db(), id, m)?;
    Ok(Json(json!({})))
}
/// The plots, shown in the page or with `?save=1` as a file, and the numbers for other programs.
async fn meta_file(State(a): State<App>, Path((id, m, name)): Path<(i64, i64, String)>, Query(q): Q) -> Out<Response> {
    let v = meta::load(&a.db(), id, m)?;
    let s = match name.as_str() {
        "forest.svg" => meta::forest(&v)?,
        "funnel.svg" => meta::funnel(&v)?,
        "data.csv" => return Ok(file("meta-analysis.csv", "text/csv", meta::csv(&v)?)),
        _ => return Err(anyhow!("Unknown file").into()),
    };
    if q.contains_key("save") { return Ok(file(&name.replace(".svg", "-plot.svg"), "image/svg+xml", s)) }
    Ok(([(header::CONTENT_TYPE, "image/svg+xml"), (header::CACHE_CONTROL, "no-store")], s).into_response())
}

// ---- across the library ----

async fn search_all(State(a): State<App>, Query(q): Q) -> Out {
    Ok(Json({ let c = a.db(); library::search(&c, q.get("q").map_or("", |s| s.as_str()), shelf::scope(&c, &q)?.as_deref())? }))
}
async fn compare(State(a): State<App>, Query(q): Q) -> Out {
    let ids = library::ids(q.get("ids").map_or("", |s| s.as_str()))?;
    Ok(Json(library::compare(&a.db(), &ids)?))
}
async fn map(State(a): State<App>, Query(q): Q) -> Out {
    let only = shelf::scope(&a.db(), &q)?;
    Ok(Json(library::map(&a, only.as_deref()).await?))
}

#[derive(Deserialize)]
struct Ask { ids: Vec<i64>, input: String, #[serde(default)] history: Vec<(String, String)> }

/// One question to several papers. Streams like the chat; nothing is stored.
async fn ask(State(a): State<App>, Json(i): Json<Ask>) -> Out<Response> {
    let q = i.input.trim().to_string();
    if q.is_empty() { return Err(anyhow!("Type a question first").into()) }
    let ids = library::ids(&i.ids.iter().map(i64::to_string).collect::<Vec<_>>().join(","))?;
    let all: Vec<db::Paper> = ids.iter().map(|id| db::get(&a.db(), *id)).collect::<anyhow::Result<_>>()?;
    let (papers, skipped): (Vec<db::Paper>, Vec<db::Paper>) = all.into_iter().partition(|p| p.text_chars >= 500);
    if papers.is_empty() { return Err(anyhow!("None of these papers has readable text. Add their PDFs first.").into()) }
    let skipped: Vec<String> = skipped.iter().map(|p| p.work.title.clone()).collect();
    let list: Vec<Value> = papers.iter().enumerate().map(|(n, p)| json!({"tag": library::tag(n), "id": p.id, "title": p.work.title, "year": p.work.year})).collect();

    if !a.settings().ai_ready() {
        let ids: Vec<i64> = papers.iter().map(|p| p.id).collect();
        let hits: Vec<Value> = db::search_in(&a.db(), &ids, &q, 8)?.into_iter().map(|(id, n, t)| {
            let at = papers.iter().position(|p| p.id == id).unwrap_or(0);
            json!({"paper": id, "tag": library::tag(at), "page": n, "text": t})
        }).collect();
        let text = if hits.is_empty() { "No passage in these papers matches those words." } else { "These passages match your question best." };
        return Ok(Json(json!({"text": text, "meta": {"mode": "passages", "passages": hits, "papers": list, "skipped": skipped}})).into_response());
    }

    let (prompt, whole) = library::ask_prompt(&a, &papers, &q, &i.history)?;
    let rx = llm::stream(&a, &prompt).await?;
    Ok(answer(rx, move |text, problem| {
        let list: Vec<Value> = list.into_iter().zip(whole).map(|(mut v, w)| { v["whole"] = json!(w); v }).collect();
        json!({"mode": "ai", "papers": list, "skipped": skipped, "quotes": library::check_quotes(&papers, text), "problem": problem})
    }))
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
    let rx = llm::stream(&a, &prompt).await?;
    Ok(answer(rx, move |text, problem| {
        let meta = json!({"mode": "ai", "whole": whole, "quotes": insight::check_quotes(&p, text), "problem": problem});
        let c = a.db();
        let _ = db::chat_add(&c, id, "user", &q, &json!({}));
        let _ = db::chat_add(&c, id, "assistant", text, &meta);
        meta
    }))
}

// ---- settings ----

/// Keys are never sent back to the page, only whether one is set.
async fn settings(State(a): State<App>) -> Out {
    let s = a.settings.read().unwrap().clone();
    let e = s.effective();
    Ok(Json(json!({
        "provider": e.provider, "model": s.model, "default_claude_model": config::DEFAULT_CLAUDE_MODEL, "openai_base": s.openai_base, "context_chars": s.context_chars,
        "has": {"openalex_key": !e.openalex_key.is_empty(), "s2_key": !e.s2_key.is_empty(), "anthropic_key": !e.anthropic_key.is_empty(), "openai_key": !e.openai_key.is_empty()},
        "bib_file": s.bib_file, "bib_problem": a.bib_problem.lock().unwrap().clone(), "auto_check": !s.no_auto_check, "restore_pending": backup::pending(&a.dir),
        "ai_ready": e.ai_ready(), "ocr_languages": ocr::LANGUAGES, "data_dir": a.dir.display().to_string(),
        "s2_key_refused": !e.s2_key.is_empty() && a.s2_key_refused.load(Ordering::Relaxed),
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
        if let Some(p) = v["bib_file"].as_str() { n.bib_file = p.trim().trim_matches('"').to_string(); if n.bib_file != s.bib_file { cite::check_place(&n.bib_file)?; cite::check_free(&a, &n.bib_file, None)? } }
        if let Some(on) = v["auto_check"].as_bool() { n.no_auto_check = !on }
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
        if n.s2_key != s.s2_key { a.s2_key_refused.store(false, Ordering::Relaxed) }
        *s = n;
    }
    cite::sync(&a);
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
/// `?again=1` also brings back papers that were removed here.
async fn zotero_sync(State(a): State<App>, Query(q): Query<HashMap<String, String>>) -> Out<Response> {
    let again = q.get("again").is_some_and(|v| v == "1");
    let st = a.settings();
    let (group, coll) = (st.zotero_group, st.zotero_collection);
    let items = sources::zotero::items(&a, &group, &coll).await?;
    if a.syncing.swap(true, Ordering::SeqCst) { return Err(anyhow!("A Zotero sync is already running").into()) }
    let (tx, out) = tokio::sync::mpsc::channel::<Result<Event, std::convert::Infallible>>(64);
    tokio::spawn(async move {
        let ev = |k: &str, v: Value| Ok(Event::default().event(k).data(v.to_string()));
        let before = db::all(&a.db()).map(|p| p.len()).unwrap_or(0);
        let (total, mut tagged, mut missing, mut problem) = (items.len(), 0, vec![], None);
        for (i, it) in items.iter().enumerate() {
            // Keeps going if the page is closed; the next visit shows the result.
            let _ = tx.send(ev("item", json!({"n": i + 1, "total": total, "title": it.title}))).await;
            let seen = sources::zotero::seen_key(&group, &it.key);
            let skip = { let c = a.db(); if again { db::zotero_here(&c, &seen).map(|p| p.is_some()) } else { db::zotero_seen(&c, &seen) } };
            if skip.unwrap_or(false) {
                // Tags given in Zotero since the last sync.
                if shelf::tags_from_zotero(&mut a.db(), &seen, &it.tags).unwrap_or(false) { tagged += 1 }
                continue
            }
            match papers::from_zotero(&a, &group, it).await {
                Ok(papers::Brought::Paper(id)) => {
                    let mut c = a.db();
                    let _ = db::zotero_mark(&c, &seen, id).and_then(|_| shelf::tags_from_zotero(&mut c, &seen, &it.tags));
                }
                Ok(papers::Brought::Missing(why)) => missing.push(json!({"title": it.title, "why": why})),
                Err(e) => { problem = Some(e.to_string()); break }
            }
        }
        let added = db::all(&a.db()).map(|p| p.len()).unwrap_or(0).saturating_sub(before);
        a.syncing.store(false, Ordering::SeqCst);
        cite::sync(&a);
        let _ = tx.send(ev("done", json!({"total": total, "added": added, "tagged": tagged, "missing": missing, "problem": problem}))).await;
    });
    let stream = futures_util::stream::unfold(out, |mut r| async move { r.recv().await.map(|x| (x, r)) });
    Ok(Sse::new(stream).into_response())
}

async fn clear_cache(State(a): State<App>) -> Out {
    a.db().execute("DELETE FROM http_cache", [])?;
    Ok(Json(json!({})))
}
