//! Code and data availability: what the paper says about sharing them, the
//! links it gives, and whether those links still lead to something.

use crate::{App, db::Paper, http::{self, DAY}, sources::path_id, textscan};
use regex::Regex;
use serde::Serialize;
use serde_json::{Value, json};
use std::sync::LazyLock;

static HEAD: LazyLock<Regex> = LazyLock::new(|| Regex::new(
    r"(?i)\b(?:(?:data|code|software|artifacts?|materials?)(?:,? (?:and|&) (?:data|code|software|materials?))? availability|availability of (?:data|code|materials)|reproducibility|replication package|open science)\b").unwrap());
static SAYS: LazyLock<Regex> = LazyLock::new(|| Regex::new(
    r"(?i)\b(?:code|data(?: ?sets?)?|artifacts?|materials|scripts|source code|implementation|replication package|software)\b[^.]{0,80}?\b(?:(?:is|are|will be|has been|have been) (?:made )?(?:publicly |freely |openly )?(?:available|released|deposited|shared|published|accessible)|can be (?:found|obtained|downloaded|accessed)|available (?:at|from|on|online|upon|via))\b").unwrap());
static ON_REQUEST: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b(?:up)?on (?:reasonable )?request\b|\bfrom the (?:corresponding )?authors?\b|\bcontact the authors?\b").unwrap());
static RESTRICTED: LazyLock<Regex> = LazyLock::new(|| Regex::new(
    r"(?i)\b(?:not (?:be )?(?:publicly )?(?:available|shared|released)|cannot be (?:shared|made (?:publicly )?available|released)|proprietary|confidential(?:ity)?|privacy reasons)\b").unwrap());
static CODE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b(?:code|software|implementation|scripts?|tool|artifacts?|replication package)\b").unwrap());
static DATA: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bdata(?: ?sets?)?\b|\bmaterials\b|\bcorpus\b|\bbenchmarks?\b").unwrap());
static LINK: LazyLock<Regex> = LazyLock::new(|| Regex::new(
    r#"(?i)(?:https?://)?(?:www\.)?(?:github\.com|gitlab\.com|bitbucket\.org|zenodo\.org|figshare\.com|osf\.io|huggingface\.co|datadryad\.org|codeocean\.com|kaggle\.com|archive\.softwareheritage\.org|dataverse\.[a-z.]+|anonymous\.4open\.science|(?:dx\.)?doi\.org/10\.(?:5281/zenodo\.\d+|6084/m9\.figshare\.[\d.]+|5061/dryad\.\w+|17605/osf\.io/\w+))(?:/[^\s)\]>"'’”,;]*)?|\b10\.5281/zenodo\.\d+"#).unwrap());

#[derive(Debug, Serialize, PartialEq)]
pub struct Statement {
    pub text: String,
    pub page: usize,
    pub code: bool,
    pub data: bool,
    /// "Available on request", which in practice often means not available.
    pub on_request: bool,
    /// Says the code or data can't be shared.
    pub restricted: bool,
}

#[derive(Debug, Serialize, PartialEq, Clone)]
pub struct Link {
    pub url: String,
    pub page: usize,
    pub kind: String,
    /// "ok", "empty", "gone", "closed" or "unchecked".
    pub status: String,
    pub detail: String,
}

/// What the text says about availability, and the links it gives.
pub fn find(pages: &[String]) -> (Vec<Statement>, Vec<Link>) {
    let mut said: Vec<Statement> = vec![];
    for s in textscan::sentences(pages) {
        let h = s.heading.to_lowercase();
        if h.contains("related") { continue }
        let under = HEAD.is_match(&s.heading);
        if !(under || SAYS.is_match(&s.text) || (ON_REQUEST.is_match(&s.text) && (CODE.is_match(&s.text) || DATA.is_match(&s.text)))) { continue }
        if said.iter().any(|x| x.text == s.text) { continue }
        said.push(Statement {
            code: CODE.is_match(&s.text), data: DATA.is_match(&s.text),
            on_request: ON_REQUEST.is_match(&s.text), restricted: RESTRICTED.is_match(&s.text),
            text: s.text, page: s.page,
        });
        if said.len() >= 8 { break }
    }
    let mut links: Vec<Link> = vec![];
    for (i, page) in textscan::body(pages).iter().enumerate() {
        for m in LINK.find_iter(&join_broken_links(page)) {
            let mut u = m.as_str().trim_end_matches(['.', ':', '!', '?']).to_string();
            if u.starts_with("10.") { u = format!("doi.org/{u}") }
            if !u.to_lowercase().starts_with("http") { u = format!("https://{u}") }
            let k = target(&u);
            if links.iter().any(|l| same(&target(&l.url), &k)) { continue }
            links.push(Link { kind: k.label(), url: u, page: i + 1, status: "unchecked".into(), detail: String::new() });
        }
    }
    links.truncate(15);
    (said, links)
}

/// PDFs break long links across lines: "github.com/lab/" + "tool". Join them back.
fn join_broken_links(page: &str) -> String {
    let mut out = String::new();
    for line in page.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let last = out.rsplit(char::is_whitespace).next().unwrap_or("");
        let broken = LINK.find(last).is_some_and(|m| m.end() == last.len()) && last.ends_with(['/', '-', '_', '.', '=']);
        let more = line.split_whitespace().next().unwrap_or("");
        if broken && more.chars().next().is_some_and(|c| c.is_ascii_alphanumeric()) && !more.contains("://") { out += line }
        else { if !out.is_empty() { out.push('\n') } out += line }
    }
    out
}

#[derive(Debug, PartialEq)]
enum Target {
    GitHub(String),
    GitLab(String),
    Zenodo(String),
    /// ("models" | "datasets" | "spaces", id)
    Hf(&'static str, String),
    Osf(String),
    Page(String),
}

impl Target {
    fn label(&self) -> String {
        match self {
            Target::GitHub(_) => "GitHub repository".into(),
            Target::GitLab(_) => "GitLab project".into(),
            Target::Zenodo(_) => "Zenodo record".into(),
            Target::Hf(k, _) => format!("Hugging Face {}", k.trim_end_matches('s')),
            Target::Osf(_) => "OSF project".into(),
            Target::Page(u) => match http::host(u).trim_start_matches("www.") {
                "figshare.com" => "Figshare item".into(),
                "datadryad.org" => "Dryad dataset".into(),
                "kaggle.com" => "Kaggle page".into(),
                "codeocean.com" => "Code Ocean capsule".into(),
                "bitbucket.org" => "Bitbucket repository".into(),
                "anonymous.4open.science" => "Anonymous review copy".into(),
                "doi.org" | "dx.doi.org" => "Dataset DOI".into(),
                h => format!("Page on {h}"),
            },
        }
    }
}

fn same(a: &Target, b: &Target) -> bool {
    match (a, b) {
        (Target::Page(x), Target::Page(y)) => x.trim_end_matches('/').eq_ignore_ascii_case(y.trim_end_matches('/')),
        _ => format!("{a:?}").to_lowercase() == format!("{b:?}").to_lowercase(),
    }
}

fn target(u: &str) -> Target {
    let parsed = url::Url::parse(u).ok();
    let host = parsed.as_ref().and_then(|p| p.host_str()).unwrap_or("").trim_start_matches("www.").to_lowercase();
    let segs: Vec<String> = parsed.as_ref().and_then(|p| p.path_segments()).map(|s| s.filter(|x| !x.is_empty()).map(String::from).collect()).unwrap_or_default();
    let two = || (segs.len() >= 2).then(|| format!("{}/{}", segs[0], segs[1].trim_end_matches(".git")));
    static ZEN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)zenodo\.(\d+)$|zenodo\.org/records?/(\d+)").unwrap());
    let zen = ZEN.captures(u).and_then(|c| c.get(1).or(c.get(2))).map(|m| m.as_str().to_string());
    match host.as_str() {
        "github.com" if !matches!(segs.first().map(String::as_str), Some("orgs" | "sponsors" | "features" | "topics")) => match two() { Some(r) => Target::GitHub(r), None => Target::Page(u.into()) },
        "gitlab.com" => {
            let path: Vec<&str> = segs.iter().map(String::as_str).take_while(|s| *s != "-").collect();
            if path.len() >= 2 { Target::GitLab(path.join("/").trim_end_matches(".git").to_string()) } else { Target::Page(u.into()) }
        }
        "huggingface.co" => match segs.first().map(String::as_str) {
            Some(k @ ("datasets" | "spaces")) if segs.len() >= 3 => Target::Hf(if k == "datasets" { "datasets" } else { "spaces" }, format!("{}/{}", segs[1], segs[2])),
            Some(_) if segs.len() >= 2 && !matches!(segs[0].as_str(), "docs" | "blog" | "papers" | "datasets" | "spaces") => Target::Hf("models", two().unwrap()),
            _ => Target::Page(u.into()),
        },
        "osf.io" if segs.len() == 1 && segs[0].len() == 5 && segs[0].bytes().all(|b| b.is_ascii_alphanumeric()) => Target::Osf(segs[0].to_lowercase()),
        _ if zen.is_some() => Target::Zenodo(zen.unwrap()),
        _ => Target::Page(u.into()),
    }
}

/// Find the statements and links, then visit each link.
pub async fn check(app: &App, p: &Paper) -> Value {
    let (said, links) = find(&p.pages);
    let links: Vec<Link> = futures_util::future::join_all(links.into_iter().map(|l| visit(app, l))).await;
    json!({"statements": said, "links": links, "has_text": p.text_chars > 2000})
}

/// Never fails: a link that can't be checked says so.
async fn visit(app: &App, mut l: Link) -> Link {
    let e = &app.eps;
    let (service, api, keep) = match target(&l.url) {
        Target::GitHub(r) => ("GitHub", format!("{}/repos/{}", e.github, path_id(&r)), true),
        Target::GitLab(r) => ("GitLab", format!("{}/api/v4/projects/{}", e.gitlab, urlencoding::encode(&r)), true),
        Target::Zenodo(id) => ("Zenodo", format!("{}/api/records/{id}", e.zenodo), true),
        Target::Hf(k, id) => ("Hugging Face", format!("{}/api/{k}/{}", e.huggingface, path_id(&id)), true),
        Target::Osf(id) => ("OSF", format!("{}/v2/nodes/{id}/", e.osf), true),
        Target::Page(u) => {
            if let Err(x) = http::check_public(&u) { l.detail = cap(x.to_string()); return l }
            ("links", u, false)
        }
    };
    let (st, body) = match app.http.look(service, &api, DAY, keep).await {
        Ok(x) => x,
        Err(x) => { l.detail = x.to_string(); return l }
    };
    // OSF gives files the same short addresses as projects.
    if let (Target::Osf(id), 404) = (target(&l.url), st)
        && let Ok((200, _)) = app.http.look("OSF", &format!("{}/v2/files/{id}/", e.osf), DAY, false).await {
        (l.kind, l.status, l.detail) = ("OSF file".into(), "ok".into(), "Public file".into());
        return l;
    }
    let v: Value = serde_json::from_str(&body).unwrap_or_default();
    let (status, detail) = verdict(&l.kind, st, &v);
    (l.status, l.detail) = (status.into(), detail);
    l
}

fn verdict(kind: &str, st: u16, v: &Value) -> (&'static str, String) {
    match st {
        404 | 410 => return ("gone", if st == 410 { "Removed".into() } else { "Not found. It may have been deleted, renamed or made private.".into() }),
        401 => return ("closed", "Needs a login, so it is not public".into()),
        403 | 429 if kind == "GitHub repository" => return ("unchecked", "GitHub's hourly allowance for checks ran out. Try again later.".into()),
        403 => return ("unchecked", "The site would not let PaperCow look. Open the link to check.".into()),
        200..=299 => {}
        _ => return ("unchecked", format!("The site answered {st}")),
    }
    let date = |k: &str| v[k].as_str().map(|d| d.chars().take(10).collect::<String>()).unwrap_or_default();
    match kind {
        "GitHub repository" => {
            if v["size"].as_u64() == Some(0) { return ("empty", "The repository exists but holds no files".into()) }
            let mut d = vec![];
            if v["archived"] == true { d.push("archived (read-only)".to_string()) }
            if let Some(s) = v["stargazers_count"].as_u64() { d.push(format!("{s} star{}", if s == 1 { "" } else { "s" })) }
            let p = date("pushed_at");
            if !p.is_empty() { d.push(format!("last changed {p}")) }
            ("ok", cap(d.join(", ")))
        }
        "GitLab project" => {
            if v["empty_repo"] == true { return ("empty", "The project exists but holds no files".into()) }
            let a = date("last_activity_at");
            ("ok", if a.is_empty() { "Public project".into() } else { format!("Public project, last active {a}") })
        }
        "Zenodo record" => {
            let access = v.pointer("/metadata/access_right").and_then(Value::as_str).unwrap_or("open");
            if access != "open" { return ("closed", format!("Access is {access}")) }
            let files = v["files"].as_array().map_or(0, Vec::len);
            if files == 0 && v["files"].is_array() { return ("empty", "The record has no files".into()) }
            let t = v.pointer("/metadata/title").and_then(Value::as_str).unwrap_or("");
            ("ok", [format!("{files} file{}", if files == 1 { "" } else { "s" }), t.to_string()].into_iter().filter(|x| !x.is_empty() && x != "0 files").collect::<Vec<_>>().join(": "))
        }
        k if k.starts_with("Hugging Face") => {
            let files = v["siblings"].as_array().map_or(0, Vec::len);
            if v["siblings"].is_array() && files == 0 { return ("empty", "No files".into()) }
            let gated = v["gated"].as_str().is_some() || v["gated"] == true;
            ("ok", if gated { "Public, but you must accept terms to download".into() } else { "Public".into() })
        }
        "OSF project" => ("ok", v.pointer("/data/attributes/title").and_then(Value::as_str).map_or("Public project".into(), |t| format!("Public project: {t}"))),
        _ => ("ok", "The page opens".into()),
    }
}

fn cap(s: String) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn finds_statements_and_mended_links() {
        let pages = vec!["Intro\nOur code is open source and available at https://github.com/example/\ntracer for anyone.\n".to_string(),
            "Data Availability\nThe survey data are available from the corresponding author upon reasonable request.\nSee also doi.org/10.5281/zenodo.123456 and\nhttps://huggingface.co/datasets/lab/set and osf.io/abcde.\nReferences\n[1] A. Smith. https://github.com/other/thing.\n".to_string()];
        let (said, links) = find(&pages);
        assert!(said.len() >= 2, "{said:?}");
        assert!(said[0].code && !said[0].on_request);
        assert!(said[1].data && said[1].on_request && said[1].page == 2);
        let got: Vec<(&str, &str)> = links.iter().map(|l| (l.url.as_str(), l.kind.as_str())).collect();
        assert_eq!(got, [("https://github.com/example/tracer", "GitHub repository"), ("https://doi.org/10.5281/zenodo.123456", "Zenodo record"),
            ("https://huggingface.co/datasets/lab/set", "Hugging Face dataset"), ("https://osf.io/abcde", "OSF project")], "links in the reference list are not the paper's own");
    }
    #[test]
    fn reads_link_targets() {
        assert_eq!(target("https://github.com/a/b.git/tree/main"), Target::GitHub("a/b".into()));
        assert_eq!(target("https://github.com/a"), Target::Page("https://github.com/a".into()));
        assert_eq!(target("https://gitlab.com/g/sub/p/-/tree/x"), Target::GitLab("g/sub/p".into()));
        assert_eq!(target("https://zenodo.org/records/42"), Target::Zenodo("42".into()));
        assert_eq!(target("https://huggingface.co/bert-base/uncased"), Target::Hf("models", "bert-base/uncased".into()));
        assert!(same(&target("https://github.com/A/B"), &target("https://github.com/a/b/issues")));
    }
    #[test]
    fn judges_answers() {
        let k = "GitHub repository";
        assert_eq!(verdict(k, 200, &json!({"size": 0})).0, "empty");
        assert_eq!(verdict(k, 200, &json!({"size": 10, "stargazers_count": 3, "archived": true, "pushed_at": "2024-01-02T00:00:00Z"})),
            ("ok", "Archived (read-only), 3 stars, last changed 2024-01-02".to_string()));
        assert_eq!(verdict(k, 404, &Value::Null).0, "gone");
        assert_eq!(verdict(k, 403, &Value::Null).0, "unchecked");
        assert_eq!(verdict("Zenodo record", 200, &json!({"files": [], "metadata": {"access_right": "open"}})).0, "empty");
        assert_eq!(verdict("Zenodo record", 200, &json!({"metadata": {"access_right": "restricted"}})).0, "closed");
    }
}
