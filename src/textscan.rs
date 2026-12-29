//! Reads structure out of a paper's plain text without any AI: headings,
//! sentences, the reference list, and rule-based answers to "how was this done?".

use crate::model::squash;
use regex::Regex;
use serde::Serialize;
use serde_json::{Value, json};
use std::sync::LazyLock;

macro_rules! re {
    ($n:ident, $e:expr) => { static $n: LazyLock<Regex> = LazyLock::new(|| Regex::new($e).unwrap()); };
}
re!(HEAD_NUM, r"^(?:\d{1,2}(?:\.\d{1,2}){0,3}\.?|[IVX]{1,5}\.|[A-Z]\.)\s+([A-Z][A-Za-z0-9 ,:&/()'’\-–—]{2,70})$");
re!(HEAD_NAME, r"(?i)^(abstract|introduction|background|related work|methods?|methodology|materials and methods|approach|evaluation|experiments?|results?|discussion|limitations?|threats to validity|conclusions?|conclusion and future work|future work|acknowledge?ments?|data availability(?: statement)?|artifact availability)\.?$");
re!(REFS, r"(?i)^(?:\d{1,2}\.?\s+|[IVX]+\.\s+)?(references|bibliography|references and notes|literature cited)\.?$");
re!(REF_BRACKET, r"^\[(\d{1,3})\]\s*(.*)$");
re!(REF_DOT, r"^(\d{1,3})\.\s+(\S.*)$");

#[derive(Debug, Clone, Serialize)]
pub struct Sentence {
    pub text: String,
    pub page: usize,
    pub heading: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct RefEntry {
    pub no: u32,
    pub text: String,
    pub page: usize,
}

fn heading(line: &str) -> Option<String> {
    let l = line.trim();
    if HEAD_NAME.is_match(l) { return Some(l.trim_end_matches('.').to_string()) }
    let t = HEAD_NUM.captures(l)?[1].trim().to_string();
    // Real headings have few words and mostly capitals or short words; footnotes read like sentences.
    let words: Vec<&str> = t.split_whitespace().collect();
    let caps = words.iter().filter(|w| w.chars().next().is_some_and(char::is_uppercase) || w.len() <= 3).count();
    (words.len() <= 10 && caps * 2 >= words.len()).then_some(t)
}

/// Where the reference list starts: (page index, line index).
fn refs_start(pages: &[String]) -> Option<(usize, usize)> {
    pages.iter().enumerate().rev().find_map(|(p, t)| {
        t.lines().enumerate().filter(|(_, l)| REFS.is_match(l.trim())).last().map(|(i, _)| (p, i))
    })
}

/// The pages before the reference list, the page it starts on cut short.
pub fn body(pages: &[String]) -> Vec<String> {
    let Some((p, l)) = refs_start(pages) else { return pages.to_vec() };
    let mut out = pages[..p].to_vec();
    out.push(pages[p].lines().take(l).collect::<Vec<_>>().join("\n"));
    out
}

pub fn sentences(pages: &[String]) -> Vec<Sentence> {
    let end = refs_start(pages);
    let (mut out, mut head) = (vec![], String::new());
    'pages: for (p, text) in pages.iter().enumerate() {
        let mut buf = String::new();
        for (i, line) in text.lines().enumerate() {
            if end == Some((p, i)) {
                split(&buf, p + 1, &head, &mut out);
                break 'pages;
            }
            let l = line.trim();
            if let Some(h) = heading(l) {
                split(&std::mem::take(&mut buf), p + 1, &head, &mut out);
                head = h;
            } else if l.is_empty() {
                // A blank line ends a paragraph only when the sentence is finished.
                if buf.trim_end().ends_with(['.', '?', '!', ':']) { split(&std::mem::take(&mut buf), p + 1, &head, &mut out) }
            } else if buf.ends_with('-') && l.starts_with(char::is_lowercase) {
                buf.pop();
                buf += l;
            } else {
                if !buf.is_empty() { buf.push(' ') }
                buf += l;
            }
        }
        split(&buf, p + 1, &head, &mut out);
    }
    out
}

fn split(t: &str, page: usize, heading: &str, out: &mut Vec<Sentence>) {
    const ABBR: &[&str] = &["al.", "e.g.", "i.e.", "fig.", "figs.", "eq.", "sec.", "vs.", "cf.", "etc.", "no.", "dr.", "approx.", "resp.", "tab.", "ref.", "refs."];
    let mut push = |s: &str| {
        let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
        let letters = s.chars().filter(|c| c.is_alphabetic()).count();
        // Skip table rows and formulas.
        let min = if s.starts_with("RQ") { 10 } else { 25 };
        if s.len() >= min && s.len() <= 900 && letters * 10 >= s.chars().count() * 6 {
            out.push(Sentence { text: s, page, heading: heading.into() });
        }
    };
    let mut start = 0;
    let idx: Vec<(usize, char)> = t.char_indices().collect();
    for k in 0..idx.len() {
        let (i, c) = idx[k];
        if !matches!(c, '.' | '?' | '!') { continue }
        let next = idx.get(k + 1).map(|x| x.1);
        let after = idx.get(k + 2).map(|x| x.1);
        if next.is_some_and(|n| !n.is_whitespace()) || after.is_some_and(|a| a.is_lowercase()) { continue }
        let word = t[start..=i].rsplit(char::is_whitespace).next().unwrap_or("").trim_start_matches('(').to_lowercase();
        if ABBR.contains(&word.as_str()) || (word.len() == 2 && c == '.' && word.starts_with(char::is_alphabetic)) { continue }
        push(&t[start..=i]);
        start = i + c.len_utf8();
    }
    push(&t[start..]);
}

/// Numbered reference list as printed in the paper.
pub fn references(pages: &[String]) -> Vec<RefEntry> {
    let Some((p0, l0)) = refs_start(pages) else { return vec![] };
    let mut lines: Vec<(usize, &str)> = vec![];
    for (p, t) in pages.iter().enumerate().skip(p0) {
        for (i, l) in t.lines().enumerate() {
            if (p > p0 || i > l0) && !l.trim().is_empty() { lines.push((p + 1, l.trim())) }
        }
    }
    let brackets = lines.iter().any(|l| REF_BRACKET.is_match(l.1));
    let re: &Regex = if brackets { &REF_BRACKET } else { &REF_DOT };
    let mut out: Vec<RefEntry> = vec![];
    for (page, l) in lines {
        let hit = re.captures(l).and_then(|c| Some((c[1].parse::<u32>().ok()?, c[2].to_string())));
        match hit {
            // Numbers must run in order, so "300. ACM New York" inside an entry is not a new one.
            Some((no, t)) if no == out.last().map_or(1, |e| e.no + 1) => out.push(RefEntry { no, text: t, page }),
            _ => {
                let Some(e) = out.last_mut() else { continue };
                if HEAD_NAME.is_match(l) || l.to_lowercase().starts_with("appendix") { break }
                if e.text.len() > 700 { continue }
                if e.text.ends_with('-') && l.starts_with(char::is_lowercase) { e.text.pop(); } else { e.text.push(' ') }
                e.text += l;
            }
        }
    }
    out
}

/// How the text points at its numbered references: '[' for [12], '(' for (12).
pub fn cite_style(pages: &[String]) -> char {
    re!(SQUARE, r"\[\d{1,3}(?:\s*[,–-]\s*\d{1,3})*\]");
    re!(ROUND, r"[a-z,] \(\d{1,3}(?:\s*[,;–-]\s*\d{1,3})*\)");
    let end = refs_start(pages).map_or(pages.len(), |r| r.0);
    let count = |r: &Regex| pages[..end].iter().map(|p| r.find_iter(p).count()).sum::<usize>();
    if count(&SQUARE) < 4 && count(&ROUND) > 6 { '(' } else { '[' }
}

/// Page on which a quotation really appears, ignoring case, spacing and hyphenation.
pub struct Finder {
    all: String,
    starts: Vec<usize>,
}

impl Finder {
    pub fn new(pages: &[String]) -> Self {
        let (mut all, mut starts) = (String::new(), vec![]);
        for p in pages { starts.push(all.len()); all += &squash(p) }
        Self { all, starts }
    }
    pub fn page(&self, quote: &str) -> Option<usize> {
        // "first part ... second part" is allowed as long as every part is there.
        let parts: Vec<String> = quote.replace('…', "...").split("...").map(squash).filter(|p| p.len() >= 8).collect();
        let mut page = None;
        for p in &parts {
            let at = self.all.find(p)?;
            page.get_or_insert(self.starts.partition_point(|s| *s <= at));
        }
        page
    }
}

struct Cue { section: &'static str, strong: &'static str, weak: &'static str, heading: &'static str }

const CUES: &[Cue] = &[
    Cue { section: "contributions", heading: r"(?i)introduction|contribution|abstract",
        strong: r"(?i)\b(our (?:main |key )?contributions?|we make the following|this paper (?:presents|proposes|introduces|describes)|we (?:present|propose|introduce)\b)",
        weak: r"(?i)\b(novel|to the best of our knowledge|we (?:develop|design|implement)(?:ed)?)\b" },
    Cue { section: "research_questions", heading: r"(?i)research question|introduction|evaluation|study design",
        strong: r"(?i)(\bRQ\s?-?\d|\bresearch questions?\b|\bwe (?:ask|investigate|examine|study) (?:whether|how|if|what)\b|\bwe hypothesi[sz]e\b|\bhypothes[ie]s\b)",
        weak: r"(?i)\b(aims? to (?:answer|understand|determine)|the goal of this (?:paper|study|work))\b" },
    Cue { section: "methodology", heading: r"(?i)method|approach|design|overview|technique|implementation",
        strong: r"(?i)\b(our (?:approach|method|technique|algorithm|methodology) |we (?:use|used|apply|applied|adopt|follow|conducted|perform(?:ed)?) (?:a|an|the)\b|consists? of (?:two|three|four|five|several) (?:steps|phases|stages))",
        weak: r"(?i)\b(we (?:collect|measure|implement|train|compute|sample)(?:ed)?|pipeline|procedure)\b" },
    Cue { section: "datasets", heading: r"(?i)data|benchmark|subject|corpus|evaluation|experiment|setup",
        strong: r"(?i)\b(data ?sets?|benchmark(?:s| suite| programs)?|corpus|corpora|test suites?|participants|respondents|subject programs)\b",
        weak: r"(?i)\b(we (?:collected|selected|gathered|crawled|sampled)|open[- ]source (?:projects|programs|repositories)|publicly available)\b" },
    Cue { section: "test_setup", heading: r"(?i)evaluation|experiment|setup|setting|implementation|performance",
        strong: r"(?i)\b(we (?:ran|run|evaluated?|tested|compared?|measured?)\b|experiments? (?:were|was|are) (?:run|performed|conducted)|all (?:experiments|measurements|tests)|baselines?)",
        weak: r"(?i)(\bGHz\b|\bGPUs?\b|\b(?:GB|MB) (?:of )?(?:RAM|memory)\b|\bhyperparameters?\b|\btime ?out\b|\bmachine with\b)" },
    Cue { section: "validation", heading: r"(?i)threat|validity|evaluation|correctness|result",
        strong: r"(?i)\b(threats? to (?:internal |external |construct )?validity|cross[- ]validation|statistically significant|p\s?[<=]\s?0?\.\d+|confidence intervals?|inter[- ]rater|cohen'?s|kappa|manually (?:verified|checked|inspected|validated)|we (?:validate|validated|verify|verified)|standard deviations?|repeated? \w+ times|wilcoxon|mann[- ]whitney|t-test|ablation)\b",
        weak: r"(?i)\b(correctness|to ensure|to confirm|error bars|variance|on average over)\b" },
    Cue { section: "results", heading: r"(?i)result|evaluation|abstract|conclusion|finding",
        strong: r"(?i)(\b(?:results? (?:show|indicate|suggest|demonstrate)|we (?:find|found|observe|observed) that|outperforms?|achieves?|speedups? of)\b)",
        weak: r"(?i)\b(\d+(?:\.\d+)?\s?%|\d+(?:\.\d+)?x)\b" },
    Cue { section: "limitations", heading: r"(?i)limitation|threat|discussion|validity",
        strong: r"(?i)\b(limitations?|a threat to|threats to|(?:does|do|did|can) not (?:currently )?(?:support|handle|address|consider|cover)|we (?:do not|cannot|did not))\b",
        weak: r"(?i)\b(however|only (?:considers?|supports?)|out of scope)\b" },
    Cue { section: "future_work", heading: r"(?i)future|conclusion|discussion",
        strong: r"(?i)\b(future (?:work|research|directions?|studies)|we (?:plan|intend|hope) to|in the future|remains? (?:an )?open|left (?:for|as) future|we are (?:currently )?(?:working|exploring|investigating))\b",
        weak: r"(?i)\b(could be extended|further (?:work|research|study)|next steps?|promising)\b" },
];

static COMPILED: LazyLock<Vec<(&'static str, Regex, Regex, Regex)>> = LazyLock::new(|| {
    CUES.iter().map(|c| (c.section, Regex::new(c.strong).unwrap(), Regex::new(c.weak).unwrap(), Regex::new(c.heading).unwrap())).collect()
});

pub const SECTIONS: [&str; 9] = ["contributions", "research_questions", "methodology", "datasets", "test_setup", "validation", "results", "limitations", "future_work"];

/// Rule-based reading of the paper: for each section, the sentences that best match its cues.
pub fn analyse(pages: &[String]) -> Value {
    let sents = sentences(pages);
    let mut out = serde_json::Map::new();
    for (section, strong, weak, head) in COMPILED.iter() {
        let mut hits: Vec<(i32, usize)> = sents.iter().enumerate().filter_map(|(i, s)| {
            let h = head.is_match(&s.heading);
            let named = matches!((*section, s.heading.to_lowercase()), ("future_work", ref x) if x.contains("future"))
                || matches!((*section, s.heading.to_lowercase()), ("limitations", ref x) if x.contains("limitation") || x.contains("threat"));
            let n = strong.find_iter(&s.text).count().min(2) as i32 * 3 + weak.is_match(&s.text) as i32 + h as i32 * 2 + named as i32 * 2;
            let ok = strong.is_match(&s.text) || (h && weak.is_match(&s.text)) || named;
            // Sentences leaning on other papers describe someone else's work.
            let n = if s.heading.to_lowercase().contains("related") { n - 4 } else { n };
            (ok && n >= 3).then_some((n, i))
        }).collect();
        hits.sort_by_key(|(n, i)| (-n, *i));
        hits.truncate(6);
        hits.sort_by_key(|h| h.1);
        let items: Vec<Value> = hits.iter().map(|(_, i)| {
            let s = &sents[*i];
            json!({"text": s.text, "quote": s.text, "page": s.page, "inferred": false})
        }).collect();
        out.insert(section.to_string(), json!(items));
    }
    json!({"mode": "rules", "sections": out})
}

/// First sentence matching a pattern, for score evidence.
pub fn evidence<'a>(sents: &'a [Sentence], re: &str) -> Option<&'a Sentence> {
    let re = Regex::new(re).unwrap();
    sents.iter().find(|s| re.is_match(&s.text) && !s.heading.to_lowercase().contains("related"))
}

pub fn has_heading<'a>(sents: &'a [Sentence], re: &str) -> Option<&'a Sentence> {
    let re = Regex::new(re).unwrap();
    sents.iter().find(|s| re.is_match(&s.heading))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn pages() -> Vec<String> {
        vec![
            "A Study of Things\nAbstract\nWe present a tool, e.g. for loops. RQ1: Does it work?\n1. Introduction\nSmith et al. showed this is identi-\nfied well by other people.\n".into(),
            "7 Future Work\nWe plan to support more languages in later versions.\nReferences\n[1] A. Aho. Compilers: Principles, 1998.\n300. ACM New York.\n[2] V. Bala. Dynamo: A transparent\ndynamic system. 2000.\n".into(),
        ]
    }
    #[test]
    fn splits_sentences_with_pages_and_headings() {
        let s = sentences(&pages());
        assert!(s.iter().any(|x| x.text.contains("e.g. for loops") && x.page == 1));
        assert!(s.iter().any(|x| x.text.starts_with("Smith et al. showed this is identified") && x.heading == "Introduction"));
        assert!(!s.iter().any(|x| x.text.contains("Compilers")));
    }
    #[test]
    fn reads_reference_list() {
        let r = references(&pages());
        assert_eq!(r.len(), 2);
        assert!(r[0].text.ends_with("300. ACM New York."));
        assert_eq!(r[1].text, "V. Bala. Dynamo: A transparent dynamic system. 2000.");
    }
    #[test]
    fn finds_quotes_and_rejects_invented_ones() {
        let f = Finder::new(&pages());
        assert_eq!(f.page("identified well by other people"), Some(1));
        assert_eq!(f.page("we plan to support ... later versions"), Some(2));
        assert_eq!(f.page("we plan to support quantum computers"), None);
    }
    #[test]
    fn finds_future_work() {
        let a = analyse(&pages());
        assert_eq!(a["sections"]["future_work"][0]["page"], 2);
        assert_eq!(a["sections"]["research_questions"][0]["page"], 1);
    }
}
