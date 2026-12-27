//! arXiv: metadata and version dates for preprints.

use super::plain;
use crate::{App, http::{DAY, Req}, ids, model::{Author, Work}};
use anyhow::Result;
use std::time::Duration;

pub struct Entry {
    pub work: Work,
    pub published: String,
    pub updated: String,
}

pub async fn entry(app: &App, id: &str) -> Result<Option<Entry>> {
    let body = app.http.text(Req {
        service: "arXiv",
        url: format!("{}/api/query?id_list={}&max_results=1", app.eps.arxiv_api, urlencoding::encode(id)),
        header: None,
        ttl: DAY,
        gap: Duration::from_secs(3), // arXiv asks for this
    }).await?;
    Ok(body.and_then(|b| parse(&b, id)))
}

fn parse(xml: &str, id: &str) -> Option<Entry> {
    let doc = roxmltree::Document::parse(xml).ok()?;
    let e = doc.descendants().find(|n| n.tag_name().name() == "entry")?;
    let t = |k: &str| e.children().find(|c| c.tag_name().name() == k).and_then(|c| c.text()).unwrap_or("").trim().to_string();
    let title = plain(&t("title"));
    if title.is_empty() || title == "Error" { return None }
    let published = t("published").chars().take(10).collect::<String>();
    Some(Entry {
        updated: t("updated").chars().take(10).collect(),
        work: Work {
            arxiv: id.to_string(),
            doi: Some(ids::clean_doi(&t("doi"))).filter(|d| !d.is_empty()).unwrap_or_else(|| format!("10.48550/arxiv.{id}")),
            title,
            year: published.get(..4).and_then(|y| y.parse().ok()),
            date: published.clone(),
            kind: "preprint".into(),
            venue: "arXiv".into(),
            venue_type: "repository".into(),
            abstract_text: plain(&t("summary")),
            authors: e.children().filter(|c| c.tag_name().name() == "author").filter_map(|a| {
                let name = a.children().find(|c| c.tag_name().name() == "name")?.text()?.trim().to_string();
                Some(Author { name, ..Default::default() })
            }).collect(),
            is_oa: Some(true),
            landing: format!("https://arxiv.org/abs/{id}"),
            ..Default::default()
        },
        published,
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn parses_atom() {
        let x = r#"<feed xmlns="http://www.w3.org/2005/Atom"><entry><id>http://arxiv.org/abs/1706.03762v7</id><updated>2023-08-02T00:41:18Z</updated><published>2017-06-12T17:57:34Z</published><title>Attention Is All
  You Need</title><summary>x</summary><author><name>Ashish Vaswani</name></author></entry></feed>"#;
        let e = super::parse(x, "1706.03762").unwrap();
        assert_eq!(e.work.title, "Attention Is All You Need");
        assert_eq!((e.published.as_str(), e.updated.as_str()), ("2017-06-12", "2023-08-02"));
        assert_eq!(e.work.authors[0].name, "Ashish Vaswani");
    }
}
