//! HTTP client with an on-disk cache, per-host pacing and retries.
//! Keys travel in headers, so they never end up in cached URLs.

use anyhow::{Result, anyhow, bail};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::Value;
use std::{collections::HashMap, sync::{Arc, Mutex}, time::{Duration, SystemTime, UNIX_EPOCH}};
use tokio::{sync::Mutex as AsyncMutex, time::Instant};

pub const HOUR: u64 = 3600;
pub const DAY: u64 = 24 * HOUR;

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

#[derive(Clone)]
pub struct Http {
    pub client: reqwest::Client,
    db: Arc<Mutex<Connection>>,
    pace: Arc<Mutex<HashMap<String, Arc<AsyncMutex<Option<Instant>>>>>>,
}

#[derive(Default, Clone)]
pub struct Req<'a> {
    pub service: &'a str,
    pub url: String,
    pub header: Option<(&'a str, String)>,
    pub ttl: u64,
    pub gap: Duration,
}

impl Http {
    pub fn new(db: Arc<Mutex<Connection>>) -> Result<Self> {
        let client = reqwest::Client::builder()
            .user_agent(concat!("papercow/", env!("CARGO_PKG_VERSION"), " (local research reader; +https://papercow.org)"))
            .connect_timeout(Duration::from_secs(10))
            .build()?;
        Ok(Self { client, db, pace: Default::default() })
    }

    /// GET text. `Ok(None)` means the service has no such record (404).
    pub async fn text(&self, r: Req<'_>) -> Result<Option<String>> {
        {
            let db = self.db.lock().unwrap();
            let hit: Option<Option<String>> = db.query_row(
                "SELECT body FROM http_cache WHERE url=?1 AND fetched_at>?2",
                params![r.url, now() - r.ttl as i64],
                |x| x.get(0),
            ).optional()?;
            if let Some(b) = hit { return Ok(b) }
        }
        let gate = self.pace.lock().unwrap().entry(r.service.to_string()).or_default().clone();
        let mut last_err = String::new();
        for attempt in 0..4u32 {
            {
                // Hold the gate while waiting so callers queue up in order.
                let mut last = gate.lock().await;
                if let Some(t) = *last { tokio::time::sleep_until(t + r.gap).await }
                *last = Some(Instant::now());
            }
            let mut q = self.client.get(&r.url).timeout(Duration::from_secs(30));
            if let Some((k, v)) = &r.header { q = q.header(*k, v) }
            let resp = match q.send().await {
                Ok(x) => x,
                Err(e) => {
                    last_err = if e.is_timeout() { format!("{} did not answer in time", r.service) }
                        else { format!("Could not reach {}", r.service) };
                    tokio::time::sleep(Duration::from_millis(400 << attempt)).await;
                    continue;
                }
            };
            let status = resp.status();
            if status == 404 {
                self.store(&r.url, None)?;
                return Ok(None);
            }
            if status.is_success() {
                let body = resp.text().await?;
                self.store(&r.url, Some(&body))?;
                return Ok(Some(body));
            }
            let wait = resp.headers().get("retry-after").and_then(|v| v.to_str().ok()).and_then(|v| v.parse::<u64>().ok());
            let body = resp.text().await.unwrap_or_default();
            if status == 429 {
                if body.contains("daily_budget") {
                    bail!("Today's free OpenAlex allowance is used up. Add a free OpenAlex key in Settings for ten times more, or wait until midnight UTC.");
                }
                last_err = format!("{} is limiting requests right now. A free key in Settings makes this rarer.", r.service);
                if wait.is_some_and(|w| w > 10) { break }
                tokio::time::sleep(Duration::from_secs(wait.unwrap_or(1 << attempt))).await;
            } else if status.is_server_error() {
                last_err = format!("{} had a server error ({status})", r.service);
                tokio::time::sleep(Duration::from_millis(500 << attempt)).await;
            } else if status == 401 || status == 403 {
                bail!("{} refused the request ({status}). Check the key in Settings.", r.service);
            } else {
                bail!("{} rejected the request ({status})", r.service);
            }
        }
        Err(anyhow!(last_err))
    }

    pub async fn json(&self, r: Req<'_>) -> Result<Option<Value>> {
        let (service, url) = (r.service.to_string(), r.url.clone());
        let Some(t) = self.text(r).await? else { return Ok(None) };
        match serde_json::from_str(&t) {
            Ok(v) => Ok(Some(v)),
            Err(_) => {
                self.db.lock().unwrap().execute("DELETE FROM http_cache WHERE url=?1", [url])?;
                bail!("{service} sent something that is not JSON")
            }
        }
    }

    /// GET for checking that a link leads somewhere: every status is an answer,
    /// not an error. Returns (status, body); the body only when `keep_body` and
    /// the request succeeded. Cached, except for answers that may change soon.
    pub async fn look(&self, service: &str, url: &str, ttl: u64, keep_body: bool) -> Result<(u16, String)> {
        let key = format!("look:{url}");
        {
            let db = self.db.lock().unwrap();
            let hit: Option<Option<String>> = db.query_row(
                "SELECT body FROM http_cache WHERE url=?1 AND fetched_at>?2",
                params![key, now() - ttl as i64], |x| x.get(0)).optional()?;
            if let Some((st, body)) = hit.flatten().as_deref().and_then(|b| b.split_once('\n'))
                && let Ok(st) = st.parse() { return Ok((st, body.to_string())) }
        }
        let gate = self.pace.lock().unwrap().entry(service.to_string()).or_default().clone();
        let mut last_err = format!("Could not reach {}", host(url));
        for attempt in 0..2u32 {
            {
                let mut last = gate.lock().await;
                if let Some(t) = *last { tokio::time::sleep_until(t + Duration::from_millis(300)).await }
                *last = Some(Instant::now());
            }
            let q = self.client.get(url).timeout(Duration::from_secs(20)).header("accept", "application/json, text/html;q=0.9, */*;q=0.5");
            match q.send().await {
                Ok(r) => {
                    let st = r.status().as_u16();
                    let body = if keep_body && r.status().is_success() { r.text().await.unwrap_or_default() } else { String::new() };
                    // Rate limits, refusals and server trouble may be gone tomorrow.
                    if !(st == 403 || st == 429 || st >= 500) { self.store(&key, Some(&format!("{st}\n{body}")))? }
                    return Ok((st, body));
                }
                Err(e) => {
                    if e.is_timeout() { last_err = format!("{} did not answer in time", host(url)) }
                    tokio::time::sleep(Duration::from_millis(500 << attempt)).await;
                }
            }
        }
        Err(anyhow!(last_err))
    }

    fn store(&self, url: &str, body: Option<&str>) -> Result<()> {
        self.db.lock().unwrap().execute(
            "INSERT OR REPLACE INTO http_cache(url,body,fetched_at) VALUES(?1,?2,?3)",
            params![url, body, now()],
        )?;
        Ok(())
    }

    /// Download a PDF. Fails if what comes back is not one (publishers often send a login page).
    pub async fn pdf(&self, url: &str) -> Result<Vec<u8>> {
        check_public(url)?;
        let mut resp = self.client.get(url).timeout(Duration::from_secs(90))
            .header("accept", "application/pdf,*/*;q=0.5").send().await
            .map_err(|_| anyhow!("could not reach {}", host(url)))?;
        if !resp.status().is_success() { bail!("{} answered {}", host(url), resp.status()) }
        let mut buf = Vec::new();
        while let Some(c) = resp.chunk().await? {
            buf.extend_from_slice(&c);
            if buf.len() > crate::pdf::MAX_PDF { bail!("the file is larger than 100 MB") }
        }
        if !crate::pdf::is_pdf(&buf) { bail!("{} sent a web page instead of the PDF", host(url)) }
        Ok(buf)
    }
}

pub fn host(u: &str) -> String {
    url::Url::parse(u).ok().and_then(|u| u.host_str().map(String::from)).unwrap_or_else(|| "the site".into())
}

/// Refuse links that point at this machine or the local network.
pub fn check_public(u: &str) -> Result<()> {
    let u = url::Url::parse(u).map_err(|_| anyhow!("that is not a valid link"))?;
    if !matches!(u.scheme(), "http" | "https") { bail!("only http and https links can be opened") }
    if std::env::var("PAPERCOW_ALLOW_LOCAL").is_ok() { return Ok(()) } // tests
    let bad = match u.host() {
        Some(url::Host::Ipv4(a)) => a.is_loopback() || a.is_private() || a.is_link_local() || a.is_unspecified(),
        Some(url::Host::Ipv6(a)) => a.is_loopback() || a.is_unspecified() || (a.segments()[0] & 0xfe00) == 0xfc00 || (a.segments()[0] & 0xffc0) == 0xfe80,
        Some(url::Host::Domain(d)) => d == "localhost" || d.ends_with(".localhost") || d.ends_with(".local"),
        None => true,
    };
    if bad { bail!("links to this computer or a private network can't be opened") }
    Ok(())
}
