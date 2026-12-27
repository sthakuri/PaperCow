//! News and activity around the topic: Google News, Hacker News, GitHub.

use super::{plain, s};
use crate::{App, http::{HOUR, Req}};
use anyhow::Result;
use serde_json::{Value, json};
use std::time::Duration;
use urlencoding::encode;

fn req<'a>(service: &'a str, url: String) -> Req<'a> {
    Req { service, url, header: None, ttl: 3 * HOUR, gap: Duration::from_millis(500) }
}

pub async fn google(app: &App, q: &str) -> Result<Vec<Value>> {
    let url = format!("{}/rss/search?q={}&hl=en-US&gl=US&ceid=US:en", app.eps.google_news, encode(q));
    Ok(app.http.text(req("Google News", url)).await?.map(|b| rss(&b)).unwrap_or_default())
}

fn rss(xml: &str) -> Vec<Value> {
    let Ok(doc) = roxmltree::Document::parse(xml) else { return vec![] };
    let mut items: Vec<Value> = doc.descendants().filter(|n| n.tag_name().name() == "item").take(60).map(|i| {
        let t = |k: &str| i.children().find(|c| c.tag_name().name() == k).and_then(|c| c.text()).unwrap_or("").to_string();
        let source = t("source");
        let title = plain(&t("title"));
        let title = title.strip_suffix(&format!(" - {source}")).unwrap_or(&title).to_string();
        json!({"title": title, "url": t("link"), "source": source, "date": rfc822(&t("pubDate"))})
    }).filter(|v| v["title"] != "").collect();
    items.sort_by(|a, b| b["date"].as_str().cmp(&a["date"].as_str()));
    items.truncate(25);
    items
}

/// "Tue, 03 Mar 2026 08:00:00 GMT" -> "2026-03-03"
fn rfc822(d: &str) -> String {
    let p: Vec<&str> = d.split_whitespace().collect();
    let months = ["Jan","Feb","Mar","Apr","May","Jun","Jul","Aug","Sep","Oct","Nov","Dec"];
    match p[..] {
        [_, day, mon, year, ..] => match (months.iter().position(|m| *m == mon), day.parse::<u32>()) {
            (Some(m), Ok(day)) => format!("{year}-{:02}-{day:02}", m + 1),
            _ => String::new(),
        },
        _ => String::new(),
    }
}

pub async fn hacker_news(app: &App, q: &str) -> Result<Vec<Value>> {
    let v = app.http.json(req("Hacker News", format!("{}/api/v1/search?query={}&tags=story&hitsPerPage=15", app.eps.hn, encode(q)))).await?;
    Ok(v.iter().flat_map(|v| v["hits"].as_array().into_iter().flatten()).map(|h| {
        let talk = format!("https://news.ycombinator.com/item?id={}", s(h, "/objectID"));
        let url = s(h, "/url");
        json!({"title": s(h, "/title"), "url": if url.is_empty() { talk.clone() } else { url }, "discussion": talk,
               "points": h["points"], "comments": h["num_comments"], "date": s(h, "/created_at").chars().take(10).collect::<String>()})
    }).filter(|v| v["title"] != "").collect())
}

pub async fn github(app: &App, q: &str) -> Result<Vec<Value>> {
    let v = app.http.json(req("GitHub", format!("{}/search/repositories?q={}&sort=stars&per_page=12", app.eps.github, encode(q)))).await?;
    Ok(v.iter().flat_map(|v| v["items"].as_array().into_iter().flatten()).map(|r| json!({
        "name": s(r, "/full_name"), "url": s(r, "/html_url"), "about": s(r, "/description"), "stars": r["stargazers_count"],
        "language": s(r, "/language"), "pushed": s(r, "/pushed_at").chars().take(10).collect::<String>(),
    })).collect())
}

#[cfg(test)]
mod tests {
    #[test]
    fn parses_rss() {
        let x = r#"<rss><channel><item><title>Rust in the kernel - LWN</title><link>https://a.b/c</link><pubDate>Tue, 03 Mar 2026 08:00:00 GMT</pubDate><source url="x">LWN</source></item></channel></rss>"#;
        let v = super::rss(x);
        assert_eq!(v[0]["title"], "Rust in the kernel");
        assert_eq!(v[0]["date"], "2026-03-03");
    }
}
