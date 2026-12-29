//! One shape for a paper, whichever service it came from.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Author {
    pub id: String,
    pub name: String,
    pub orcid: String,
    pub institution: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct YearCount {
    pub year: i32,
    pub count: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Work {
    /// OpenAlex ID (W…). Empty when only another service knows the paper.
    pub id: String,
    pub s2_id: String,
    pub doi: String,
    pub arxiv: String,
    pub title: String,
    pub year: Option<i32>,
    pub date: String,
    pub kind: String,
    pub venue: String,
    pub venue_type: String,
    pub venue_core: bool,
    pub volume: String,
    pub issue: String,
    /// "12" or "12-34".
    pub pages: String,
    pub authors: Vec<Author>,
    pub cited_by: Option<u64>,
    pub is_oa: Option<bool>,
    pub license: String,
    pub pdf_urls: Vec<String>,
    pub landing: String,
    #[serde(rename = "abstract")]
    pub abstract_text: String,
    pub topic: String,
    pub field: String,
    pub keywords: Vec<String>,
    pub funders: Vec<String>,
    pub fwci: Option<f64>,
    pub percentile: Option<f64>,
    pub retracted: bool,
    pub counts_by_year: Vec<YearCount>,
    pub refs: Vec<String>,
    pub related: Vec<String>,
    /// How this entry relates to the open paper, filled in by list endpoints.
    pub reasons: Vec<String>,
    pub context: String,
    /// Every sentence in which a citing paper mentions this one. Not stored.
    #[serde(skip)]
    pub contexts: Vec<String>,
    /// For a citing paper: "supports", "disputes" or "mentions", and why.
    pub stance: String,
    pub stance_why: String,
    pub influential: bool,
    pub ref_no: Option<u32>,
}

/// Lower-case letters and digits only. Survives hyphenation, ligatures and spacing.
pub fn squash(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            'ﬁ' => out.push_str("fi"),
            'ﬂ' => out.push_str("fl"),
            'ﬀ' => out.push_str("ff"),
            'ﬃ' => out.push_str("ffi"),
            'ﬄ' => out.push_str("ffl"),
            c if c.is_alphanumeric() => out.extend(c.to_lowercase()),
            _ => {}
        }
    }
    out
}

impl Work {
    pub fn same_as(&self, o: &Work) -> bool {
        (!self.id.is_empty() && self.id == o.id)
            || (!self.doi.is_empty() && self.doi == o.doi)
            || (!self.arxiv.is_empty() && self.arxiv == o.arxiv)
            || {
                let (a, b) = (squash(&self.title), squash(&o.title));
                a.len() > 12 && a == b && match (self.year, o.year) {
                    (Some(x), Some(y)) => (x - y).abs() <= 3,
                    _ => true,
                }
            }
    }

    /// A preprint with no published venue on record.
    pub fn is_preprint(&self) -> bool {
        let v = self.venue.to_lowercase();
        let repo = self.venue_type == "repository" || ["arxiv", "biorxiv", "medrxiv", "ssrn"].iter().any(|r| v.starts_with(r));
        repo || (v.is_empty() && (self.kind == "preprint" || !self.arxiv.is_empty()))
    }
}

/// Add works that aren't already in the list.
pub fn merge(list: &mut Vec<Work>, more: Vec<Work>) {
    for w in more {
        match list.iter_mut().find(|x| x.same_as(&w)) {
            Some(x) => {
                for r in w.reasons { if !x.reasons.contains(&r) { x.reasons.push(r) } }
                if x.s2_id.is_empty() { x.s2_id = w.s2_id }
                if x.doi.is_empty() { x.doi = w.doi }
                if x.arxiv.is_empty() { x.arxiv = w.arxiv }
                if x.context.is_empty() { x.context = w.context }
                if x.contexts.is_empty() { x.contexts = w.contexts }
                if x.abstract_text.is_empty() { x.abstract_text = w.abstract_text }
                x.influential |= w.influential;
            }
            None => list.push(w),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn merge_dedupes_by_title() {
        let w = |t: &str, y| Work { title: t.into(), year: Some(y), ..Default::default() };
        let mut l = vec![w("Translating C to safer Rust", 2021)];
        merge(&mut l, vec![w("Translating C to Safer Rust.", 2022), w("Another title entirely", 2022)]);
        assert_eq!(l.len(), 2);
    }
    #[test]
    fn squash_undoes_ligatures_and_hyphens() {
        assert_eq!(squash("identi-\nﬁes  Loops"), "identifiesloops");
    }
}
