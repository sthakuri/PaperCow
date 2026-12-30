//! Meta-analysis of the studies in a systematic review: effect sizes from what
//! each paper reports, pooled results, and the checks that go with them.
//! Inverse-variance methods throughout, following the Cochrane Handbook.

use crate::{model::Work, review, statcheck::{ln_gamma, p_value}};
use anyhow::{Result, anyhow, bail};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};

const Z: f64 = 1.959_963_984_540_054;

// ---- what can be pooled ----

/// The scale studies are pooled on, and how to get back from it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Scale { Plain, Log, Logit, Fisher }
impl Scale {
    pub fn show(self, y: f64) -> f64 {
        match self { Scale::Plain => y, Scale::Log => y.exp(), Scale::Logit => 100.0 / (1.0 + (-y).exp()), Scale::Fisher => y.tanh() }
    }
    fn of(self, x: f64) -> f64 {
        match self { Scale::Plain => x, Scale::Log => x.ln(), Scale::Logit => (x / (100.0 - x)).ln(), Scale::Fisher => x.atanh() }
    }
    /// The value that means "no effect", on the pooled scale.
    fn null(self) -> Option<f64> { (self != Scale::Logit).then_some(0.0) }
}

pub struct Measure { pub id: &'static str, pub name: &'static str, pub scale: Scale, pub help: &'static str, pub fields: &'static [Field] }
/// (key, label, group it belongs to: 1, 2, or 0 for none)
type Field = (&'static str, &'static str, u8);

const EVENTS: &[Field] = &[("e1", "Events", 1), ("n1", "Total", 1), ("e2", "Events", 2), ("n2", "Total", 2)];
const MEANS: &[Field] = &[("m1", "Mean", 1), ("sd1", "SD", 1), ("n1", "Total", 1), ("m2", "Mean", 2), ("sd2", "SD", 2), ("n2", "Total", 2)];
pub const MEASURES: &[Measure] = &[
    Measure { id: "RR", name: "Risk ratio", scale: Scale::Log, help: "Two groups, and how many people in each had the event.", fields: EVENTS },
    Measure { id: "OR", name: "Odds ratio", scale: Scale::Log, help: "Two groups, and how many people in each had the event.", fields: EVENTS },
    Measure { id: "RD", name: "Risk difference", scale: Scale::Plain, help: "Two groups, and how many people in each had the event.", fields: EVENTS },
    Measure { id: "MD", name: "Mean difference", scale: Scale::Plain, help: "Two groups measured on the same scale in every study. If a paper gives the standard error, SD = SE × √n.", fields: MEANS },
    Measure { id: "SMD", name: "Standardized mean difference", scale: Scale::Plain, help: "Two groups measured on different scales, such as several questionnaires. This is Hedges’ g. If a paper gives the standard error, SD = SE × √n.", fields: MEANS },
    Measure { id: "HR", name: "Hazard ratio or other ratio", scale: Scale::Log, help: "Ratios as the papers report them, with their 95% confidence intervals: hazard ratios, or adjusted odds, risk or rate ratios. Don’t mix kinds.", fields: &[("est", "Ratio", 0), ("lo", "95% CI from", 0), ("hi", "to", 0)] },
    Measure { id: "GEN", name: "Other difference or estimate", scale: Scale::Plain, help: "Any estimate as the papers report it, such as a regression coefficient, with its 95% confidence interval or its standard error.", fields: &[("est", "Estimate", 0), ("lo", "95% CI from", 0), ("hi", "to", 0), ("se", "or SE", 0)] },
    Measure { id: "COR", name: "Correlation", scale: Scale::Fisher, help: "Pearson’s r and the number of people. Pooled after Fisher’s z transformation.", fields: &[("r", "r", 0), ("n", "Total", 0)] },
    Measure { id: "PR", name: "Proportion or prevalence", scale: Scale::Logit, help: "One group, and how many people in it had the event. Pooled on the logit scale.", fields: &[("e", "Events", 0), ("n", "Total", 0)] },
];
fn measure(id: &str) -> Result<&'static Measure> { MEASURES.iter().find(|m| m.id == id).ok_or_else(|| anyhow!("Unknown kind of result")) }

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(default)]
pub struct Row {
    /// The record in the review, when the study came from there.
    pub item: Option<i64>,
    pub label: String,
    pub subgroup: String,
    /// Left out of the pooled result, but kept in the table.
    pub skip: bool,
    pub v: BTreeMap<String, f64>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Analysis {
    pub name: String,
    pub measure: String,
    /// "random" or "common".
    pub model: String,
    /// "REML" or "DL".
    pub tau: String,
    /// "hk" or "wald".
    pub ci: String,
    pub group1: String,
    pub group2: String,
    pub left: String,
    pub right: String,
    pub rows: Vec<Row>,
}
impl Default for Analysis {
    fn default() -> Self {
        let s = String::from;
        Analysis { name: s(""), measure: s("RR"), model: s("random"), tau: s("REML"), ci: s("hk"), group1: s("Intervention"), group2: s("Control"), left: s(""), right: s(""), rows: vec![] }
    }
}

// ---- one study ----

/// Effect and variance on the pooled scale, and a remark about how it was worked out.
/// `Ok(None)` while numbers are still missing.
fn effect(id: &str, v: &BTreeMap<String, f64>) -> std::result::Result<Option<(f64, f64, &'static str)>, String> {
    let g = |k: &str| v.get(k).copied();
    let fail = |s: &str| Err(s.to_string());
    let zero = "A count is zero, so 0.5 was added to each count of this study.";
    let out = match id {
        "RR" | "OR" | "RD" => {
            let (Some(a), Some(n1), Some(c), Some(n2)) = (g("e1"), g("n1"), g("e2"), g("n2")) else { return Ok(None) };
            if a < 0.0 || c < 0.0 || n1 <= 0.0 || n2 <= 0.0 { return fail("Counts can’t be negative, and totals must be above zero.") }
            if a > n1 || c > n2 { return fail("There are more events than people.") }
            let (b, d) = (n1 - a, n2 - c);
            if id != "RD" && a == 0.0 && c == 0.0 { return fail("Nobody in either group had the event, so this study says nothing about the ratio. It is left out.") }
            if id == "OR" && b == 0.0 && d == 0.0 { return fail("Everybody in both groups had the event, so this study says nothing about the ratio. It is left out.") }
            let fix = a == 0.0 || b == 0.0 || c == 0.0 || d == 0.0;
            let k = if fix { 0.5 } else { 0.0 };
            let (a, b, c, d) = (a + k, b + k, c + k, d + k);
            let (n1, n2) = (a + b, c + d);
            let (y, var) = match id {
                "RR" => ((a / n1 / (c / n2)).ln(), 1.0 / a - 1.0 / n1 + 1.0 / c - 1.0 / n2),
                "OR" => ((a * d / (b * c)).ln(), 1.0 / a + 1.0 / b + 1.0 / c + 1.0 / d),
                _ => (a / n1 - c / n2, a * b / n1.powi(3) + c * d / n2.powi(3)),
            };
            (y, var, if fix { zero } else { "" })
        }
        "MD" | "SMD" => {
            let (Some(m1), Some(s1), Some(n1), Some(m2), Some(s2), Some(n2)) = (g("m1"), g("sd1"), g("n1"), g("m2"), g("sd2"), g("n2")) else { return Ok(None) };
            if s1 <= 0.0 || s2 <= 0.0 { return fail("Standard deviations must be above zero.") }
            if n1 < 2.0 || n2 < 2.0 { return fail("Each group needs at least two people.") }
            if id == "MD" { (m1 - m2, s1 * s1 / n1 + s2 * s2 / n2, "") } else {
                let df = n1 + n2 - 2.0;
                let d = (m1 - m2) / (((n1 - 1.0) * s1 * s1 + (n2 - 1.0) * s2 * s2) / df).sqrt();
                let j = (ln_gamma(df / 2.0) - 0.5 * (df / 2.0).ln() - ln_gamma((df - 1.0) / 2.0)).exp();
                let y = j * d;
                (y, 1.0 / n1 + 1.0 / n2 + y * y / (2.0 * (n1 + n2)), "")
            }
        }
        "HR" | "GEN" => {
            let Some(est) = g("est") else { return Ok(None) };
            let log = id == "HR";
            match (g("lo"), g("hi"), g("se")) {
                (Some(lo), Some(hi), _) => {
                    if log && (est <= 0.0 || lo <= 0.0) { return fail("Ratios and their limits must be above zero. If the paper gives logarithms, convert them first.") }
                    if hi <= lo { return fail("The upper limit must be above the lower one.") }
                    if est < lo || est > hi { return fail("The estimate lies outside its confidence interval.") }
                    let f = |x: f64| if log { x.ln() } else { x };
                    let (y, l, h) = (f(est), f(lo), f(hi));
                    let off = ((l + h) / 2.0 - y).abs() / ((h - l) / 2.0);
                    (y, ((h - l) / (2.0 * Z)).powi(2), if off > 0.2 { if log { "The estimate isn’t in the middle of its interval on the log scale. Check for a typing error." } else { "The estimate isn’t in the middle of its interval. Check for a typing error." } } else { "" })
                }
                (None, None, Some(se)) if !log => { if se <= 0.0 { return fail("The standard error must be above zero.") } (est, se * se, "") }
                _ => return Ok(None),
            }
        }
        "COR" => {
            let (Some(r), Some(n)) = (g("r"), g("n")) else { return Ok(None) };
            if r.abs() >= 1.0 { return fail("A correlation must be between −1 and 1.") }
            if n < 4.0 { return fail("At least four people are needed.") }
            (r.atanh(), 1.0 / (n - 3.0), "")
        }
        "PR" => {
            let (Some(e), Some(n)) = (g("e"), g("n")) else { return Ok(None) };
            if e < 0.0 || n <= 0.0 { return fail("Counts can’t be negative, and totals must be above zero.") }
            if e > n { return fail("There are more events than people.") }
            let fix = e == 0.0 || e == n;
            let k = if fix { 0.5 } else { 0.0 };
            let (a, b) = (e + k, n - e + k);
            ((a / b).ln(), 1.0 / a + 1.0 / b, if fix { "Nobody or everybody had the event, so 0.5 was added to both counts of this study." } else { "" })
        }
        _ => return fail("Unknown kind of result"),
    };
    if !out.0.is_finite() || !out.1.is_finite() || out.1 <= 0.0 { return fail("No effect can be worked out from these numbers.") }
    Ok(Some(out))
}

fn people(v: &BTreeMap<String, f64>, fields: &[Field]) -> f64 { fields.iter().filter(|f| matches!(f.0, "n1" | "n2" | "n")).filter_map(|f| v.get(f.0)).sum() }

// ---- pooling ----

#[derive(Clone, Debug, Serialize)]
pub struct Pool {
    pub k: usize,
    pub est: f64,
    /// The usual standard error, before any Hartung-Knapp adjustment.
    pub se: f64,
    pub lo: f64,
    pub hi: f64,
    pub p: f64,
    pub hk: bool,
    pub tau2: f64,
    pub q: f64,
    pub q_p: f64,
    pub i2: f64,
    /// Where the effect of a new, similar study would be expected to lie.
    pub predict: Option<(f64, f64)>,
}

/// The value that a t variable with `df` degrees of freedom exceeds in size 5% of the time.
fn t_crit(df: f64) -> f64 {
    let (mut lo, mut hi) = (0.0, 20.0);
    for _ in 0..200 {
        let m = (lo + hi) / 2.0;
        if p_value('t', df, 0.0, m).unwrap_or(0.0) > 0.05 { lo = m } else { hi = m }
    }
    (lo + hi) / 2.0
}

fn fit(y: &[f64], v: &[f64], t: f64) -> (f64, f64) {
    let (sw, swy) = y.iter().zip(v).fold((0.0, 0.0), |(a, b), (y, v)| (a + 1.0 / (v + t), b + y / (v + t)));
    (swy / sw, sw)
}
fn spread(y: &[f64], v: &[f64], t: f64, m: f64) -> f64 { y.iter().zip(v).map(|(y, v)| (y - m).powi(2) / (v + t)).sum() }

fn dl(y: &[f64], v: &[f64]) -> f64 {
    let (m, sw) = fit(y, v, 0.0);
    let sw2: f64 = v.iter().map(|v| v.powi(-2)).sum();
    ((spread(y, v, 0.0, m) - (y.len() - 1) as f64) / (sw - sw2 / sw)).max(0.0)
}
/// Restricted maximum likelihood by Fisher scoring. A step that would make the fit worse is halved.
fn reml(y: &[f64], v: &[f64]) -> f64 {
    let ll = |t: f64| { let (m, sw) = fit(y, v, t); -0.5 * (v.iter().map(|v| (v + t).ln()).sum::<f64>() + sw.ln() + spread(y, v, t, m)) };
    // The likelihood can have more than one peak, so start from the best of several places.
    let d = dl(y, v);
    let wide = y.iter().fold(0.0f64, |a, b| a.max((b - y[0]).powi(2)));
    let mut t = [0.0, d, wide / 64.0, wide / 16.0, wide / 4.0, wide].into_iter().max_by(|a, b| ll(*a).total_cmp(&ll(*b))).unwrap_or(d);
    for _ in 0..500 {
        let (m, s1) = fit(y, v, t);
        let (s2, s3) = v.iter().fold((0.0, 0.0), |(a, b), v| { let w = 1.0 / (v + t); (a + w * w, b + w * w * w) });
        let ypp: f64 = y.iter().zip(v).map(|(y, v)| ((y - m) / (v + t)).powi(2)).sum();
        let mut step = (ypp - (s1 - s2 / s1)) / (s2 - 2.0 * s3 / s1 + (s2 / s1).powi(2));
        let mut next = (t + step).max(0.0);
        while ll(next) < ll(t) && step.abs() > 1e-14 { step /= 2.0; next = (t + step).max(0.0) }
        let done = (next - t).abs() <= 1e-12 * (1.0 + t);
        t = next;
        if done { break }
    }
    t
}

pub fn pool(y: &[f64], v: &[f64], random: bool, use_reml: bool, hk: bool) -> Option<Pool> {
    let k = y.len();
    if k == 0 { return None }
    let df = (k - 1) as f64;
    let (m0, _) = fit(y, v, 0.0);
    let q = if k > 1 { spread(y, v, 0.0, m0) } else { 0.0 };
    let tau2 = if !random || k < 2 { 0.0 } else if use_reml { reml(y, v) } else { dl(y, v) };
    let (est, sw) = fit(y, v, tau2);
    let se = sw.powf(-0.5);
    // As the Cochrane Handbook advises, only with more than two studies that differ more than by chance:
    // otherwise the interval can come out too narrow, or uselessly wide.
    let hk = random && hk && k > 2 && tau2 > 0.0;
    let (half, p) = if hk {
        let s = se * (spread(y, v, tau2, est) / df).sqrt();
        (t_crit(df) * s, p_value('t', df, 0.0, (est / s).abs()))
    } else { (Z * se, p_value('z', 0.0, 0.0, (est / se).abs())) };
    let predict = (random && k > 2).then(|| { let h = t_crit(df - 1.0) * (tau2 + se * se).sqrt(); (est - h, est + h) });
    Some(Pool { k, est, se, lo: est - half, hi: est + half, p: p.unwrap_or(1.0), hk, tau2, q, q_p: if k > 1 { p_value('c', df, 0.0, q).unwrap_or(1.0) } else { 1.0 },
        i2: if q > df { (q - df) / q * 100.0 } else { 0.0 }, predict })
}

/// Egger's test: do smaller studies show different effects? Gives t and p.
fn egger(y: &[f64], v: &[f64]) -> Option<(f64, f64)> {
    let k = y.len() as f64;
    if k < 3.0 { return None }
    let (mut sw, mut sx, mut sy, mut sxx, mut sxy) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for (y, v) in y.iter().zip(v) { let (w, x) = (1.0 / v, v.sqrt()); sw += w; sx += w * x; sy += w * y; sxx += w * x * x; sxy += w * x * y }
    let det = sw * sxx - sx * sx;
    if det <= 1e-10 * sw * sxx { return None } // all studies are equally precise
    let b = (sw * sxy - sx * sy) / det;
    let a = (sy - b * sx) / sw;
    let s2 = y.iter().zip(v).map(|(y, v)| (y - a - b * v.sqrt()).powi(2) / v).sum::<f64>() / (k - 2.0);
    let t = b / (s2 * sw / det).sqrt();
    t.is_finite().then(|| (t, p_value('t', k - 2.0, 0.0, t.abs()).unwrap_or(1.0)))
}

// ---- the whole analysis ----

pub struct Study { pub row: usize, pub y: f64, pub v: f64, pub weight: f64 }
pub struct Group { pub name: String, pub studies: Vec<usize>, pub pool: Pool }
pub struct Outcome {
    pub m: &'static Measure,
    pub studies: Vec<Study>,
    /// (row, whether it keeps the study out, what is wrong)
    pub remarks: Vec<(usize, bool, String)>,
    pub pool: Option<Pool>,
    pub groups: Vec<Group>,
    /// Test for differences between subgroups: Q, degrees of freedom, p.
    pub between: Option<(f64, usize, f64)>,
    pub without: Vec<Pool>,
    pub egger: Option<(f64, f64)>,
    pub people: f64,
    places: usize,
}

pub fn run(a: &Analysis) -> Result<Outcome> {
    let m = measure(&a.measure)?;
    let (mut studies, mut remarks) = (vec![], vec![]);
    for (row, r) in a.rows.iter().enumerate() {
        match effect(m.id, &r.v) {
            Ok(Some((y, v, note))) => {
                if !note.is_empty() { remarks.push((row, false, note.to_string())) }
                if !r.skip { studies.push(Study { row, y, v, weight: 0.0 }) }
            }
            Ok(None) => {}
            Err(e) => remarks.push((row, true, e)),
        }
    }
    let of = |s: &[&Study]| {
        let (y, v): (Vec<f64>, Vec<f64>) = s.iter().map(|s| (s.y, s.v)).unzip();
        pool(&y, &v, a.model == "random", a.tau != "DL", a.ci != "wald")
    };
    let all: Vec<&Study> = studies.iter().collect();
    let whole = of(&all);
    let mut names: Vec<&str> = vec![];
    for s in &studies { let n = a.rows[s.row].subgroup.as_str(); if !names.contains(&n) { names.push(n) } }
    let mut groups = vec![];
    if names.len() > 1 {
        names.sort_by_key(|n| n.is_empty()); // studies without a subgroup go last
        for n in names {
            let ix: Vec<usize> = (0..studies.len()).filter(|i| a.rows[studies[*i].row].subgroup == n).collect();
            let some: Vec<&Study> = ix.iter().map(|i| &studies[*i]).collect();
            if let Some(p) = of(&some) { groups.push(Group { name: if n.is_empty() { "No subgroup given".into() } else { n.into() }, studies: ix, pool: p }) }
        }
    }
    let between = (groups.len() > 1).then(|| {
        let (y, v): (Vec<f64>, Vec<f64>) = groups.iter().map(|g| (g.pool.est, g.pool.se.powi(2))).unzip();
        let (mean, _) = fit(&y, &v, 0.0);
        let (q, df) = (spread(&y, &v, 0.0, mean), groups.len() - 1);
        (q, df, p_value('c', df as f64, 0.0, q).unwrap_or(1.0))
    });
    let without = if studies.len() > 2 { (0..studies.len()).filter_map(|i| of(&studies.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, s)| s).collect::<Vec<_>>())).collect() } else { vec![] };
    let (y, v): (Vec<f64>, Vec<f64>) = studies.iter().map(|s| (s.y, s.v)).unzip();
    // With few studies the test says next to nothing, so it isn't offered.
    let egger = if studies.len() >= 10 { egger(&y, &v) } else { None };
    let people = studies.iter().map(|s| people(&a.rows[s.row].v, m.fields)).sum();
    // Small differences need more decimals.
    let places = match (m.scale, studies.iter().map(|s| s.v.sqrt() * Z).fold(f64::INFINITY, f64::min)) { (Scale::Logit, _) => 1, (Scale::Plain, h) if h < 0.005 => 4, (Scale::Plain, h) if h < 0.05 => 3, _ => 2 };
    if let Some(p) = &whole {
        let total: f64 = studies.iter().map(|s| 1.0 / (s.v + p.tau2)).sum();
        for s in &mut studies { s.weight = 100.0 / (s.v + p.tau2) / total }
    }
    Ok(Outcome { m, studies, remarks, pool: whole, groups, between, without, egger, people, places })
}

fn minus(s: String) -> String { if s.trim_start_matches(['-', '0', '.']).is_empty() { s.trim_start_matches('-').into() } else { s.replace('-', "−") } }
fn p_text(p: f64) -> String { if p < 0.001 { "p < 0.001".into() } else { format!("p = {p:.3}") } }
fn grouped(n: f64) -> String {
    let s = format!("{:.0}", n);
    let mut o = String::new();
    for (i, c) in s.chars().enumerate() { if i > 0 && (s.len() - i).is_multiple_of(3) { o.push(',') } o.push(c) }
    o
}

impl Outcome {
    /// A value on the pooled scale as a reader expects it.
    pub fn num(&self, y: f64) -> String {
        let x = self.m.scale.show(y);
        minus(if x.abs() >= 1000.0 && x.abs() < 1e7 { format!("{x:.0}") } else if x.abs() >= 1e7 { format!("{x:.1e}") }
            else if self.m.scale == Scale::Log && x < 0.095 { format!("{x:.3}") } else { format!("{x:.*}", self.places) })
    }
    fn unit(&self) -> &'static str { if self.m.scale == Scale::Logit { "%" } else { "" } }
    pub fn range(&self, est: f64, lo: f64, hi: f64) -> String { format!("{}{u} ({} to {}{u})", self.num(est), self.num(lo), self.num(hi), u = self.unit()) }
    fn tau(&self, p: &Pool) -> String { if p.tau2 > 0.0 && p.tau2 < 0.0001 { "< 0.0001".into() } else { format!("= {:.4}", p.tau2) } }
    pub fn spread(&self, a: &Analysis, p: &Pool) -> String {
        let tau = if a.model == "random" { format!("τ² {}, ", self.tau(p)) } else { String::new() };
        format!("I² = {:.0}%, {tau}Q = {:.2} on {} df, {}", p.i2, p.q, p.k - 1, p_text(p.q_p))
    }

    /// The method and the result in words, ready for a paper.
    pub fn report(&self, a: &Analysis) -> String {
        let Some(p) = self.pool.as_ref().filter(|p| p.k > 1) else { return String::new() };
        let name = self.m.name.to_lowercase();
        let what = match self.m.id { "HR" => "ratio", "GEN" => "estimate", "PR" => "proportion", _ => &name };
        let random = a.model == "random";
        let scale = match self.m.scale { Scale::Log => " on the log scale", Scale::Logit => " on the logit scale", Scale::Fisher => " after Fisher’s z transformation", Scale::Plain => "" };
        let mut s = format!("We pooled {} studies{} with an inverse-variance {} model{scale}", p.k, if self.people > 0.0 { format!(" ({} participants)", grouped(self.people)) } else { String::new() }, if random { "random-effects" } else { "common-effect" });
        if random { s += &format!(", estimating the between-study variance by {}{}", if a.tau == "DL" { "the DerSimonian-Laird method" } else { "restricted maximum likelihood" }, if p.hk { " and the confidence interval by the Hartung-Knapp method" } else { "" }) }
        s += &format!(". The pooled {what} was {} (95% CI {} to {}{}{}).", self.num(p.est) + self.unit(), self.num(p.lo), self.num(p.hi), self.unit(), if self.m.scale.null().is_some() { format!("; {}", p_text(p.p)) } else { String::new() });
        if let Some((l, h)) = p.predict { s += &format!(" The 95% prediction interval ran from {} to {}{}.", self.num(l), self.num(h), self.unit()) }
        s += &format!(" Heterogeneity: {}.", self.spread(a, p));
        if let Some((q, df, pv)) = self.between { s += &format!(" Test for differences between subgroups: Q = {q:.2} on {df} df, {}.", p_text(pv)) }
        if let Some((t, pv)) = self.egger { s += &format!(" Egger’s test for small-study effects: t = {} on {} df, {}.", minus(format!("{t:.2}")), p.k - 2, p_text(pv)) }
        if self.studies.iter().any(|s| self.remarks.iter().any(|r| r.0 == s.row && r.2.contains("0.5 was added"))) { s += " We added 0.5 to each count of studies with a zero count." }
        s
    }

    fn notes(&self, a: &Analysis) -> Vec<String> {
        let mut v = vec![];
        let k = self.studies.len();
        let random = a.model == "random";
        if k == 1 { v.push("One study so far. Pooling starts with two.".into()) }
        if (2..5).contains(&k) && random { v.push("With so few studies, the variation between them can’t be estimated well, so the pooled result is less certain than it looks.".into()) }
        if let Some(p) = self.pool.as_ref().filter(|p| random && a.ci != "wald" && !p.hk && p.k > 1) {
            v.push(format!("The Hartung-Knapp interval wasn’t used, because {}. The normal interval is shown.", if p.k < 3 { "it needs at least three studies" } else { "the studies differ no more than by chance" }));
        }
        if !random && self.pool.as_ref().is_some_and(|p| p.i2 > 50.0) { v.push("The studies differ more than chance explains. A common-effect model assumes that they all measure one and the same effect, so consider random effects.".into()) }
        let rows = |s: &Study| &a.rows[s.row];
        if self.studies.iter().filter(|s| matches!(self.m.id, "RR" | "OR" | "RD") && (rows(s).v.get("e1") == Some(&0.0) || rows(s).v.get("e2") == Some(&0.0))).count() > 0 { v.push("Some groups had no events. When events are rare, inverse-variance pooling can mislead; ask a statistician about methods such as Mantel-Haenszel or a logistic model.".into()) }
        let (mut seen, mut twice) = (HashSet::new(), vec![]);
        for s in &self.studies { if let Some(i) = rows(s).item && !seen.insert(i) && !twice.contains(&rows(s).label) { twice.push(rows(s).label.clone()) } }
        if !twice.is_empty() { v.push(format!("{} counted more than once: {}. If the same people are in both rows, combine them, or split the shared group.", if twice.len() == 1 { "One study is" } else { "Some studies are" }, twice.join("; "))) }
        v
    }

    fn json(&self, a: &Analysis) -> Value {
        let show = |p: &Pool| json!({"k": p.k, "text": self.range(p.est, p.lo, p.hi), "p": p_text(p.p), "i2": p.i2, "raw": p});
        json!({
            "studies": self.studies.iter().map(|s| { let h = Z * s.v.sqrt(); json!({"row": s.row, "text": self.range(s.y, s.y - h, s.y + h), "weight": format!("{:.1}%", s.weight)}) }).collect::<Vec<_>>(),
            "remarks": self.remarks.iter().map(|r| json!({"row": r.0, "out": r.1, "text": r.2})).collect::<Vec<_>>(),
            "pool": self.pool.as_ref().map(show), "null": self.m.scale.null().map(|n| self.num(n)),
            "predict": self.pool.as_ref().and_then(|p| p.predict).map(|(l, h)| format!("{} to {}{}", self.num(l), self.num(h), self.unit())),
            "spread": self.pool.as_ref().filter(|p| p.k > 1).map(|p| self.spread(a, p)),
            "groups": self.groups.iter().map(|g| { let mut v = show(&g.pool); v["name"] = json!(g.name); v }).collect::<Vec<_>>(),
            "between": self.between.map(|(q, df, p)| format!("Q = {q:.2} on {df} df, {}", p_text(p))),
            "without": self.without.iter().zip(&self.studies).map(|(p, s)| json!({"label": a.rows[s.row].label, "text": self.range(p.est, p.lo, p.hi), "p": p_text(p.p), "i2": format!("{:.0}%", p.i2)})).collect::<Vec<_>>(),
            "egger": self.egger.map(|(t, p)| format!("t = {} on {} df, {}", minus(format!("{t:.2}")), self.studies.len() - 2, p_text(p))),
            "people": self.people, "report": self.report(a), "notes": self.notes(a),
        })
    }
}

// ---- pictures, black on white for print ----

fn esc(t: &str) -> String { t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;") }
fn cut(t: &str, most: usize) -> String { if t.chars().count() > most { t.chars().take(most - 1).collect::<String>() + "…" } else { t.into() } }
/// Roughly how wide a text is in Arial at 12.5.
fn wide(t: &str) -> f64 { t.chars().map(|c| if c.is_uppercase() || "mw%–−".contains(c) { 8.6 } else if "il.,;:'|()[] tfjr".contains(c) { 4.0 } else { 6.9 }).sum() }

struct Svg(String);
impl Svg {
    fn line(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, extra: &str) { self.0 += &format!("<line x1=\"{x1:.1}\" y1=\"{y1:.1}\" x2=\"{x2:.1}\" y2=\"{y2:.1}\" stroke=\"#000\"{extra}/>\n") }
    fn text(&mut self, x: f64, y: f64, t: &str, extra: &str) { self.0 += &format!("<text x=\"{x:.1}\" y=\"{y:.1}\"{extra}>{}</text>\n", esc(t)) }
    fn done(self, w: f64, h: f64, title: &str) -> String {
        format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w:.0} {h:.0}\" width=\"{w:.0}\" height=\"{h:.0}\" font-family=\"Arial, Helvetica, sans-serif\" font-size=\"12.5\" fill=\"#000\">\n<title>{}</title>\n<rect width=\"100%\" height=\"100%\" fill=\"#fff\"/>\n{}</svg>\n", esc(title), self.0)
    }
}

/// Round values to label an axis with, as (place on the pooled scale, label), at least `apart` from each other.
fn ticks(s: Scale, lo: f64, hi: f64, apart: f64) -> Vec<(f64, String)> {
    let (a, b) = (s.show(lo), s.show(hi));
    let even = || {
        let raw = (b - a) / 5.0;
        let ten = 10f64.powf(raw.log10().floor());
        let step = [1.0, 2.0, 5.0, 10.0].into_iter().map(|m| m * ten).find(|x| *x >= raw * 0.999).unwrap_or(raw);
        ((a / step).ceil() as i64..=(b / step).floor() as i64).map(|i| i as f64 * step).collect::<Vec<_>>()
    };
    let mut c: Vec<f64> = match s {
        Scale::Plain => even(),
        Scale::Log => (-6..=6).flat_map(|e| [1.0, 2.0, 5.0].map(|m| m * 10f64.powi(e))).collect(),
        Scale::Logit => vec![0.01, 0.1, 1.0, 5.0, 10.0, 25.0, 50.0, 75.0, 90.0, 95.0, 99.0, 99.9, 99.99],
        Scale::Fisher => vec![-0.99, -0.95, -0.9, -0.8, -0.6, -0.4, -0.2, 0.0, 0.2, 0.4, 0.6, 0.8, 0.9, 0.95, 0.99],
    };
    c.retain(|x| *x >= a - 1e-9 && *x <= b + 1e-9);
    if c.len() < 3 { c = even() }
    // "No effect" is always labelled; the others where there is room.
    let mut at: Vec<f64> = s.null().filter(|n| *n >= lo && *n <= hi).into_iter().collect();
    let far = |at: &[f64], y: f64| at.iter().all(|t| (t - y).abs() >= apart);
    // Powers of ten first, so that a wide axis doesn't get an odd mix.
    let (first, rest): (Vec<f64>, Vec<f64>) = c.into_iter().partition(|x| s == Scale::Log && (x.log10() - x.log10().round()).abs() < 1e-9);
    for x in first.into_iter().chain(rest) { let y = s.of(x); if y.is_finite() && far(&at, y) { at.push(y) } }
    at.sort_by(f64::total_cmp);
    at.into_iter().map(|y| { let x = s.show(y); let t = format!("{:.4}", x); (y, minus(t.trim_end_matches('0').trim_end_matches('.').into())) }).collect()
}

/// What the axis has to show. A very long interval is cut off rather than squeezing all the others.
fn bounds(o: &Outcome) -> (f64, f64) {
    let null = o.m.scale.null();
    let (mut a, mut b) = o.studies.iter().map(|s| s.y).chain(null).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), y| (a.min(y), b.max(y)));
    for p in o.pool.iter().chain(o.groups.iter().map(|g| &g.pool)) { a = a.min(p.lo); b = b.max(p.hi) }
    let mut half: Vec<f64> = o.studies.iter().map(|s| Z * s.v.sqrt()).collect();
    half.sort_by(f64::total_cmp);
    let room = (0.5 * (b - a)).max(1.2 * half[half.len() / 2]);
    let lo = o.studies.iter().map(|s| s.y - Z * s.v.sqrt()).fold(a, f64::min).max(a - room);
    let hi = o.studies.iter().map(|s| s.y + Z * s.v.sqrt()).fold(b, f64::max).min(b + room);
    let pad = 0.03 * (hi - lo);
    (lo - pad, hi + pad)
}

pub fn forest(a: &Analysis) -> Result<String> {
    let o = run(a)?;
    let Some(all) = &o.pool else { bail!("There is nothing to draw yet. Fill in the numbers of at least one study.") };
    // The numbers printed beside each study.
    let plain = |x: f64| minus(format!("{}", (x * 1000.0).round() / 1000.0));
    let given = |r: &Row, k: &str| r.v.get(k).map(|x| plain(*x)).unwrap_or_default();
    let data = |r: &Row| -> Vec<String> {
        match o.m.id {
            "RR" | "OR" | "RD" => vec![format!("{}/{}", given(r, "e1"), given(r, "n1")), format!("{}/{}", given(r, "e2"), given(r, "n2"))],
            "MD" | "SMD" => vec![format!("{} ({}), {}", given(r, "m1"), given(r, "sd1"), given(r, "n1")), format!("{} ({}), {}", given(r, "m2"), given(r, "sd2"), given(r, "n2"))],
            "COR" => vec![given(r, "n")],
            "PR" => vec![format!("{}/{}", given(r, "e"), given(r, "n"))],
            _ => vec![],
        }
    };
    let heads: Vec<(String, &str)> = match o.m.id {
        "RR" | "OR" | "RD" => vec![(cut(&a.group1, 26), "events/total"), (cut(&a.group2, 26), "events/total")],
        "MD" | "SMD" => vec![(cut(&a.group1, 26), "mean (SD), n"), (cut(&a.group2, 26), "mean (SD), n")],
        "COR" => vec![(String::new(), "n")],
        "PR" => vec![(String::new(), "events/total")],
        _ => vec![],
    };
    let name = |r: &Row| cut(if r.label.is_empty() { "Unnamed study" } else { &r.label }, 44);
    let model = if a.model == "random" { "random effects" } else { "common effect" };
    let total = format!("All studies ({model})");
    let mut left = wide(&total) * 1.06;
    let mut cols: Vec<f64> = heads.iter().map(|h| wide(&h.0).max(wide(h.1)) * 1.08).collect();
    for s in &o.studies {
        let r = &a.rows[s.row];
        left = left.max(wide(&name(r)));
        for (c, t) in cols.iter_mut().zip(data(r)) { *c = c.max(wide(&t)) }
    }
    for g in &o.groups { left = left.max(wide(&cut(&g.name, 44)) * 1.08) }
    let (gap, plot) = (20.0, 330.0);
    let x0 = 16.0 + left + gap + cols.iter().map(|c| c + gap).sum::<f64>();
    let x1 = x0 + plot;
    let ci_head = format!("{} (95% CI)", match o.m.id { "HR" => "Ratio", "GEN" => "Estimate", "SMD" => "Hedges’ g", "PR" => "Proportion", _ => o.m.name });
    let ci_wide = o.studies.iter().map(|s| wide(&o.range(s.y, s.y - Z * s.v.sqrt(), s.y + Z * s.v.sqrt()))).fold(wide(&ci_head) * 1.08, f64::max);
    let (xw, xc) = (x1 + gap + 46.0, x1 + gap + 46.0 + gap);
    let w = xc + ci_wide + 16.0;
    let (lo, hi) = bounds(&o);
    let at = |y: f64| x0 + (y - lo) / (hi - lo) * plot;
    let (bold, end) = (" font-weight=\"bold\"", " text-anchor=\"end\"");
    let mut s = Svg(String::new());
    let mut y = 24.0;
    let mut x = 16.0 + left + gap;
    for (c, h) in cols.iter().zip(&heads) { x += c; s.text(x, y, &h.0, &format!("{bold}{end}")); s.text(x, y + 16.0, h.1, end); x += gap }
    s.text(16.0, y + 16.0, "Study", bold);
    s.text(xw, y + 16.0, "Weight", &format!("{bold}{end}"));
    s.text(xc, y + 16.0, &ci_head, bold);
    y += 25.0;
    s.line(12.0, y, w - 12.0, y, "");
    let top = y;
    y += 20.0;
    let row_h = 21.0;
    let study = |s: &mut Svg, y: f64, st: &Study| {
        let r = &a.rows[st.row];
        s.text(16.0, y, &name(r), "");
        let mut x = 16.0 + left + gap;
        for (c, t) in cols.iter().zip(data(r)) { x += c; s.text(x, y, &t, end); x += gap }
        let half = Z * st.v.sqrt();
        let (l, h, my) = (st.y - half, st.y + half, y - 4.5);
        s.line(at(l.max(lo)), my, at(h.min(hi)), my, " stroke-width=\"1.3\"");
        if l < lo { s.0 += &format!("<path d=\"M{x:.1} {my:.1}l7 -4v8z\"/>\n", x = x0 - 1.0) }
        if h > hi { s.0 += &format!("<path d=\"M{x:.1} {my:.1}l-7 -4v8z\"/>\n", x = x1 + 1.0) }
        // The area of the square stands for the weight.
        let side = 4.0 + 1.15 * st.weight.sqrt();
        s.0 += &format!("<rect x=\"{:.1}\" y=\"{:.1}\" width=\"{side:.1}\" height=\"{side:.1}\" fill=\"#1f5f99\"/>\n", at(st.y) - side / 2.0, my - side / 2.0);
        s.text(xw, y, &format!("{:.1}%", st.weight), end);
        s.text(xc, y, &o.range(st.y, l, h), "");
    };
    let diamond = |s: &mut Svg, y: f64, p: &Pool, label: &str, weight: f64, fill: &str| {
        s.text(16.0, y, label, bold);
        let my = y - 4.5;
        s.0 += &format!("<path d=\"M{:.1} {my:.1}L{c:.1} {:.1}L{:.1} {my:.1}L{c:.1} {:.1}Z\" fill=\"{fill}\" stroke=\"#000\"/>\n", at(p.lo), my - 7.0, at(p.hi), my + 7.0, c = at(p.est));
        s.text(xw, y, &format!("{weight:.1}%"), &format!("{bold}{end}"));
        s.text(xc, y, &o.range(p.est, p.lo, p.hi), bold);
    };
    let small = " font-size=\"11.5\" fill=\"#333\"";
    if o.groups.is_empty() { for st in &o.studies { study(&mut s, y, st); y += row_h } } else {
        for g in &o.groups {
            s.text(16.0, y, &cut(&g.name, 44), bold);
            y += row_h;
            for i in &g.studies { study(&mut s, y, &o.studies[*i]); y += row_h }
            if g.pool.k > 1 {
                diamond(&mut s, y, &g.pool, "Subtotal", g.studies.iter().map(|i| o.studies[*i].weight).sum(), "#cfdfee");
                y += 17.0;
                s.text(16.0, y, &o.spread(a, &g.pool), small);
                y += row_h;
            }
            y += 6.0;
        }
    }
    if all.k > 1 {
        s.line(12.0, y - 13.0, w - 12.0, y - 13.0, " stroke-width=\"0.6\"");
        y += 6.0;
        diamond(&mut s, y, all, &total, 100.0, "#1f5f99");
        if let Some((l, h)) = all.predict {
            y += row_h;
            s.text(16.0, y, "95% prediction interval", "");
            let my = y - 4.5;
            s.line(at(l.max(lo)), my, at(h.min(hi)), my, " stroke-width=\"3\" stroke-opacity=\"0.75\"");
            if l < lo { s.0 += &format!("<path d=\"M{x:.1} {my:.1}l7 -5v10z\"/>\n", x = x0 - 2.0) }
            if h > hi { s.0 += &format!("<path d=\"M{x:.1} {my:.1}l-7 -5v10z\"/>\n", x = x1 + 2.0) }
            s.text(xc, y, &format!("({} to {}{})", o.num(l), o.num(h), o.unit()), "");
        }
        y += 8.0;
    }
    let base = y;
    if let Some(n) = o.m.scale.null() { s.line(at(n), top, at(n), base, " stroke-width=\"0.9\"") }
    if all.k > 1 { s.line(at(all.est), top, at(all.est), base, " stroke-width=\"0.9\" stroke-dasharray=\"3 3\"") }
    s.line(x0, base, x1, base, "");
    for (v, t) in ticks(o.m.scale, lo, hi, 36.0 / plot * (hi - lo)) { s.line(at(v), base, at(v), base + 5.0, ""); s.text(at(v), base + 18.0, &t, " text-anchor=\"middle\"") }
    y = base + 38.0;
    if let Some(n) = o.m.scale.null() {
        let c = at(n);
        if !a.left.is_empty() { s.text(c - 10.0, y, &format!("← {}", cut(&a.left, 40)), end) }
        if !a.right.is_empty() { s.text(c + 10.0, y, &format!("{} →", cut(&a.right, 40)), "") }
        if !a.left.is_empty() || !a.right.is_empty() { y += 22.0 }
    }
    if all.k > 1 {
        s.text(16.0, y, &format!("Heterogeneity: {}", o.spread(a, all)), small);
        if let Some((q, df, p)) = o.between { y += 17.0; s.text(16.0, y, &format!("Differences between subgroups: Q = {q:.2} on {df} df, {}", p_text(p)), small) }
    }
    Ok(s.done(w, y + 16.0, &format!("Forest plot: {}", a.name)))
}

pub fn funnel(a: &Analysis) -> Result<String> {
    let o = run(a)?;
    let Some(p) = o.pool.as_ref().filter(|p| p.k > 2) else { bail!("A funnel plot needs at least three studies.") };
    let most = o.studies.iter().map(|s| s.v.sqrt()).fold(0.0, f64::max) * 1.08;
    let (x0, y0, w, h) = (70.0, 18.0, 470.0, 320.0);
    let reach = o.studies.iter().map(|s| (s.y - p.est).abs()).fold(Z * most, f64::max) * 1.05;
    let (lo, hi) = (p.est - reach, p.est + reach);
    let at = |y: f64| x0 + (y - lo) / (hi - lo) * w;
    let down = |se: f64| y0 + se / most * h;
    let mut s = Svg(String::new());
    s.0 += &format!("<rect x=\"{x0}\" y=\"{y0}\" width=\"{w}\" height=\"{h}\" fill=\"#eef2f5\"/>\n<path d=\"M{:.1} {y0}L{:.1} {b:.1}H{:.1}Z\" fill=\"#fff\" stroke=\"#000\" stroke-dasharray=\"4 3\"/>\n", at(p.est), at(p.est - Z * most), at(p.est + Z * most), b = y0 + h);
    s.line(at(p.est), y0, at(p.est), y0 + h, " stroke-width=\"0.9\"");
    for st in &o.studies { s.0 += &format!("<circle cx=\"{:.1}\" cy=\"{:.1}\" r=\"4.5\" fill=\"#1f5f99\" stroke=\"#fff\"><title>{}</title></circle>\n", at(st.y), down(st.v.sqrt()), esc(&a.rows[st.row].label)) }
    s.line(x0, y0 + h, x0 + w, y0 + h, "");
    s.line(x0, y0, x0, y0 + h, "");
    for (v, t) in ticks(o.m.scale, lo, hi, 42.0 / w * (hi - lo)) { s.line(at(v), y0 + h, at(v), y0 + h + 5.0, ""); s.text(at(v), y0 + h + 19.0, &t, " text-anchor=\"middle\"") }
    for (v, t) in ticks(Scale::Plain, 0.0, most, 0.12 * most) { s.line(x0 - 5.0, down(v), x0, down(v), ""); s.text(x0 - 9.0, down(v) + 4.5, &t, " text-anchor=\"end\"") }
    s.text(x0 + w / 2.0, y0 + h + 42.0, &format!("{}{}", o.m.name, if o.m.scale == Scale::Logit { " (%)" } else { "" }), " text-anchor=\"middle\"");
    s.text(0.0, 0.0, "Standard error", &format!(" text-anchor=\"middle\" transform=\"translate(18 {:.0}) rotate(-90)\"", y0 + h / 2.0));
    Ok(s.done(x0 + w + 20.0, y0 + h + 56.0, &format!("Funnel plot: {}", a.name)))
}

/// The numbers entered and the effects worked out from them, for other statistics programs.
pub fn csv(a: &Analysis) -> Result<String> {
    let o = run(a)?;
    // A leading = + - @ would be run as a formula by spreadsheet programs.
    let q = |s: &str| { let s = if s.starts_with(['=', '+', '-', '@', '\t', '\r']) { format!("'{s}") } else { s.into() }; format!("\"{}\"", s.replace('"', "\"\"")) };
    let mut t = String::from("\u{feff}study,subgroup,included");
    for f in o.m.fields { t += ","; t += f.0 }
    t += ",yi,vi,sei,weight\r\n"; // the names that metafor in R uses
    for (i, r) in a.rows.iter().enumerate() {
        let used = o.studies.iter().find(|s| s.row == i);
        t += &format!("{},{},{}", q(&r.label), q(&r.subgroup), if used.is_some() { "yes" } else { "no" });
        for f in o.m.fields { t += ","; if let Some(x) = r.v.get(f.0) { t += &x.to_string() } }
        t += &match used { Some(s) => format!(",{:.6},{:.6},{:.6},{:.2}\r\n", s.y, s.v, s.v.sqrt(), s.weight), None => ",,,,\r\n".into() };
    }
    Ok(t)
}

// ---- keeping them ----

/// "Smith 2020", as studies are named in forest plots.
fn study_name(w: &Work) -> String {
    let last = |n: &str| match n.split_once(',') { Some((l, _)) => l.trim().to_string(), None => n.split_whitespace().last().unwrap_or("").to_string() };
    let who = w.authors.first().map(|a| last(&a.name)).filter(|s| !s.is_empty()).unwrap_or_else(|| cut(&w.title, 30));
    match w.year { Some(y) => format!("{who} {y}"), None => who }
}

fn included(c: &Connection, review: i64) -> Result<Vec<(i64, Work)>> {
    let mut s = c.prepare("SELECT id,work FROM review_items WHERE review_id=?1 AND dup_of IS NULL AND full='include' ORDER BY id")?;
    let v = s.query_map([review], |r| Ok((r.get(0)?, r.get::<_, String>(1)?)))?.collect::<rusqlite::Result<Vec<(i64, String)>>>()?;
    Ok(v.into_iter().map(|(i, w)| (i, serde_json::from_str(&w).unwrap_or_default())).collect())
}

pub fn list(c: &Connection, review: i64) -> Result<Value> {
    let mut s = c.prepare("SELECT id,data FROM review_meta WHERE review_id=?1 ORDER BY id")?;
    let v = s.query_map([review], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
    let all: Vec<Value> = v.iter().map(|(id, d)| {
        let a: Analysis = serde_json::from_str(d).unwrap_or_default();
        let o = run(&a).ok();
        json!({"id": id, "name": a.name, "measure": o.as_ref().map_or("", |o| o.m.name), "studies": o.as_ref().map_or(0, |o| o.studies.len()), "text": o.as_ref().and_then(|o| o.pool.as_ref().filter(|p| p.k > 1).map(|p| o.range(p.est, p.lo, p.hi)))})
    }).collect();
    Ok(json!({"analyses": all, "measures": MEASURES.iter().map(|m| json!({"id": m.id, "name": m.name, "help": m.help, "effect": m.scale.null().is_some(), "fields": m.fields})).collect::<Vec<_>>()}))
}

pub fn load(c: &Connection, review: i64, id: i64) -> Result<Analysis> {
    let d: String = c.query_row("SELECT data FROM review_meta WHERE id=?1 AND review_id=?2", [id, review], |r| r.get(0)).optional()?.ok_or_else(|| anyhow!("That meta-analysis doesn't exist"))?;
    Ok(serde_json::from_str(&d)?)
}

/// A new analysis starts with the studies the review includes.
pub fn create(c: &Connection, review: i64, name: &str, kind: &str) -> Result<i64> {
    review::get(c, review)?;
    let rows = included(c, review)?.into_iter().map(|(i, w)| Row { item: Some(i), label: study_name(&w), ..Default::default() }).collect();
    let a = tidy(Analysis { name: name.into(), measure: kind.into(), rows, ..Default::default() })?;
    c.execute("INSERT INTO review_meta(review_id,data) VALUES(?1,?2)", params![review, serde_json::to_string(&a)?])?;
    Ok(c.last_insert_rowid())
}

fn tidy(mut a: Analysis) -> Result<Analysis> {
    measure(&a.measure)?;
    if !matches!(a.model.as_str(), "random" | "common") || !matches!(a.tau.as_str(), "REML" | "DL") || !matches!(a.ci.as_str(), "hk" | "wald") { bail!("Unknown method") }
    if a.rows.len() > 500 { bail!("At most 500 studies fit in one analysis") }
    for t in [&mut a.name, &mut a.group1, &mut a.group2, &mut a.left, &mut a.right].into_iter().chain(a.rows.iter_mut().flat_map(|r| [&mut r.label, &mut r.subgroup])) { *t = t.trim().chars().take(200).collect() }
    if a.name.is_empty() { bail!("Name the outcome, such as “Mortality at 30 days”") }
    for r in &mut a.rows { r.v.retain(|k, x| x.is_finite() && MEASURES.iter().any(|m| m.fields.iter().any(|f| f.0 == k))) }
    Ok(a)
}

pub fn save(c: &Connection, review: i64, id: i64, a: Analysis) -> Result<()> {
    let n = c.execute("UPDATE review_meta SET data=?3 WHERE id=?1 AND review_id=?2", params![id, review, serde_json::to_string(&tidy(a)?)?])?;
    if n == 0 { bail!("That meta-analysis doesn't exist") }
    Ok(())
}
pub fn delete(c: &Connection, review: i64, id: i64) -> Result<()> { c.execute("DELETE FROM review_meta WHERE id=?1 AND review_id=?2", [id, review])?; Ok(()) }

/// The analysis, its results, and how its studies compare with those the review includes now.
pub fn view(c: &Connection, review: i64, id: i64) -> Result<Value> {
    let a = load(c, review, id)?;
    let inc = included(c, review)?;
    let used: HashSet<i64> = a.rows.iter().filter_map(|r| r.item).collect();
    let now: HashMap<i64, &Work> = inc.iter().map(|(i, w)| (*i, w)).collect();
    Ok(json!({"id": id, "analysis": a, "result": run(&a)?.json(&a),
        "works": inc.iter().filter(|(i, _)| used.contains(i)).map(|(i, w)| (i.to_string(), json!(w))).collect::<serde_json::Map<_, _>>(),
        "missing": inc.iter().filter(|(i, _)| !used.contains(i)).map(|(i, w)| json!({"item": i, "label": study_name(w)})).collect::<Vec<_>>(),
        "gone": a.rows.iter().filter(|r| r.item.is_some_and(|i| !now.contains_key(&i))).map(|r| r.label.clone()).collect::<Vec<_>>()}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(label: &str, group: &str, keys: &[&str], v: &[f64]) -> Row { Row { label: label.into(), subgroup: group.into(), v: keys.iter().zip(v).map(|(k, x)| (k.to_string(), *x)).collect(), ..Default::default() } }
    /// The trials of the BCG vaccine, the usual worked example (Colditz and others, 1994).
    fn bcg(kind: &str) -> Analysis {
        let d = [("Aronson 1948", "random", [4., 123., 11., 139.]), ("Ferguson 1949", "alternate", [6., 306., 29., 303.]), ("Rosenthal 1960", "random", [3., 231., 11., 220.]), ("Hart 1977", "alternate", [62., 13598., 248., 12867.]),
            ("Frimodt-Moller 1973", "alternate", [33., 5069., 47., 5808.]), ("Stein 1953", "alternate", [180., 1541., 372., 1451.]), ("Vandiviere 1973", "random", [8., 2545., 10., 629.]), ("TPT Madras 1980", "random", [505., 88391., 499., 88391.]),
            ("Coetzee 1968", "random", [29., 7499., 45., 7277.]), ("Rosenthal 1961", "systematic", [17., 1716., 65., 1665.]), ("Comstock 1974", "systematic", [186., 50634., 141., 27338.]), ("Comstock 1969", "systematic", [5., 2498., 3., 2341.]), ("Comstock 1976", "random", [27., 16913., 29., 17854.])];
        Analysis { name: "Tuberculosis".into(), measure: kind.into(), rows: d.iter().map(|x| row(x.0, x.1, &["e1", "n1", "e2", "n2"], &x.2)).collect(), ..Default::default() }
    }
    fn near(a: f64, b: f64) { assert!((a - b).abs() < 2e-6 * (1.0 + b.abs()), "{a} is not {b}") }

    // The subgroups are only for this test. The expected values come from scipy, with the likelihood maximised directly; the first ones are also metafor's published results.
    #[test]
    fn pools_the_bcg_trials() {
        let mut a = bcg("RR");
        let o = run(&a).unwrap();
        let p = o.pool.as_ref().unwrap();
        near(p.tau2, 0.31324326); near(p.est, -0.71453234); near(p.se, 0.17978152); near(p.lo, -1.10844371); near(p.hi, -0.32062097); near(p.p, 0.00192002);
        near(p.q, 152.23300808); near(p.i2, 92.11734685);
        near(p.predict.unwrap().0, -2.00837592); near(p.predict.unwrap().1, 0.57931123);
        near(o.egger.unwrap().0, -1.401282); near(o.egger.unwrap().1, 0.188707);
        near(o.studies.iter().map(|s| s.weight).sum(), 100.0);
        assert_eq!(o.range(p.est, p.lo, p.hi), "0.49 (0.33 to 0.73)");
        assert_eq!((o.groups.len(), o.groups[0].name.as_str(), o.without.len()), (3, "random", 13));
        near(o.groups[0].pool.est, -0.56684215); near(o.groups[1].pool.est, -0.96890397); near(o.groups[2].pool.se, 0.4758293);
        near(o.between.unwrap().0, 1.1023584); near(o.between.unwrap().2, 0.57626987);
        assert!(o.report(&a).contains("13 studies (357,347 participants)"), "{}", o.report(&a));
        a.ci = "wald".into();
        let p = run(&a).unwrap().pool.unwrap();
        near(p.lo, -1.06689764); near(p.hi, -0.36216704);
        a.tau = "DL".into();
        near(run(&a).unwrap().pool.unwrap().tau2, 0.30876026);
        a.model = "common".into();
        let p = run(&a).unwrap().pool.unwrap();
        near(p.est, -0.43028516); near(p.se, 0.04049875); assert!(p.predict.is_none());
        let p = run(&bcg("OR")).unwrap().pool.unwrap();
        near(p.tau2, 0.33777203); near(p.est, -0.74517777); near(p.hi, -0.33833636);
    }

    #[test]
    fn pools_means_and_correlations() {
        let k = ["m1", "sd1", "n1", "m2", "sd2", "n2"];
        let d = [[10.2, 2.1, 30., 9.1, 2.4, 28.], [25., 6., 12., 20.5, 5., 15.], [3.3, 1.1, 60., 3.4, 1.0, 58.], [14., 4., 22., 11., 3.5, 25.]];
        let mut a = Analysis { name: "x".into(), measure: "SMD".into(), rows: d.iter().map(|v| row("S", "", &k, v)).collect(), ..Default::default() };
        let o = run(&a).unwrap();
        near(o.studies[0].y, 0.48238355); near(o.studies[1].v, 0.16181567);
        let p = o.pool.unwrap();
        near(p.tau2, 0.13484196); near(p.est, 0.42836499); near(p.lo, -0.26815635); near(p.predict.unwrap().1, 2.29753475);
        a.measure = "MD".into();
        let p = run(&a).unwrap().pool.unwrap();
        near(p.tau2, 2.21462995); near(p.est, 1.50532891); near(p.hi, 4.40449436); near(p.p, 0.19701888);
        a.measure = "COR".into();
        a.rows = [[0.3, 50.], [0.55, 34.], [0.12, 120.], [0.41, 80.]].iter().map(|v| row("S", "", &["r", "n"], v)).collect();
        let p = run(&a).unwrap().pool.unwrap();
        near(p.tau2, 0.02661101); near(p.est, 0.34290426); near(p.lo, 0.01393259);
    }

    #[test]
    fn unusual_numbers() {
        let e = |id: &str, k: &[&str], v: &[f64]| effect(id, &row("", "", k, v).v);
        let ev = ["e1", "n1", "e2", "n2"];
        let (y, v, note) = e("OR", &ev, &[0., 10., 3., 12.]).unwrap().unwrap();
        near(y, (0.5f64 * 9.5 / (10.5 * 3.5)).ln()); near(v, 2.0 + 1.0 / 10.5 + 1.0 / 3.5 + 1.0 / 9.5);
        assert!(note.contains("0.5"));
        assert!(e("RR", &ev, &[0., 10., 0., 12.]).is_err() && e("RD", &ev, &[0., 10., 0., 12.]).unwrap().is_some());
        assert!(e("RR", &ev, &[11., 10., 3., 12.]).is_err() && e("RR", &ev[..3], &[1., 10., 3.]).unwrap().is_none());
        let (y, v, note) = e("HR", &["est", "lo", "hi"], &[0.8, 0.64, 1.0]).unwrap().unwrap();
        near(y, 0.8f64.ln()); near(v, ((1.0f64 / 0.64).ln() / (2.0 * Z)).powi(2)); assert!(note.is_empty());
        assert!(e("HR", &["est", "lo", "hi"], &[0.8, 0.46, 1.0]).unwrap().unwrap().2.contains("typing error"));
        assert!(e("HR", &["est", "lo", "hi"], &[1.8, 0.64, 1.0]).is_err());
        near(e("GEN", &["est", "se"], &[2.0, 0.5]).unwrap().unwrap().1, 0.25);
        // Studies that agree exactly: no variation, and no Hartung-Knapp interval of width zero.
        let p = pool(&[0.2, 0.2, 0.2], &[0.1, 0.1, 0.1], true, true, true).unwrap();
        assert!(p.tau2 == 0.0 && !p.hk && p.hi > 0.2 && p.i2 == 0.0);
        assert!(!pool(&[0.0, 2.0], &[0.1, 0.1], true, true, true).unwrap().hk, "two studies are too few");
        near(t_crit(1.0), 12.7062047); near(t_crit(12.0), 2.1788128);
    }

    #[test]
    fn draws_and_exports() {
        for m in MEASURES {
            let mut a = Analysis { name: "A <b>".into(), measure: m.id.into(), left: "Favours <x>".into(), ..Default::default() };
            assert!(forest(&a).is_err() && funnel(&a).is_err());
            let v: BTreeMap<String, f64> = [("e1", 4.), ("n1", 40.), ("e2", 9.), ("n2", 41.), ("m1", 5.), ("sd1", 2.), ("m2", 4.), ("sd2", 2.), ("est", 1.2), ("lo", 0.8), ("hi", 1.8), ("r", 0.3), ("n", 50.), ("e", 12.)].map(|(k, x)| (k.to_string(), x)).into();
            for i in 0..3 { a.rows.push(Row { label: format!("=S&{i}"), subgroup: if i > 1 { "late".into() } else { String::new() }, v: v.clone(), ..Default::default() }); let s = forest(&a).unwrap(); assert!(!s.contains("NaN") && !s.contains("inf"), "{s}") }
            let s = forest(&a).unwrap() + &funnel(&a).unwrap();
            assert!(!s.contains("NaN") && !s.contains("inf") && !s.contains("<b>") && !s.contains("<x>") && s.contains("Subtotal") && s.contains("=S&amp;2"), "{s}");
            assert!(csv(&a).unwrap().contains("\"'=S&0\",\"\",yes,"));
        }
    }

    #[test]
    fn keeps_analyses_with_the_review() {
        let dir = tempfile::tempdir().unwrap();
        let mut c = crate::db::open(dir.path()).unwrap();
        let r = review::create(&c, "R", "").unwrap();
        let work = |t: &str, a: &str| Work { title: t.into(), authors: vec![crate::model::Author { name: a.into(), ..Default::default() }], year: Some(2020), ..Default::default() };
        review::add(&mut c, r, &[work("One", "Ann Smith"), work("Two", "Jones, B")], "Mine", "other").unwrap();
        let ids: Vec<i64> = review::items(&c, r, "full", 0).unwrap().iter().map(|i| i["id"].as_i64().unwrap()).collect();
        let full = |c: &Connection, i: i64, x: &str| review::decide(c, r, i, &review::Decision { stage: "full".into(), decision: x.into(), ..Default::default() }).unwrap();
        full(&c, ids[0], "include");
        assert!(create(&c, r, " ", "RR").is_err() && create(&c, r, "Deaths", "XX").is_err());
        let m = create(&c, r, "Deaths", "RR").unwrap();
        full(&c, ids[1], "include");
        full(&c, ids[0], "missing");
        let v = view(&c, r, m).unwrap();
        assert_eq!((&v["analysis"]["rows"][0]["label"], &v["missing"][0]["label"], &v["gone"][0]), (&json!("Smith 2020"), &json!("Jones 2020"), &json!("Smith 2020")));
        let mut a = load(&c, r, m).unwrap();
        a.rows[0].v.insert("nonsense".into(), 1.0);
        save(&c, r, m, a.clone()).unwrap();
        assert!(load(&c, r, m).unwrap().rows[0].v.is_empty() && save(&c, r + 1, m, a).is_err());
        review::delete(&c, r).unwrap();
        assert!(load(&c, r, m).is_err());
    }
}
