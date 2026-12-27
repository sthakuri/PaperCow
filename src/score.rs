//! The quality score. Every point comes from a visible rule: no AI, same paper
//! in, same score out. It measures what a paper reports and how it was
//! received, not whether its claims are true.

use crate::{db::Paper, model::Work, textscan::{self, Sentence}};
use serde_json::{Value, json};
use std::collections::BTreeMap;

struct Metric {
    id: &'static str,
    group: &'static str,
    name: &'static str,
    weight: f64,
}

const METRICS: &[Metric] = &[
    Metric { id: "citations", group: "Reception", name: "Citations for its field and year", weight: 18.0 },
    Metric { id: "venue", group: "Reception", name: "Publication venue", weight: 12.0 },
    Metric { id: "questions", group: "Reporting", name: "Research questions or hypotheses", weight: 10.0 },
    Metric { id: "method", group: "Reporting", name: "Method described", weight: 10.0 },
    Metric { id: "data", group: "Reporting", name: "Data or benchmarks named", weight: 10.0 },
    Metric { id: "baselines", group: "Reporting", name: "Compared with other work", weight: 8.0 },
    Metric { id: "statistics", group: "Reporting", name: "Statistics or repeated runs", weight: 8.0 },
    Metric { id: "limits", group: "Reporting", name: "Limitations or threats discussed", weight: 8.0 },
    Metric { id: "artifact", group: "Openness", name: "Code or data available", weight: 8.0 },
    Metric { id: "access", group: "Openness", name: "Free to read", weight: 3.0 },
    Metric { id: "refs", group: "Grounding", name: "Number of references", weight: 2.0 },
    Metric { id: "recency", group: "Grounding", name: "Recent references", weight: 3.0 },
];

/// (points out of 10 or None when it can't be judged, reason, evidence)
type Judged<'a> = (Option<f64>, String, Option<&'a Sentence>);

pub fn is_metric(id: &str) -> bool { METRICS.iter().any(|m| m.id == id) }

pub fn score(p: &Paper, refs: &[Work], weights: &BTreeMap<String, f64>, this_year: i32) -> Value {
    let sents = textscan::sentences(&p.pages);
    let has_text = p.text_chars > 2000;
    let mut rows = vec![];
    let (mut got, mut used, mut all) = (0.0, 0.0, 0.0);
    for m in METRICS {
        let weight = weights.get(m.id).copied().filter(|w| w.is_finite()).unwrap_or(m.weight).clamp(0.0, 100.0);
        let (pts, why, ev) = judge(m.id, &p.work, refs, &sents, has_text, this_year);
        all += weight;
        if let Some(x) = pts { got += x * weight; used += weight }
        rows.push(json!({"id": m.id, "group": m.group, "name": m.name, "weight": weight, "default_weight": m.weight,
            "points": pts, "reason": why, "quote": ev.map(|s| &s.text), "page": ev.map(|s| s.page)}));
    }
    let total = (used > 0.0 && !p.work.retracted).then(|| (got / used * 10.0).round());
    json!({"total": total, "coverage": if all > 0.0 { (used / all * 100.0).round() } else { 0.0 },
           "retracted": p.work.retracted, "has_text": has_text, "metrics": rows})
}

fn judge<'a>(id: &str, w: &Work, refs: &[Work], s: &'a [Sentence], has_text: bool, now: i32) -> Judged<'a> {
    let no_text = || (None, "Needs the PDF text".to_string(), None);
    // strong pattern = 10, weaker sign = 5, nothing = 0
    let find = |strong: &str, strong_head: Option<&str>, weak: Option<&str>, yes: &str, half: &str, no: &str| -> Judged<'a> {
        if !has_text { return no_text() }
        if let Some(e) = strong_head.and_then(|h| textscan::has_heading(s, h)).or_else(|| textscan::evidence(s, strong)) {
            return (Some(10.0), yes.into(), Some(e));
        }
        if let Some(e) = weak.and_then(|x| textscan::evidence(s, x)) { return (Some(5.0), half.into(), Some(e)) }
        (Some(0.0), no.into(), None)
    };
    match id {
        "citations" => {
            let n = w.cited_by.unwrap_or(0);
            match (w.year, w.percentile) {
                (Some(y), _) if now - y < 1 => (None, "Too new for citations to mean anything".into(), None),
                (_, Some(p)) => {
                    let f = w.fwci.map(|f| format!(", {f:.1} times the average for similar papers")).unwrap_or_default();
                    (Some(p.clamp(0.0, 1.0) * 10.0), format!("{n} citations{f}. Cited more than {:.0}% of papers from the same field and year.", (p * 100.0).floor()), None)
                }
                _ => (None, "No field comparison available".into(), None),
            }
        }
        "venue" => match w.venue_type.as_str() {
            "journal" | "conference" | "book series" => {
                let core = if w.venue_core { 10.0 } else { 7.0 };
                (Some(core), format!("{}{}", w.venue, if w.venue_core { ", an established source in citation indexes" } else { ", not in the core source list" }), None)
            }
            "repository" => (Some(3.0), "Preprint. No peer-reviewed version found.".into(), None),
            _ => (None, "Venue unknown".into(), None),
        },
        "questions" => find(r"(\bRQ\s?-?\d|(?i:\bresearch questions?\b|\bhypothes[ie]s\b|\bwe hypothesi[sz]e\b))", Some(r"(?i)research question"),
            Some(r"(?i)\bwe (?:ask|investigate|examine|study) (?:whether|how|if|what)\b|the (?:goal|aim) of this"),
            "Stated explicitly", "An aim is stated, but no explicit question or hypothesis", "None found"),
        "method" => find(r"(?i)\b(?:our|the) (?:methodology|study design|experimental (?:setup|design|procedure))\b", Some(r"(?i)method|approach|study design|experimental|setup|design|implementation|algorithm"),
            Some(r"(?i)\bour (?:approach|method|technique|algorithm|system)\b"),
            "Has its own section or description", "Mentioned, without a clear section", "None found"),
        "data" => find(r"(?i)\b(data ?sets?|benchmark suites?|benchmark programs?|corpus|participants|respondents)\b", Some(r"(?i)data ?set|benchmark|subjects|corpus|data collection"),
            Some(r"(?i)\b(benchmarks?|test suites?|open[- ]source (?:projects|programs))\b"),
            "Named in the paper", "Mentioned in passing", "None found"),
        "baselines" => find(r"(?i)\b(baselines?|state[- ]of[- ]the[- ]art|we compared? .{0,60}(?:with|to|against)|compared (?:with|to|against)|outperforms?)\b", None, None,
            "Compared with existing work", "", "No comparison found"),
        "statistics" => find(r"(?i)(statistically significant|p\s?[<=]\s?0?\.\d+|confidence intervals?|standard deviations?|standard error|wilcoxon|mann[- ]whitney|\bt-test\b|anova|effect size|cohen'?s|cross[- ]validation)", None,
            Some(r"(?i)\b(averaged? (?:over|of|across)|repeated|variance|error bars|\d+ (?:runs|trials|times)|median|geometric mean)\b"),
            "Reports statistical evidence", "Averages or repeats runs, without a statistical test", "None found"),
        "limits" => find(r"(?i)\b(threats? to (?:internal |external |construct )?validity|limitations? of (?:our|this|the)|our .{0,40}limitations?)\b", Some(r"(?i)limitation|threats"),
            Some(r"(?i)\b(limitations?|we do not (?:support|handle|address|consider)|(?:does|do) not (?:yet |currently )?(?:support|handle))\b"),
            "Discussed openly", "Touched on briefly", "None found"),
        "artifact" => find(r"(?i)(github\.com|gitlab\.com|zenodo|figshare|osf\.io|huggingface\.co|bitbucket\.org|(?:code|data|artifacts?|dataset|implementation|tool)[^.]{0,50}(?:is|are) (?:publicly |freely |openly )?(?:available|released|open[- ]source))",
            Some(r"(?i)(artifact|data|code) availability"), Some(r"(?i)\b(open[- ]source[d]?|available (?:at|from|online|upon request|on request))\b"),
            "A link or availability statement is given", "Hinted at, without a clear link", "No link found"),
        "access" => match w.is_oa {
            Some(true) => (Some(10.0), "A free version is available".into(), None),
            Some(false) => (Some(0.0), "Behind a paywall".into(), None),
            None => (None, "Unknown".into(), None),
        },
        "refs" => {
            let n = refs.len().max(w.refs.len());
            if n == 0 { (None, "Reference list not available".into(), None) }
            else { (Some((n as f64 / 3.0).min(10.0)), format!("{n} references. 30 or more earns full points."), None) }
        }
        "recency" => {
            let years: Vec<i32> = refs.iter().filter_map(|r| r.year).collect();
            match w.year {
                Some(y) if years.len() >= 5 => {
                    let share = years.iter().filter(|r| y - **r <= 5).count() as f64 / years.len() as f64;
                    (Some((share / 0.4 * 10.0).min(10.0)), format!("{:.0}% are from the five years before publication. 40% earns full points.", share * 100.0), None)
                }
                _ => (None, "Not enough dated references".into(), None),
            }
        }
        _ => unreachable!(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn paper(text: &str, w: Work) -> Paper {
        let pages = vec![text.to_string()];
        Paper { id: 1, work: w, has_pdf: true, text_chars: 5000, pages, topic_query: String::new(), analysis: None, matched: true, added_at: 0 }
    }
    #[test]
    fn missing_metrics_do_not_count_against_a_paper() {
        let w = Work { percentile: Some(1.0), year: Some(2020), cited_by: Some(5), ..Default::default() };
        let mut p = paper("", w);
        p.text_chars = 0;
        let s = score(&p, &[], &BTreeMap::new(), 2026);
        assert_eq!(s["total"], 100.0);
        assert_eq!(s["coverage"], 18.0);
    }
    #[test]
    fn retracted_papers_get_no_score_and_new_ones_no_citation_metric() {
        let w = Work { percentile: Some(1.0), year: Some(2026), retracted: true, ..Default::default() };
        let s = score(&paper("RQ1: does this approach work for everybody?", w), &[], &BTreeMap::new(), 2026);
        assert!(s["total"].is_null());
        assert!(s["metrics"][0]["points"].is_null());
        assert_eq!(s["metrics"][2]["points"], 10.0);
        assert_eq!(s["metrics"][2]["page"], 1);
    }
    #[test]
    fn default_weights_sum_to_100() {
        assert_eq!(METRICS.iter().map(|m| m.weight).sum::<f64>(), 100.0);
    }
}
