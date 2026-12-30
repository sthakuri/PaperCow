//! The figures and tables of a paper, found by their captions.

use regex::Regex;
use serde::Serialize;
use std::sync::LazyLock;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Item {
    /// "figure", "table" or "other" (algorithms, listings, schemes).
    pub kind: &'static str,
    /// As printed, such as "Fig. 3".
    pub label: String,
    pub caption: String,
    pub page: usize,
    /// The caption's first line, for finding it in the PDF.
    pub quote: String,
}

static CAPTION: LazyLock<Regex> = LazyLock::new(|| Regex::new(
    r"^((?:((?i:supplementary|supplemental|extended data|appendix))\s+)?(Figure|FIGURE|Fig|FIG|Table|TABLE|Tab|TAB|Algorithm|ALGORITHM|Listing|LISTING|Scheme|SCHEME|Chart|Exhibit)\.?\s*([A-Z]{0,2}[.-]?\d{1,3}(?:[.-]\d{1,3})?|[IVXL]{1,6}))(?:\s*([.:|—–])\s*|\s+|$)(.*)$").unwrap());

fn kind(word: &str) -> &'static str {
    match word.to_lowercase().as_str() { "figure" | "fig" | "chart" => "figure", "table" | "tab" => "table", _ => "other" }
}

/// How much a line looks like the start of a caption, and not like a sentence that happens to start with "Figure 3".
fn weight(sep: &str, rest: &str, before: Option<&str>) -> i32 {
    let first = rest.chars().next();
    let mut n = match sep { ":" | "|" | "—" | "–" => 4, "." => 2, _ if rest.is_empty() => 1, _ if first.is_some_and(char::is_uppercase) => 1, _ => return 0 };
    if sep == "." && first.is_some_and(char::is_lowercase) { n -= 2 }
    // "... as shown in" on the line above.
    match before.map(str::trim_end) {
        None | Some("") => n += 1,
        Some(b) if b.ends_with(['.', ':', '?', '!']) => n += 1,
        Some(b) if b.ends_with([',', '(', ';']) || b.rsplit(' ').next().is_some_and(|w| matches!(w, "in" | "see" | "and" | "of" | "to" | "from" | "the" | "by" | "with" | "or" | "both" | "at")) => n -= 3,
        _ => {}
    }
    n
}

fn mostly_words(l: &str) -> bool {
    let (mut a, mut n) = (0, 0);
    for c in l.chars().filter(|c| !c.is_whitespace()) { n += 1; a += c.is_alphabetic() as usize; }
    a * 10 >= n * 7
}

pub fn list(pages: &[String]) -> Vec<Item> {
    let mut found: Vec<(i32, (String, String), Item)> = vec![];
    for (p, text) in pages.iter().enumerate() {
        let lines: Vec<&str> = text.lines().map(str::trim).collect();
        for (i, l) in lines.iter().enumerate() {
            let Some(m) = CAPTION.captures(l) else { continue };
            let (sep, rest) = (m.get(5).map_or("", |x| x.as_str()), m[6].trim());
            let n = weight(sep, rest, i.checked_sub(1).map(|b| lines[b]));
            if n <= 0 { continue }
            let kind = kind(&m[3]);
            let mut caption = rest.to_string();
            let width = l.chars().count();
            for next in lines.iter().skip(i + 1).take(12) {
                let len = next.chars().count();
                if next.is_empty() || caption.len() > 700 || CAPTION.is_match(next) || (!caption.is_empty() && !mostly_words(next)) { break }
                // A finished sentence and then: the table's own rows, a much longer line of body text, or the end of the caption's last, short line.
                let done = caption.ends_with(['.', '?', '!']);
                if !caption.is_empty() && kind == "table" && (done || len * 2 < width) { break }
                let last = lines.iter().skip(i).take_while(|x| *x != next).last().map_or(width, |x| x.chars().count());
                if done && (last * 10 < width * 8 || len * 10 > width * 13) { break }
                if caption.ends_with('-') && next.starts_with(char::is_lowercase) { caption.pop(); } else if !caption.is_empty() { caption.push(' ') }
                caption += next;
            }
            let short: String = if caption.chars().count() > 500 { caption.chars().take(500).collect::<String>() + "…" } else { caption };
            let key = (m.get(2).map_or("", |x| x.as_str()).to_lowercase() + kind, m[4].to_string());
            let item = Item { kind, label: m[1].split_whitespace().collect::<Vec<_>>().join(" "), caption: short, page: p + 1, quote: l.to_string() };
            match found.iter_mut().find(|f| f.1 == key) {
                Some(f) if n > f.0 => *f = (n, key, item),
                Some(_) => {}
                None => found.push((n, key, item)),
            }
        }
    }
    let mut out: Vec<Item> = found.into_iter().map(|f| f.2).collect();
    out.sort_by_key(|i| i.page);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn finds_captions_but_not_mentions() {
        let l = list(&["The design is shown in\nFigure 1. It has two parts that work together.\nFigure 2 shows the rest.\nFigure 1: Overview of the sys-\ntem and its parts.\n\nBody text goes on here.".into(),
            "Table 1. Speedups over the baseline.\nProgram 1.0 2.9 3.1\nfannkuch 2.0 4.9 1.1\nFIG. 2 | Memory use by program\nTABLE II\nPARTICIPANTS BY COUNTRY\nGermany 12 40%\nSupplementary Table 1: More numbers".into()]);
        let short: Vec<(&str, &str, &str, usize)> = l.iter().map(|i| (i.kind, i.label.as_str(), i.caption.as_str(), i.page)).collect();
        assert_eq!(short, [("figure", "Figure 1", "Overview of the system and its parts.", 1), ("table", "Table 1", "Speedups over the baseline.", 2),
            ("figure", "FIG. 2", "Memory use by program", 2), ("table", "TABLE II", "PARTICIPANTS BY COUNTRY", 2), ("table", "Supplementary Table 1", "More numbers", 2)]);
        assert_eq!(l[0].quote, "Figure 1: Overview of the sys-");
    }
}
