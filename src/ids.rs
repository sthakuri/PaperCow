//! Works out what the user typed: DOI, arXiv ID, link, or title.

use regex::Regex;
use std::sync::LazyLock;

#[derive(Debug, Clone, PartialEq)]
pub enum Ident {
    Doi(String),
    Arxiv(String),
    OpenAlex(String),
    S2(String),
    Pmid(String),
    Url(String),
    Title(String),
}

static DOI: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?i)\b10\.\d{4,9}/[^\s"<>?#]+"#).unwrap());
static ARXIV: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:arxiv:\s*)?((?:\d{4}\.\d{4,5}|[a-z][a-z-]+(?:\.[a-z]{2})?/\d{7}))(?:v\d+)?(?:\.pdf)?$").unwrap()
});
static ARXIV_STAMP: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)arxiv:\s*(\d{4}\.\d{4,5}|[a-z-]+(?:\.[a-z]{2})?/\d{7})(?:v\d+)?").unwrap());
static HEX40: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^[0-9a-f]{40}$").unwrap());

/// Trim punctuation that text around a DOI tends to leave stuck to it.
pub fn clean_doi(raw: &str) -> String {
    let mut d = raw.trim().to_lowercase();
    for p in ["https://doi.org/", "http://doi.org/", "https://dx.doi.org/", "http://dx.doi.org/", "doi:"] {
        if let Some(r) = d.strip_prefix(p) { d = r.trim().to_string() }
    }
    loop {
        let before = d.len();
        d = d.trim_end_matches(['.', ',', ';', ':', '\'', '"', ']', '}']).to_string();
        if d.ends_with(')') && d.matches('(').count() < d.matches(')').count() { d.pop(); }
        if let Some(r) = d.strip_suffix(".pdf") { d = r.to_string() }
        if d.len() == before { return d }
    }
}

pub fn find_doi(text: &str) -> Option<String> {
    DOI.find(text).map(|m| clean_doi(m.as_str()))
}

pub fn find_arxiv_stamp(text: &str) -> Option<String> {
    ARXIV_STAMP.captures(text).map(|c| c[1].to_lowercase())
}

/// arXiv DOIs look like 10.48550/arXiv.2301.12345.
pub fn arxiv_from_doi(doi: &str) -> Option<String> {
    doi.to_lowercase().strip_prefix("10.48550/arxiv.").map(str::to_string)
}

pub fn arxiv_from_url(u: &str) -> Option<String> {
    let u = url::Url::parse(u).ok()?;
    let host = u.host_str()?;
    if host != "arxiv.org" && !host.ends_with(".arxiv.org") { return None }
    let path = u.path().trim_start_matches('/');
    let (kind, rest) = path.split_once('/')?;
    if !matches!(kind, "abs" | "pdf" | "html") { return None }
    ARXIV.captures(rest.trim_end_matches('/')).map(|c| c[1].to_lowercase())
}

pub fn parse(input: &str) -> Ident {
    let s = input.trim();
    if s.starts_with("http://") || s.starts_with("https://") {
        return parse_url(s);
    }
    let low = s.to_lowercase();
    if low.starts_with("10.") || low.starts_with("doi:") {
        if let Some(d) = find_doi(s) { return from_doi(d) }
    }
    if let Some(c) = ARXIV.captures(s) { return Ident::Arxiv(c[1].to_lowercase()) }
    if HEX40.is_match(s) { return Ident::S2(low) }
    if let Some(r) = low.strip_prefix("pmid:") { return Ident::Pmid(r.trim().into()) }
    if low.len() > 4 && low.starts_with('w') && low[1..].bytes().all(|b| b.is_ascii_digit()) {
        return Ident::OpenAlex(s.to_uppercase());
    }
    // "arxiv.org/abs/..." or "doi.org/..." pasted without the scheme
    if !s.contains(' ') && s.contains('/') && s.split('/').next().is_some_and(|h| h.contains('.')) {
        return parse_url(&format!("https://{s}"));
    }
    Ident::Title(s.to_string())
}

fn from_doi(d: String) -> Ident {
    match arxiv_from_doi(&d) { Some(a) => Ident::Arxiv(a), None => Ident::Doi(d) }
}

fn parse_url(s: &str) -> Ident {
    if let Some(a) = arxiv_from_url(s) { return Ident::Arxiv(a) }
    let decoded = urlencoding::decode(s).map(|c| c.into_owned()).unwrap_or_else(|_| s.into());
    if let Some(d) = find_doi(&decoded) {
        return from_doi(d);
    }
    if let Ok(u) = url::Url::parse(s) {
        let host = u.host_str().unwrap_or("");
        let last = u.path().trim_end_matches('/').rsplit('/').next().unwrap_or("");
        if host.ends_with("semanticscholar.org") && HEX40.is_match(last) {
            return Ident::S2(last.to_lowercase());
        }
        if host.ends_with("openalex.org") && last.to_lowercase().starts_with('w') {
            return Ident::OpenAlex(last.to_uppercase());
        }
        if host == "pubmed.ncbi.nlm.nih.gov" && last.bytes().all(|b| b.is_ascii_digit()) && !last.is_empty() {
            return Ident::Pmid(last.into());
        }
    }
    Ident::Url(s.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recognises_identifiers() {
        let d = |s: &str| Ident::Doi(s.into());
        let a = |s: &str| Ident::Arxiv(s.into());
        for (i, want) in [
            ("10.1145/3485498", d("10.1145/3485498")),
            ("doi: 10.1145/3485498.", d("10.1145/3485498")),
            ("https://dl.acm.org/doi/pdf/10.1145/3485498", d("10.1145/3485498")),
            ("https://doi.org/10.1016/S0140-6736(05)67637-8", d("10.1016/s0140-6736(05)67637-8")),
            ("doi.org/10.1145/3485498", d("10.1145/3485498")),
            ("arXiv:1706.03762v7", a("1706.03762")),
            ("1706.03762", a("1706.03762")),
            ("https://arxiv.org/pdf/1706.03762v2.pdf", a("1706.03762")),
            ("https://arxiv.org/abs/hep-th/9901001", a("hep-th/9901001")),
            ("10.48550/arXiv.2301.00001", a("2301.00001")),
            ("W3205049031", Ident::OpenAlex("W3205049031".into())),
            ("pmid: 123", Ident::Pmid("123".into())),
            ("https://openreview.net/forum?id=abc", Ident::Url("https://openreview.net/forum?id=abc".into())),
            ("Translating C to safer Rust", Ident::Title("Translating C to safer Rust".into())),
            ("TCP/IP and Rust", Ident::Title("TCP/IP and Rust".into())),
        ] {
            assert_eq!(parse(i), want, "{i}");
        }
    }
}
