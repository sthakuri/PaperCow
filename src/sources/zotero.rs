//! Zotero: read a collection from the Zotero web library, or from the Zotero
//! app on this computer (Zotero 7's local API answers in the same format).
//! The library is the user's own, or a group's: `group` is "" or a group ID.

use super::s;
use crate::{App, http::Req, ids, pdf};
use anyhow::{Result, anyhow, bail};
use serde::Serialize;
use serde_json::Value;
use std::{collections::HashMap, sync::LazyLock, time::Duration};

#[derive(Serialize, Debug)]
pub struct Collection {
    pub key: String,
    /// With its parents: "Thesis / Related work".
    pub name: String,
    pub items: u64,
}

#[derive(Debug, PartialEq)]
pub struct Item {
    pub key: String,
    pub title: String,
    /// What to look the paper up by, best first: DOI, arXiv ID, link, title.
    pub tries: Vec<String>,
    /// Set when the item is itself a PDF, not a paper with files under it.
    pub standalone_pdf: bool,
    /// The tags the user gave it. Those Zotero added by itself from a web page are left out.
    pub tags: Vec<String>,
}

#[derive(Serialize, Debug)]
pub struct Group { pub id: String, pub name: String }

struct Lib { base: String, key: Option<String>, local: bool }

/// Group IDs are numbers, as in zotero.org/groups/1234567.
pub fn is_group(g: &str) -> bool { g.is_empty() || (g.len() <= 12 && g.bytes().all(|b| b.is_ascii_digit())) }

fn lib(app: &App, group: &str) -> Result<Lib> {
    if !is_group(group) { bail!("A Zotero group ID is a number") }
    let st = app.settings();
    let (root, user, key, local) = match st.zotero_mode.as_str() {
        "local" => (app.eps.zotero_local.clone(), "0".to_string(), None, true),
        "web" => {
            if st.zotero_user.is_empty() || st.zotero_key.is_empty() { bail!("Add your Zotero user ID and API key in Settings") }
            (app.eps.zotero.clone(), st.zotero_user, Some(st.zotero_key), false)
        }
        _ => bail!("Connect Zotero in Settings first"),
    };
    let base = if group.is_empty() { format!("{root}/users/{user}") } else { format!("{root}/groups/{group}") };
    Ok(Lib { base, key, local })
}

/// What a synced item is remembered by. Item keys are only unique within one library.
pub fn seen_key(group: &str, key: &str) -> String {
    if group.is_empty() { key.to_string() } else { format!("groups/{group}/{key}") }
}

/// Collection and item keys are eight letters and digits.
pub fn is_key(k: &str) -> bool { k.len() == 8 && k.bytes().all(|b| b.is_ascii_alphanumeric()) }

async fn get(app: &App, l: &Lib, path_and_query: &str) -> Result<Value> {
    let r = app.http.json(Req {
        service: "Zotero",
        url: format!("{}{path_and_query}&v=3", l.base),
        header: l.key.clone().map(|k| ("Zotero-API-Key", k)),
        ttl: 0, // always fresh: the point is to see what changed
        gap: Duration::from_millis(50),
    }).await;
    match r {
        Ok(Some(v)) => Ok(v),
        Ok(None) if l.base.contains("/groups/") => bail!("Zotero has no such group, or you are not a member of it. Check the group ID, or link the collection again."),
        Ok(None) => bail!("Zotero has no such library or collection. Check the user ID in Settings, or link the collection again."),
        Err(e) if l.local && e.to_string().contains("Could not reach") => {
            bail!("The Zotero app is not answering. Open Zotero 7 and turn on “Allow other applications on this computer to communicate with Zotero” in its Settings, under Advanced.")
        }
        Err(e) => Err(e),
    }
}

/// Every page of a list, up to 5,000 entries.
async fn all(app: &App, l: &Lib, path: &str) -> Result<Vec<Value>> {
    let mut out = vec![];
    loop {
        let v = get(app, l, &format!("{path}?limit=100&start={}", out.len())).await?;
        let page = v.as_array().cloned().unwrap_or_default();
        let n = page.len();
        out.extend(page);
        if n < 100 || out.len() >= 5000 { return Ok(out) }
    }
}

/// The groups the user belongs to.
pub async fn groups(app: &App) -> Result<Vec<Group>> {
    let l = lib(app, "")?;
    let mut out: Vec<Group> = all(app, &l, "/groups").await?.iter().filter_map(|g| {
        let id = g["id"].as_u64().or_else(|| g.pointer("/data/id")?.as_u64())?.to_string();
        Some(Group { id, name: s(g, "/data/name") })
    }).collect();
    out.sort_by_key(|g| g.name.to_lowercase());
    Ok(out)
}

pub async fn collections(app: &App, group: &str) -> Result<Vec<Collection>> {
    let l = lib(app, group)?;
    let raw = all(app, &l, "/collections").await?;
    let up: HashMap<String, (String, String)> = raw.iter()
        .map(|c| (s(c, "/key"), (s(c, "/data/name"), s(c, "/data/parentCollection")))).collect();
    let mut out: Vec<Collection> = raw.iter().map(|c| {
        let mut name = s(c, "/data/name");
        let mut at = s(c, "/data/parentCollection");
        for _ in 0..20 {
            let Some((n, p)) = up.get(&at) else { break };
            name = format!("{n} / {name}");
            at = p.clone();
        }
        Collection { key: s(c, "/key"), name, items: c.pointer("/meta/numItems").and_then(Value::as_u64).unwrap_or(0) }
    }).collect();
    out.sort_by_key(|c| c.name.to_lowercase());
    Ok(out)
}

pub async fn items(app: &App, group: &str, collection: &str) -> Result<Vec<Item>> {
    if !is_key(collection) { bail!("Link a Zotero collection first") }
    let l = lib(app, group)?;
    Ok(all(app, &l, &format!("/collections/{collection}/items/top")).await?.iter().filter_map(item).collect())
}

static EXTRA_DOI: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"(?im)^\s*doi:\s*(\S+)").unwrap());

fn item(v: &Value) -> Option<Item> {
    let d = &v["data"];
    let (key, title) = (s(v, "/key"), s(d, "/title"));
    let tags: Vec<String> = d["tags"].as_array().into_iter().flatten().filter(|t| t["type"].as_u64() != Some(1)).map(|t| s(t, "/tag")).collect();
    match s(d, "/itemType").as_str() {
        "note" | "annotation" => return None,
        "attachment" => {
            return (s(d, "/contentType") == "application/pdf").then(|| Item { key, title, tries: vec![], standalone_pdf: true, tags });
        }
        _ => {}
    }
    let extra = s(d, "/extra");
    let mut tries = vec![];
    let doi = ids::find_doi(&s(d, "/DOI")).or_else(|| EXTRA_DOI.captures(&extra).and_then(|c| ids::find_doi(&c[1])));
    if let Some(x) = doi { tries.push(x) }
    let url = s(d, "/url");
    let arxiv = ids::find_arxiv_stamp(&s(d, "/archiveID")).or_else(|| ids::find_arxiv_stamp(&extra)).or_else(|| ids::arxiv_from_url(&url));
    if let Some(a) = arxiv { tries.push(a) }
    if url.starts_with("http") && !url.contains("arxiv.org") { tries.push(url) }
    if title.trim().len() >= 4 { tries.push(title.trim().to_string()) }
    Some(Item { key, title, tries, standalone_pdf: false, tags })
}

/// Zotero's web storage answers a file request with a redirect to a signed
/// link; follow it by hand so the API key is not sent along to that host.
static NO_REDIRECT: LazyLock<reqwest::Client> = LazyLock::new(|| {
    reqwest::Client::builder().redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(10)).build().expect("HTTP client")
});

/// The item's PDF as saved in Zotero, with its file name, if it has one.
pub async fn pdf_of(app: &App, group: &str, it: &Item) -> Option<(Vec<u8>, String)> {
    let l = lib(app, group).ok()?;
    let files: Vec<(String, String)> = if it.standalone_pdf {
        vec![(it.key.clone(), it.title.clone())]
    } else {
        get(app, &l, &format!("/items/{}/children?limit=50", it.key)).await.ok()?.as_array()?.iter()
            .filter(|c| s(c, "/data/contentType") == "application/pdf" && s(c, "/data/linkMode") != "linked_url")
            .map(|c| (s(c, "/key"), s(c, "/data/filename"))).collect()
    };
    for (key, name) in files {
        if let Ok(b) = download(app, &l, &key).await { return Some((b, name)) }
    }
    None
}

async fn download(app: &App, l: &Lib, key: &str) -> Result<Vec<u8>> {
    let mut q = NO_REDIRECT.get(format!("{}/items/{key}/file", l.base)).timeout(Duration::from_secs(90));
    if let Some(k) = &l.key { q = q.header("Zotero-API-Key", k) }
    let r = q.send().await.map_err(|_| anyhow!("could not reach Zotero"))?;
    let status = r.status();
    let target = if status.is_redirection() {
        r.headers().get("location").and_then(|v| v.to_str().ok()).unwrap_or("").to_string()
    } else if status.is_success() {
        let b = r.bytes().await?.to_vec();
        if pdf::is_pdf(&b) { return Ok(b) }
        String::from_utf8_lossy(&b).trim().to_string()
    } else {
        bail!("Zotero answered {status}")
    };
    if target.starts_with("file:") {
        // Only the Zotero app on this computer points at files on disk.
        if !l.local { bail!("not a file Zotero can send") }
        let path = url::Url::parse(&target).ok().and_then(|u| u.to_file_path().ok()).ok_or_else(|| anyhow!("bad file link"))?;
        if tokio::fs::metadata(&path).await?.len() > pdf::MAX_PDF as u64 { bail!("the file is larger than 100 MB") }
        let b = tokio::fs::read(&path).await?;
        if !pdf::is_pdf(&b) { bail!("the attachment is not a PDF") }
        return Ok(b);
    }
    if target.starts_with("http") { return app.http.pdf(&target).await }
    bail!("Zotero sent no file")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_what_to_look_up() {
        let i = item(&json!({"key": "AAAA1111", "data": {"itemType": "journalArticle", "title": "A Paper", "DOI": "https://doi.org/10.1234/X.", "url": "https://example.org/a", "extra": "", "tags": [{"tag": "sleep"}, {"tag": "Automatic", "type": 1}, {"tag": "mice", "type": 0}]}})).unwrap();
        assert_eq!(i.tags, ["sleep", "mice"]);
        assert_eq!(i.tries, ["10.1234/x", "https://example.org/a", "A Paper"]);
        let i = item(&json!({"key": "B", "data": {"itemType": "preprint", "title": "Attention", "archiveID": "arXiv:1706.03762", "url": "https://arxiv.org/abs/1706.03762v5"}})).unwrap();
        assert_eq!(i.tries, ["1706.03762", "Attention"]);
        let i = item(&json!({"key": "C", "data": {"itemType": "book", "title": "Book", "extra": "Note: x\nDOI: 10.2345/abc"}})).unwrap();
        assert_eq!(i.tries, ["10.2345/abc", "Book"]);
        assert!(item(&json!({"key": "D", "data": {"itemType": "note"}})).is_none());
        assert!(item(&json!({"key": "E", "data": {"itemType": "attachment", "contentType": "text/html"}})).is_none());
        assert!(item(&json!({"key": "F", "data": {"itemType": "attachment", "contentType": "application/pdf", "title": "x.pdf"}})).unwrap().standalone_pdf);
    }

    #[test]
    fn keys_are_checked() {
        assert!(is_key("ABCD1234"));
        assert!(!is_key("ABCD123/") && !is_key("ABC"));
        assert!(is_group("") && is_group("1234567"));
        assert!(!is_group("12/../x") && !is_group("abc"));
        assert_eq!(seen_key("", "ABCD1234"), "ABCD1234");
        assert_eq!(seen_key("99", "ABCD1234"), "groups/99/ABCD1234");
    }
}
