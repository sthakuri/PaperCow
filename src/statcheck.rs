//! Checks the statistics a paper prints, with no AI. Like statcheck, it
//! recomputes the p-value of every test result written out in the text, such
//! as "t(28) = 2.20, p = .04". Like the GRIM test, it checks that means of
//! whole-number data are possible for the sample size given.
//! A mismatch is often a typo, but it is worth a second look.

use crate::textscan;
use regex::Regex;
use serde::Serialize;
use serde_json::{Value, json};
use std::{f64::consts::PI, sync::LazyLock};

const ALPHA: f64 = 0.05;

static TEST: LazyLock<Regex> = LazyLock::new(|| Regex::new(
    r"(?x)
    (?P<test>\b[tFrzZ]\b|χ\s?2|χ²|\bX\s?2\b|\b[Cc]hi[-\x20]?(?:square[ds]?|2))
    \s*(?:\(\s*(?P<df1>\d+(?:\.\d+)?)\s*(?:,\s*(?P<df2>\d+(?:\.\d+)?))?\s*(?:,\s*[Nn]\s*=\s*[\d,]+\s*)?\))?
    \s*=\s*(?P<stat>-?\s?\d*\.?\d+)
    \s*[,;]\s*(?:\bp\b|\bP\b)\s*(?P<op><=|>=|<|>|=|≤|≥)\s*(?P<p>0?\.\d+|[01](?:\.\d+)?)",
).unwrap());
static MEAN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bM\s*=\s*(\d{1,3}\.\d{1,2})\b").unwrap());
static SIZE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b[Nn]\s*=\s*(\d{1,3})\b").unwrap());
static ONE_TAILED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bone[- ](?:tailed|sided)\b|\bdirectional\b").unwrap());

#[derive(Debug, Serialize, PartialEq)]
pub struct TestResult {
    /// As printed, tidied: "t(28) = 2.20, p < .01".
    pub printed: String,
    /// The words as they are in the PDF, for finding them there.
    pub quote: String,
    pub page: usize,
    pub reported: String,
    pub computed: String,
    /// "ok", "inconsistent", or "decision" when the mismatch changes whether the result is significant at .05.
    pub verdict: &'static str,
    pub note: String,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct Mean {
    pub printed: String,
    pub page: usize,
    pub mean: String,
    pub n: u32,
}

/// The p-value check and the GRIM check for a whole paper.
pub fn check(pages: &[String]) -> Value {
    let (mut tests, mut means, mut checked) = (vec![], vec![], 0);
    for (i, raw) in textscan::body(pages).iter().enumerate() {
        let text = tidy(raw);
        tests.extend(tests_in(&text, i + 1));
        let (n, bad) = grim_in(&text, i + 1);
        checked += n;
        means.extend(bad);
    }
    let bad = tests.iter().filter(|t| t.verdict != "ok").count();
    let decision = tests.iter().filter(|t| t.verdict == "decision").count();
    // Problems first; the rest keeps the paper's order.
    tests.sort_by_key(|t| (t.verdict == "ok", t.verdict != "decision"));
    json!({"tests": tests, "inconsistent": bad, "decision": decision,
           "grim": {"checked": checked, "impossible": means}})
}

/// One line per page, with the characters PDFs use for minus and Greek letters made plain.
fn tidy(page: &str) -> String {
    page.lines().map(str::trim).collect::<Vec<_>>().join(" ")
        .replace(['\u{2212}', '\u{2013}'], "-")
        .replace("\u{00a0}", " ")
}

/// The text around a match, `pad` bytes each way, kept to whole characters.
fn near(text: &str, start: usize, end: usize, pad: usize) -> &str {
    let (mut a, mut b) = (start.saturating_sub(pad), (end + pad).min(text.len()));
    while !text.is_char_boundary(a) { a -= 1 }
    while !text.is_char_boundary(b) { b += 1 }
    &text[a..b]
}

fn decimals(s: &str) -> i32 { s.split_once('.').map_or(0, |(_, d)| d.len() as i32) }

fn fmt_p(p: f64) -> String {
    if p < 0.001 { return "p < .001".into() }
    let s = format!("{p:.3}");
    format!("p = {}", s.strip_prefix('0').unwrap_or(&s))
}

fn tests_in(text: &str, page: usize) -> Vec<TestResult> {
    let mut out = vec![];
    for c in TEST.captures_iter(text) {
        let test = c["test"].to_string();
        let kind = match test.chars().next() {
            Some('t') => 't', Some('F') => 'F', Some('r') => 'r', Some('z' | 'Z') => 'z', _ => 'c',
        };
        let num = |k: &str| c.name(k).and_then(|m| m.as_str().parse::<f64>().ok());
        let (df1, df2) = (num("df1"), num("df2"));
        // Each test needs its degrees of freedom; F needs two.
        let ok = match kind { 'F' => df1.is_some() && df2.is_some(), 'z' => df2.is_none(), _ => df1.is_some() && df2.is_none() };
        if !ok { continue }
        let stat_s = c["stat"].replace(' ', "");
        let Ok(stat) = stat_s.parse::<f64>() else { continue };
        let Ok(rp) = c["p"].parse::<f64>() else { continue };
        if !(0.0..=1.0).contains(&rp) || (kind == 'r' && stat.abs() > 1.0) || (matches!(kind, 'F' | 'c') && stat < 0.0) { continue }
        let op = match &c["op"] { "≤" | "<=" => "<", "≥" | ">=" => ">", o => o }.to_string();

        // The printed statistic was rounded, so the true one lies in a small range.
        let half = 0.5 * 10f64.powi(-decimals(&stat_s));
        let (lo_s, hi_s) = ((stat.abs() - half).max(0.0), stat.abs() + half);
        let p_at = |x: f64| p_value(kind, df1.unwrap_or(0.0), df2.unwrap_or(0.0), x);
        let (Some(p_min), Some(p_max), Some(p_mid)) = (p_at(hi_s), p_at(lo_s), p_at(stat.abs())) else { continue };
        let fits = |lo: f64, hi: f64| match op.as_str() {
            "<" => lo < rp,
            ">" => hi > rp,
            _ => { let h = 0.5 * 10f64.powi(-decimals(&c["p"])); lo <= rp + h && hi >= rp - h }
        };
        let df = match (df1, df2) { (Some(a), Some(b)) => format!("({a}, {b})"), (Some(a), None) => format!("({a})"), _ => String::new() };
        let name = match kind { 'c' => "χ²".to_string(), k => k.to_string() };
        let mut r = TestResult {
            printed: format!("{name}{df} = {stat_s}, p {op} {}", &c["p"]), quote: c[0].to_string(), page,
            reported: format!("p {op} {}", &c["p"]), computed: fmt_p(p_mid), verdict: "ok", note: String::new(),
        };
        if !fits(p_min, p_max) {
            let all = c.get(0).unwrap();
            if kind != 'F' && kind != 'c' && ONE_TAILED.is_match(near(text, all.start(), all.end(), 300)) && fits(p_min / 2.0, p_max / 2.0) {
                r.note = "Matches as a one-tailed test, which the text mentions.".into();
            } else {
                // Significance as reported against as recomputed. "p = .05" is left alone: either reading is common.
                let said_sig = match op.as_str() { "<" => rp <= ALPHA, "=" => rp < ALPHA, _ => false };
                let said_not = match op.as_str() { ">" => rp >= ALPHA, "=" => rp > ALPHA, _ => false };
                let flips = (said_sig && p_min >= ALPHA) || (said_not && p_max < ALPHA);
                r.verdict = if flips { "decision" } else { "inconsistent" };
                r.note = if flips {
                    format!("The recomputed p-value is {} .05, so the result is {} significant.", if said_sig { "above" } else { "below" }, if said_sig { "not" } else { "in fact" })
                } else { "The p-value does not match the test statistic.".into() };
            }
        }
        out.push(r);
    }
    out
}

/// Means of whole-number data come in steps of 1/n. Returns (means checked, impossible ones).
fn grim_in(text: &str, page: usize) -> (usize, Vec<Mean>) {
    let (mut checked, mut bad) = (0, vec![]);
    for m in MEAN.captures_iter(text) {
        let at = m.get(0).unwrap();
        // The sample size must be close by, and unambiguous.
        let window = near(text, at.start(), at.end(), 160);
        let mut ns: Vec<u32> = SIZE.captures_iter(window).filter_map(|c| c[1].parse().ok()).collect();
        ns.dedup();
        let [n] = ns[..] else { continue };
        let d = decimals(&m[1]);
        // With n of 10^d or more, every mean is possible.
        if n == 0 || n as f64 >= 10f64.powi(d) { continue }
        let mean: f64 = m[1].parse().unwrap();
        checked += 1;
        let step = 0.5 * 10f64.powi(-d) + 1e-9;
        let k = (mean * n as f64).round();
        let possible = [k - 1.0, k, k + 1.0].iter().any(|k| (k / n as f64 - mean).abs() <= step);
        if !possible { bad.push(Mean { printed: window.trim().to_string(), page, mean: m[1].to_string(), n }) }
    }
    (checked, bad)
}

/// Two-tailed for t, r and z; upper tail for F and χ².
pub fn p_value(kind: char, df1: f64, df2: f64, x: f64) -> Option<f64> {
    let t_test = |t: f64, df: f64| (df > 0.0).then(|| ibeta(df / (df + t * t), df / 2.0, 0.5));
    match kind {
        't' => t_test(x, df1),
        'r' => {
            let r = x.min(0.999_999_9);
            t_test(r * (df1 / (1.0 - r * r)).sqrt(), df1)
        }
        'F' => (df1 > 0.0 && df2 > 0.0).then(|| ibeta(df2 / (df2 + df1 * x), df2 / 2.0, df1 / 2.0)),
        'c' => (df1 > 0.0).then(|| gamma_q(df1 / 2.0, x / 2.0)),
        'z' => Some(gamma_q(0.5, x * x / 2.0)),
        _ => None,
    }
}

pub fn ln_gamma(x: f64) -> f64 {
    const G: [f64; 9] = [0.999_999_999_999_809_9, 676.520_368_121_885_1, -1_259.139_216_722_402_8, 771.323_428_777_653_1,
        -176.615_029_162_140_6, 12.507_343_278_686_905, -0.138_571_095_265_720_12, 9.984_369_578_019_572e-6, 1.505_632_735_149_311_6e-7];
    if x < 0.5 { return (PI / (PI * x).sin()).ln() - ln_gamma(1.0 - x) }
    let x = x - 1.0;
    let t = x + 7.5;
    let a = G.iter().enumerate().skip(1).fold(G[0], |a, (i, g)| a + g / (x + i as f64));
    0.5 * (2.0 * PI).ln() + (x + 0.5) * t.ln() - t + a.ln()
}

const TINY: f64 = 1e-300;
fn nz(v: f64) -> f64 { if v.abs() < TINY { TINY } else { v } }

/// Regularized incomplete beta function I_x(a, b).
fn ibeta(x: f64, a: f64, b: f64) -> f64 {
    if x <= 0.0 { return 0.0 }
    if x >= 1.0 { return 1.0 }
    let front = (ln_gamma(a + b) - ln_gamma(a) - ln_gamma(b) + a * x.ln() + b * (1.0 - x).ln()).exp();
    if x < (a + 1.0) / (a + b + 2.0) { front * beta_cf(a, b, x) / a } else { 1.0 - front * beta_cf(b, a, 1.0 - x) / b }
}

fn beta_cf(a: f64, b: f64, x: f64) -> f64 {
    let (mut c, mut d) = (1.0, 1.0 / nz(1.0 - (a + b) * x / (a + 1.0)));
    let mut h = d;
    for m in 1..400 {
        let m = m as f64;
        let e = m * (b - m) * x / ((a - 1.0 + 2.0 * m) * (a + 2.0 * m));
        d = 1.0 / nz(1.0 + e * d);
        c = nz(1.0 + e / c);
        h *= d * c;
        let o = -(a + m) * (a + b + m) * x / ((a + 2.0 * m) * (a + 1.0 + 2.0 * m));
        d = 1.0 / nz(1.0 + o * d);
        c = nz(1.0 + o / c);
        let del = d * c;
        h *= del;
        if (del - 1.0).abs() < 1e-14 { break }
    }
    h
}

/// Upper regularized gamma function Q(a, x).
fn gamma_q(a: f64, x: f64) -> f64 {
    if x <= 0.0 { return 1.0 }
    let front = (-x + a * x.ln() - ln_gamma(a)).exp();
    if x < a + 1.0 {
        let (mut ap, mut sum) = (a, 1.0 / a);
        let mut del = sum;
        for _ in 0..1000 {
            ap += 1.0;
            del *= x / ap;
            sum += del;
            if del.abs() < sum.abs() * 1e-15 { break }
        }
        1.0 - sum * front
    } else {
        let mut b = x + 1.0 - a;
        let (mut c, mut d) = (1.0 / TINY, 1.0 / b);
        let mut h = d;
        for i in 1..1000 {
            let an = -(i as f64) * (i as f64 - a);
            b += 2.0;
            d = 1.0 / nz(an * d + b);
            c = nz(b + an / c);
            let del = d * c;
            h *= del;
            if (del - 1.0).abs() < 1e-15 { break }
        }
        front * h
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn close(a: Option<f64>, b: f64) { let a = a.unwrap(); assert!((a - b).abs() < 5e-4, "{a} vs {b}") }
    #[test]
    fn p_values_match_the_tables() {
        close(p_value('t', 10.0, 0.0, 2.228), 0.05);
        close(p_value('F', 1.0, 10.0, 4.965), 0.05);
        close(p_value('F', 3.0, 40.0, 2.839), 0.05);
        close(p_value('c', 1.0, 0.0, 3.841), 0.05);
        close(p_value('c', 10.0, 0.0, 18.307), 0.05);
        close(p_value('z', 0.0, 0.0, 1.96), 0.05);
        close(p_value('r', 10.0, 0.0, 0.576), 0.05);
        close(p_value('t', 100.0, 0.0, 0.0), 1.0);
    }
    #[test]
    fn finds_mismatches_and_wrong_conclusions() {
        let page = "As predicted, the effect was clear, t(28) = 2.20, p = .036. It held for women,\nF(1, 24) = 4.26, p = .05, \
            but a typo gives t(25) = 2.20, p < .01 and a flipped result gives χ2(1) = 2.10, p < .05. \
            Correlations: r(48) = .30, p = .034; z = −1.96, p = .05.";
        let r = tests_in(&tidy(page), 3);
        let v: Vec<_> = r.iter().map(|t| (t.printed.as_str(), t.verdict)).collect();
        assert_eq!(v, [("t(28) = 2.20, p = .036", "ok"), ("F(1, 24) = 4.26, p = .05", "ok"), ("t(25) = 2.20, p < .01", "inconsistent"),
            ("χ²(1) = 2.10, p < .05", "decision"), ("r(48) = .30, p = .034", "ok"), ("z = -1.96, p = .05", "ok")]);
        assert_eq!(r[3].computed, "p = .147");
        assert_eq!(r[0].page, 3);
    }
    #[test]
    fn one_tailed_tests_are_allowed_when_the_text_says_so() {
        let r = tests_in("With a one-tailed test, t(20) = 1.80, p = .04.", 1);
        assert_eq!(r[0].verdict, "ok");
        assert!(r[0].note.contains("one-tailed"));
    }
    #[test]
    fn grim_spots_impossible_means() {
        // With 10 people, a mean of whole numbers ends in .x0; 3.47 can't happen.
        let (n, bad) = grim_in("Ratings (N = 10) averaged M = 3.47, SD = 1.2. Elsewhere M = 3.40 for n = 10.", 2);
        assert_eq!(n, 2);
        assert_eq!(bad.len(), 1);
        assert_eq!((bad[0].mean.as_str(), bad[0].n), ("3.47", 10));
        // Large samples can't be checked this way.
        assert_eq!(grim_in("M = 3.47 with N = 250", 1).0, 0);
    }
    #[test]
    fn ignores_things_that_only_look_like_tests() {
        assert!(tests_in("a t-test was used; at(3) = 4, p = .5 is code", 1).is_empty());
        assert!(tests_in("F = 3.2, p = .04", 1).is_empty(), "F needs both degrees of freedom");
    }
}
