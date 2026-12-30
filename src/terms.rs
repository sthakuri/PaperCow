//! Abbreviations and symbols, with the page where the paper explains them.
//! Abbreviations are found by matching letters (after Schwartz and Hearst,
//! 2003), without AI. Symbols are found by simple wording, or by the AI model.

use crate::{App, db::{self, Paper}, insight::{DATA_RULE, context}, llm::{self, Prompt}, textscan};
use anyhow::{Result, bail};
use regex::Regex;
use serde::Serialize;
use serde_json::{Value, json};
use std::{collections::HashSet, sync::LazyLock};

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Abbreviation {
    pub short: String,
    pub long: String,
    pub page: usize,
    pub quote: String,
    /// How often the paper uses it.
    pub uses: usize,
}

/// The text before the reference list as one line per page, words split over two lines put back together.
fn flow(pages: &[String]) -> Vec<String> {
    textscan::body(pages).iter().map(|p| {
        let mut o = String::new();
        for l in p.lines().map(str::trim).filter(|l| !l.is_empty()) {
            if o.ends_with('-') && l.starts_with(char::is_lowercase) && o.chars().rev().nth(1).is_some_and(char::is_lowercase) { o.pop(); } else if !o.is_empty() { o.push(' ') }
            o += l;
        }
        o
    }).collect()
}

/// "CNNs" and "CNN" are the same.
fn single(s: &str) -> &str {
    match s.strip_suffix('s') { Some(x) if x.chars().count() > 1 && x.ends_with(char::is_uppercase) => x, _ => s }
}

fn short_form(s: &str) -> bool {
    let n = s.chars().count();
    (2..=10).contains(&n) && s.starts_with(char::is_alphanumeric) && !s.contains(' ') && s.chars().all(|c| c.is_alphanumeric() || "-/&.+".contains(c))
        && s.chars().any(char::is_uppercase) && s.chars().filter(|c| c.is_alphabetic()).count() >= 2
        // "Smith" or "Section" in brackets is a word, not an abbreviation.
        && (s.chars().skip(1).any(char::is_uppercase))
}

/// The end of `text` that `short` stands for, matching its letters from the back.
fn long_form<'a>(short: &str, text: &'a str) -> Option<&'a str> {
    let letters: Vec<char> = short.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect();
    let t: Vec<(usize, char)> = text.char_indices().collect();
    let mut at = t.len();
    for (k, c) in letters.iter().enumerate().rev() {
        loop {
            at = at.checked_sub(1)?;
            let start = at == 0 || !t[at - 1].1.is_alphanumeric();
            if t[at].1.to_lowercase().eq(std::iter::once(*c)) && (k > 0 || start) { break }
        }
    }
    let long = text[t[at].0..].trim();
    let words = long.split_whitespace().count();
    let ok = long.chars().count() > short.chars().count() && words <= (letters.len() + 5).min(letters.len() * 2) && !long.split_whitespace().any(|w| w == short) && !long.contains(['(', ')', ';']);
    ok.then_some(long)
}

pub fn abbreviations(pages: &[String]) -> Vec<Abbreviation> {
    static BRACKET: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\(([^()]{2,90})\)").unwrap());
    let text = flow(pages);
    let mut out: Vec<Abbreviation> = vec![];
    for (p, t) in text.iter().enumerate() {
        for m in BRACKET.captures_iter(t) {
            let whole = m.get(0).unwrap();
            let before = t[..whole.start()].trim_end();
            let inside = m[1].split([';', ',']).next().unwrap_or("").trim().trim_matches(['"', '“', '”', '\'', '‘', '’']);
            // "long form (SF)", or "SF (long form)".
            let (short, long) = if short_form(inside) {
                let short = single(inside);
                // Not past the sentence's start.
                let from = before.rfind([';', ':', ')', '?']).map_or(0, |i| i + 1).max(before.rfind(". ").map_or(0, |i| i + 2));
                let Some(l) = long_form(short, &before[from..]) else { continue };
                (short.to_string(), l.to_string())
            } else {
                let word = before.rsplit(char::is_whitespace).next().unwrap_or("").trim_start_matches(['(', '“', '"']);
                if !short_form(word) || !inside.contains([' ', '-']) { continue }
                let short = single(word);
                match long_form(short, inside) { Some(l) if l.len() == inside.len() => (short.to_string(), l.to_string()), _ => continue }
            };
            if out.iter().any(|a| a.short == short) { continue }
            let uses = Regex::new(&format!(r"(?:^|[^\p{{L}}\p{{N}}]){}s?(?:$|[^\p{{L}}\p{{N}}])", regex::escape(&short))).map_or(0, |r| text.iter().map(|t| r.find_iter(t).count()).sum());
            let from = t[..whole.start()].rfind(&long).unwrap_or(whole.start());
            let quote = if from < whole.start() { &t[from..whole.end()] } else { whole.as_str() };
            out.push(Abbreviation { short, long, page: p + 1, quote: quote.to_string(), uses });
        }
    }
    out.sort_by_cached_key(|a| a.short.to_lowercase());
    out
}

/// Symbols introduced by wording such as "where n is the number of runs".
fn symbols(pages: &[String]) -> Vec<Value> {
    static SAID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?:^|[\s(,])(?:(?:where|and|let|with|here|Where|Let|Here),?\s+)([^\s,.;()]{1,5})\s+(is|be|denotes?|represents?|stands for|refers to|indicates)\s+((?:the|a|an|our)\s[^.;:(),]{3,140})").unwrap());
    static MEANS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?:^|[\s(,])([^\s,.;()]{1,3})\s+(denotes?|represents?|stands for)\s+((?:the|a|an|our)\s[^.;:(),]{3,140})").unwrap());
    let (mut out, mut seen) = (vec![], HashSet::new());
    for (p, t) in flow(pages).iter().enumerate() {
        // The next symbol can be explained in the same breath: "where n is the size and k is the depth".
        let each = |re: &Regex| { let (mut at, mut v) = (0, vec![]); while let Some(m) = re.captures_at(t, at) { at = m.get(3).unwrap().start(); v.push((m.get(0).unwrap().start(), m)); } v };
        let mut said = each(&SAID);
        said.extend(each(&MEANS));
        said.sort_by_key(|m| m.0);
        for (_, m) in said {
            let s = &m[1];
            let plain = s.to_lowercase();
            let word = s.chars().count() > 3 && s.chars().all(|c| c.is_ascii_lowercase() || c == '\'')
                || (s != "I" && s != "A" && plain == "a") || matches!(plain.as_str(), "it" | "he" | "she" | "we" | "us" | "me" | "who" | "one" | "all" | "two" | "our" | "its" | "his" | "her" | "the" | "an" | "this" | "that" | "each" | "here" | "they" | "what" | "how" | "why" | "so" | "to" | "not" | "new" | "now" | "x-ray");
            if word || !s.chars().any(char::is_alphabetic) || !seen.insert(s.to_string()) { continue }
            let means = m[3].split(" and ").next().unwrap_or("").trim().to_string();
            let quote = m[0].trim_start_matches([' ', '(', ',']).chars().take(160).collect::<String>();
            out.push(json!({"symbol": s, "meaning": means, "page": p + 1, "quote": quote}));
        }
    }
    out
}

pub fn all(app: &App, p: &Paper) -> Result<Value> {
    let ai = db::extra(&app.db(), p.id, "symbols")?;
    let (mode, list) = match &ai { Some(v) => ("ai", v["symbols"].clone()), None => ("rules", json!(symbols(&p.pages))) };
    Ok(json!({"abbreviations": abbreviations(&p.pages), "symbols": list, "mode": mode, "model": ai.as_ref().map(|v| &v["model"]), "whole": ai.as_ref().map(|v| &v["whole"]), "ai": app.settings().ai_ready()}))
}

/// Have the model list the symbols. The page comes from the quote, which must be in the PDF.
pub async fn symbols_ai(app: &App, p: &Paper) -> Result<Value> {
    if p.text_chars < 500 { bail!("The text of this PDF can't be read, so there is nothing to look through") }
    let schema = json!({"type": "object", "additionalProperties": false, "required": ["symbols"], "properties": {"symbols": {"type": "array", "items": {"type": "object", "additionalProperties": false,
        "required": ["symbol", "meaning", "quote"], "properties": {"symbol": {"type": "string"}, "meaning": {"type": "string"}, "quote": {"type": "string"}}}}}});
    let (text, whole) = context(app, p, &["where denotes represents let be the number of", "notation symbol variable parameter equation defined as", "set function vector matrix probability"], app.settings().context_chars)?;
    let raw = llm::json(app, &Prompt {
        rules: format!("You make a list of the mathematical symbols and variables a research paper uses, for someone reading it. {DATA_RULE}\n\
            List each symbol the paper defines or uses with a fixed meaning, in the order it first appears, at most 80. Leave out abbreviations made of words, units, and symbols everyone knows, such as + or =.\n\
            - symbol: as plain text with Unicode where possible, such as α, x_i or R²\n- meaning: a short phrase in plain English, with the unit if one is given\n\
            - quote: 4 to 30 words copied exactly from where the paper explains it. Never reword it. Leave it empty if the paper doesn't explain the symbol.\n\
            Text taken from a PDF often garbles formulas, so rely on the sentences around them. Return an empty list if there are no symbols."),
        paper: format!("<paper title=\"{}\">\n{text}</paper>", p.work.title.replace('"', "'")),
        messages: vec![("user".into(), "List the symbols.".into())],
        image: None,
    }, &schema).await?;
    let find = textscan::Finder::new(&p.pages);
    let list: Vec<Value> = raw["symbols"].as_array().into_iter().flatten().filter(|s| ["symbol", "meaning"].iter().all(|k| s[k].as_str().is_some_and(|t| !t.trim().is_empty())))
        .map(|s| { let q = s["quote"].as_str().unwrap_or(""); json!({"symbol": s["symbol"], "meaning": s["meaning"], "quote": q, "page": find.page(q)}) }).collect();
    db::set_extra(&app.db(), p.id, "symbols", &json!({"symbols": list, "model": app.settings().model, "whole": whole}))?;
    all(app, p)
}

/// The paper's abbreviations that appear in a passage.
pub fn within(pages: &[String], passage: &str) -> Vec<Abbreviation> {
    let words: HashSet<&str> = passage.split(|c: char| c.is_whitespace() || "(),;:[]\"“”".contains(c)).map(|w| single(w.trim_end_matches('.'))).collect();
    abbreviations(pages).into_iter().filter(|a| words.contains(a.short.as_str())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn pages() -> Vec<String> {
        vec!["We study just-in-time (JIT) compilers. Convolutional neural net-\nworks (CNNs) are common (Smith 2010). A CNN is fast.\nWe use the JIT (see Section 2) and SMT (satisfiability modulo theories) here (NASA).".into(),
            "The score is S = n / k, where n is the number of traces and pos is the length of a loop. where it is the best. Here σ denotes the standard deviation. JIT again; JITs.\nReferences\n[1] Some Other Thing (SOT). 2000.".into()]
    }
    #[test]
    fn abbreviations_with_page_and_use() {
        let a = abbreviations(&pages());
        let short: Vec<(&str, &str, usize, usize)> = a.iter().map(|a| (a.short.as_str(), a.long.as_str(), a.page, a.uses)).collect();
        assert_eq!(short, [("CNN", "Convolutional neural networks", 1, 2), ("JIT", "just-in-time", 1, 4), ("SMT", "satisfiability modulo theories", 1, 1)]);
        assert_eq!(a[1].quote, "just-in-time (JIT)");
        assert!(textscan::Finder::new(&pages()).page(&a[0].quote).is_some());
        assert_eq!(within(&pages(), "Our CNNs beat it.").len(), 1);
        // Letters that aren't plain ASCII must not break the matching.
        assert_eq!(abbreviations(&["Die Künstliche Intelligenz (KI) und das Österreichische Institut (ÖI).".into()]).len(), 2);
    }
    #[test]
    fn symbols_by_their_wording() {
        let s = symbols(&pages());
        let short: Vec<(&str, &str)> = s.iter().map(|s| (s["symbol"].as_str().unwrap(), s["meaning"].as_str().unwrap())).collect();
        assert_eq!(short, [("n", "the number of traces"), ("pos", "the length of a loop"), ("σ", "the standard deviation")]);
        assert_eq!(s[0]["page"], 2);
    }
}
