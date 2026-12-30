//! Citations: BibTeX, RIS and formatted references, and a .bib file that
//! follows the library.

use crate::{App, db, model::{Work, squash}, shelf};
use anyhow::{Result, bail};
use std::{collections::HashMap, path::Path};

/// First line of the .bib file. A file without it is somebody's own and is never overwritten.
const MARK: &str = "% Kept up to date by PaperCow. Changes made here are lost.";

pub const FORMATS: [&str; 6] = ["bib", "ris", "apa", "mla", "ieee", "vancouver"];

#[derive(PartialEq, Clone, Copy)]
enum Kind { Preprint, Conference, Journal, Book, Thesis }

fn kind(w: &Work) -> Kind {
    if w.is_preprint() { Kind::Preprint }
    else if w.venue_type == "conference" || w.kind.contains("proceedings") { Kind::Conference }
    else if w.kind == "book" { Kind::Book }
    else if w.kind == "dissertation" { Kind::Thesis }
    else { Kind::Journal }
}

fn is_group(name: &str) -> bool {
    let n = name.to_lowercase();
    ["collaboration", "consortium", "group", "team", "committee", "network", "initiative", "association", "organization", "organisation"].iter().any(|g| n.split_whitespace().any(|w| w == *g))
}

/// "Ludwig van Beethoven" -> ("Ludwig", "van Beethoven"). A group has only a family name.
fn split(name: &str) -> (String, String) {
    let name = name.trim();
    if is_group(name) { return (String::new(), name.into()) }
    if let Some((f, g)) = name.split_once(',') { return (g.trim().into(), f.trim().into()) }
    let t: Vec<&str> = name.split_whitespace().collect();
    if t.len() < 2 { return (String::new(), name.into()) }
    let suffix = t.len() > 2 && matches!(t[t.len() - 1].trim_end_matches('.'), "Jr" | "Sr" | "II" | "III" | "IV");
    let mut at = t.len() - 1 - usize::from(suffix);
    while at > 1 && t[at - 1].chars().next().is_some_and(char::is_lowercase) { at -= 1 }
    (t[..at].join(" "), t[at..].join(" "))
}

/// "Jean-Paul K" -> "J.-P. K."
fn initials(given: &str, dots: bool) -> String {
    let parts = given.split_whitespace().map(|w| w.split('-').filter_map(|p| p.chars().find(|c| c.is_alphanumeric()))
        .map(|c| if dots { format!("{}.", c.to_uppercase()) } else { c.to_uppercase().to_string() }).collect::<Vec<_>>().join(if dots { "-" } else { "" }));
    parts.collect::<Vec<_>>().join(if dots { " " } else { "" })
}

pub fn key(w: &Work) -> String {
    let last = w.authors.first().map(|a| split(&a.name).1).and_then(|f| f.split_whitespace().last().map(squash)).filter(|l| !l.is_empty()).unwrap_or_else(|| "anon".into());
    let word = w.title.split_whitespace().map(squash).find(|w| w.len() > 3).unwrap_or_default();
    format!("{last}{}{word}", w.year.map(|y| y.to_string()).unwrap_or_default())
}

/// smith2020paper, smith2020papera, smith2020paperb, … then numbers.
pub fn numbered(base: &str, n: usize) -> String {
    match n { 0 => base.into(), 1..=26 => format!("{base}{}", (b'a' + n as u8 - 1) as char), _ => format!("{base}{n}") }
}

pub fn bibtex(w: &Work, key: &str) -> String {
    let clean = |s: &str| s.replace(['{', '}'], "").replace('&', "\\&").replace('%', "\\%").replace('#', "\\#").replace('_', "\\_");
    let (name, vkey) = match kind(w) {
        Kind::Preprint => ("misc", "howpublished"), Kind::Conference => ("inproceedings", "booktitle"),
        Kind::Book => ("book", "publisher"), Kind::Thesis => ("phdthesis", "school"), Kind::Journal => ("article", "journal"),
    };
    let mut o = format!("@{name}{{{key},\n");
    let mut f = |k: &str, v: String| if !v.is_empty() { o += &format!("  {k} = {{{v}}},\n") };
    f("title", format!("{{{}}}", clean(&w.title)));
    f("author", w.authors.iter().map(|a| match split(&a.name) {
        (g, fam) if g.is_empty() => format!("{{{}}}", clean(&fam)),
        (g, fam) => format!("{}, {}", clean(&fam), clean(&g)),
    }).collect::<Vec<_>>().join(" and "));
    f(vkey, clean(&w.venue));
    f("year", w.year.map(|y| y.to_string()).unwrap_or_default());
    f("volume", clean(&w.volume));
    f("number", clean(&w.issue));
    f("pages", w.pages.replace('-', "--"));
    f("doi", w.doi.clone());
    if !w.arxiv.is_empty() {
        f("eprint", w.arxiv.clone());
        f("archivePrefix", "arXiv".into());
    }
    o + "}\n"
}

fn ris(w: &Work) -> String {
    let ty = match kind(w) { Kind::Preprint => "UNPB", Kind::Conference => "CONF", Kind::Book => "BOOK", Kind::Thesis => "THES", Kind::Journal => "JOUR" };
    let mut o = format!("TY  - {ty}\n");
    let mut f = |k: &str, v: &str| { let v = v.split_whitespace().collect::<Vec<_>>().join(" "); if !v.is_empty() { o += &format!("{k}  - {v}\n") } };
    f("TI", &w.title);
    for a in &w.authors { let (g, fam) = split(&a.name); f("AU", &if g.is_empty() { fam } else { format!("{fam}, {g}") }) }
    f("PY", &w.year.map(|y| y.to_string()).unwrap_or_default());
    f("DA", &w.date.replace('-', "/"));
    f("T2", &w.venue);
    f("VL", &w.volume);
    f("IS", &w.issue);
    let (sp, ep) = w.pages.split_once('-').unwrap_or((&w.pages, ""));
    f("SP", sp);
    f("EP", ep);
    f("DO", &w.doi);
    f("UR", &w.landing);
    f("AB", &w.abstract_text);
    for k in &w.keywords { f("KW", k) }
    o + "ER  - \n\n"
}

/// End with a full stop unless there is already a mark there.
fn stop(s: &str) -> String { let s = s.trim(); if s.ends_with(['.', '?', '!']) { s.into() } else { format!("{s}.") } }
fn list(v: &[String], last: &str) -> String {
    match v { [] => String::new(), [a] => a.clone(), [a, b] => format!("{a}{}{b}", last.trim_start_matches(',')), _ => format!("{}{last}{}", v[..v.len() - 1].join(", "), v[v.len() - 1]) }
}

/// One formatted reference as plain text.
fn styled(w: &Work, style: &str) -> String {
    let names: Vec<(String, String)> = w.authors.iter().map(|a| split(&a.name)).collect();
    let k = kind(w);
    let year = w.year.map(|y| y.to_string());
    let pages = w.pages.replace('-', "–");
    let many = pages.contains('–');
    let doi = (!w.doi.is_empty()).then(|| format!("https://doi.org/{}", w.doi)).or_else(|| (!w.arxiv.is_empty()).then(|| format!("https://arxiv.org/abs/{}", w.arxiv)));
    let link = doi.clone().unwrap_or_else(|| w.landing.clone());
    let with = |pre: &str, v: &str| if v.is_empty() { None } else { Some(format!("{pre}{v}")) };
    let mut out: Vec<String> = vec![];
    match style {
        "apa" => {
            let mut a: Vec<String> = names.iter().map(|(g, f)| if g.is_empty() { f.clone() } else { format!("{f}, {}", initials(g, true)) }).collect();
            let who = if a.len() > 20 { let l = a.pop().unwrap(); a.truncate(19); format!("{}, … {l}", a.join(", ")) }
                else if a.len() == 2 { format!("{}, & {}", a[0], a[1]) } else { list(&a, ", & ") };
            let when = format!("({}).", year.as_deref().unwrap_or("n.d."));
            if who.is_empty() { out.extend([stop(&w.title), when]) } else { out.extend([stop(&who), when, stop(&w.title)]) }
            let vol = format!("{}{}", w.volume, if w.issue.is_empty() { String::new() } else { format!("({})", w.issue) });
            if !w.venue.is_empty() {
                out.push(match k {
                    Kind::Conference => stop(&format!("In {}{}", w.venue, if pages.is_empty() { String::new() } else { format!(" ({} {pages})", if many { "pp." } else { "p." }) })),
                    _ => stop(&[Some(w.venue.clone()), with("", &vol), with("", &pages)].into_iter().flatten().collect::<Vec<_>>().join(", ")),
                });
            }
        }
        "mla" => {
            let flip = |(g, f): &(String, String)| if g.is_empty() { f.clone() } else { format!("{f}, {g}") };
            let plain = |(g, f): &(String, String)| format!("{g} {f}").trim().to_string();
            match &names[..] {
                [] => {}
                [a] => out.push(stop(&flip(a))),
                [a, b] => out.push(stop(&format!("{}, and {}", flip(a), plain(b)))),
                [a, ..] => out.push(format!("{}, et al.", flip(a))),
            }
            out.push(format!("“{}”", stop(&w.title)));
            let pp = with(if many { "pp. " } else { "p. " }, &pages);
            out.push(stop(&[with("", &w.venue), with("vol. ", &w.volume), with("no. ", &w.issue), year.clone(), pp].into_iter().flatten().collect::<Vec<_>>().join(", ")));
        }
        "ieee" => {
            let a: Vec<String> = names.iter().map(|(g, f)| format!("{} {f}", initials(g, true)).trim().to_string()).collect();
            let who = if a.len() > 6 { format!("{} et al.", a[0]) } else { list(&a, ", and ") };
            let t = w.title.trim();
            let title = if t.ends_with(['?', '!']) { format!("“{t}”") } else { format!("“{},”", t.trim_end_matches('.')) };
            let venue = if k == Kind::Conference { with("in ", &w.venue) } else { with("", &w.venue) };
            let rest = [venue, with("vol. ", &w.volume), with("no. ", &w.issue), with(if many { "pp. " } else { "p. " }, &pages), year.clone(),
                with("doi: ", &w.doi).or_else(|| with("arXiv:", &w.arxiv))].into_iter().flatten().collect::<Vec<_>>().join(", ");
            return format!("{}{title} {}", if who.is_empty() { String::new() } else { format!("{who}, ") }, stop(&rest));
        }
        _ => { // Vancouver
            let a: Vec<String> = names.iter().map(|(g, f)| format!("{f} {}", initials(g, false)).trim().to_string()).collect();
            if !a.is_empty() { out.push(if a.len() > 6 { format!("{}, et al.", a[..6].join(", ")) } else { stop(&a.join(", ")) }) }
            out.push(stop(&w.title));
            if !w.venue.is_empty() { out.push(stop(&w.venue)) }
            let vol = format!("{}{}", w.volume, if w.issue.is_empty() { String::new() } else { format!("({})", w.issue) });
            let mut y = year.clone().unwrap_or_default();
            if !vol.is_empty() { y += &format!(";{vol}") }
            if !pages.is_empty() { y += &format!(":{pages}") }
            if !y.is_empty() { out.push(stop(&y)) }
            if !w.doi.is_empty() { out.push(format!("doi:{}", w.doi)) } else if !link.is_empty() { out.push(link) }
            return out.join(" ");
        }
    }
    if !link.is_empty() { out.push(link) }
    out.join(" ")
}

/// Papers with their keys, as one text. Formatted styles are ordered the way the style asks.
pub fn export(list: &[(String, Work)], format: &str) -> Result<String> {
    Ok(match format {
        "bib" => list.iter().map(|(k, w)| bibtex(w, k)).collect::<Vec<_>>().join("\n"),
        "ris" => list.iter().map(|(_, w)| ris(w)).collect(),
        "apa" | "mla" => {
            let mut v: Vec<String> = list.iter().map(|(_, w)| styled(w, format)).collect();
            v.sort_by_key(|s| s.to_lowercase());
            v.join("\n\n") + "\n"
        }
        "ieee" | "vancouver" => {
            let n = |i: usize| match (list.len(), format) { (1, _) => String::new(), (_, "ieee") => format!("[{}] ", i + 1), _ => format!("{}. ", i + 1) };
            list.iter().enumerate().map(|(i, (_, w))| n(i) + &styled(w, format)).collect::<Vec<_>>().join("\n") + "\n"
        }
        _ => bail!("Unknown citation format"),
    })
}

/// Keys for papers that are not in the library.
pub fn with_keys(works: Vec<Work>) -> Vec<(String, Work)> {
    let mut used = std::collections::HashSet::new();
    works.into_iter().map(|w| {
        let base = key(&w);
        let k = (0..).map(|n| numbered(&base, n)).find(|k| !used.contains(k)).unwrap();
        used.insert(k.clone());
        (k, w)
    }).collect()
}

/// The library's papers, or some of them, with their keys.
pub fn from_library(c: &rusqlite::Connection, ids: Option<&[i64]>) -> Result<Vec<(String, Work)>> {
    db::works(c)?.into_iter().filter(|(id, _)| ids.is_none_or(|l| l.contains(id)))
        .map(|(id, w)| Ok((db::cite_key(c, id, &w)?, w))).collect()
}

/// Check the place for a .bib file before it is saved in the settings.
pub fn check_place(path: &str) -> Result<()> {
    if path.is_empty() { return Ok(()) }
    let p = Path::new(path);
    if !p.is_absolute() { bail!("Give the .bib file's full path, such as C:\\Users\\me\\thesis\\library.bib or /home/me/thesis/library.bib") }
    if !p.extension().is_some_and(|e| e.eq_ignore_ascii_case("bib")) { bail!("The file's name must end in .bib") }
    if !p.parent().is_some_and(Path::is_dir) { bail!("The folder for the .bib file doesn't exist") }
    ours(p)
}

fn ours(p: &Path) -> Result<()> {
    match std::fs::read(p) {
        Ok(b) if !b.is_empty() && !b.starts_with(MARK.as_bytes()) => bail!("{} already exists and wasn't made by PaperCow, so it was left alone. Choose another name.", p.display()),
        Ok(_) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => bail!("{} can't be read: {e}", p.display()),
    }
}

/// Bring the .bib files, the library's and the collections', up to date. Does nothing when none is set or nothing changed.
pub fn sync(app: &App) {
    let path = app.settings().bib_file;
    let mut bad: Vec<String> = vec![];
    if !path.is_empty() && let Err(e) = write(app, Path::new(&path), None) { bad.push(e.to_string()) }
    let files = shelf::bib_files(&app.db());
    for (id, path) in files.unwrap_or_default() { if let Err(e) = write(app, Path::new(&path), Some(id)) { bad.push(e.to_string()) } }
    *app.bib_problem.lock().unwrap() = (!bad.is_empty()).then(|| bad.join(" "));
}

/// Two lists in one file would overwrite each other. `but` is the collection being changed; None is the whole library.
pub fn check_free(app: &App, path: &str, but: Option<i64>) -> Result<()> {
    if path.is_empty() { return Ok(()) }
    let same = |a: &str| Path::new(a) == Path::new(path) || (cfg!(any(windows, target_os = "macos")) && a.replace('\\', "/").to_lowercase() == path.replace('\\', "/").to_lowercase());
    let used = shelf::bib_files(&app.db())?.iter().any(|(id, p)| Some(*id) != but && same(p)) || (but.is_some() && same(&app.settings().bib_file));
    if used { bail!("That .bib file is already kept up to date with another part of your library. Choose another name.") }
    Ok(())
}

fn write(app: &App, p: &Path, collection: Option<i64>) -> Result<()> {
    let list = {
        let c = app.db();
        let ids = match collection { Some(k) => shelf::scope(&c, &HashMap::from([("collection".to_string(), k.to_string())]))?, None => None };
        from_library(&c, ids.as_deref())?
    };
    let text = format!("{MARK}\n\n{}", export(&list, "bib")?);
    ours(p)?;
    if std::fs::read(p).is_ok_and(|b| b == text.as_bytes()) { return Ok(()) }
    let tmp = p.with_extension("bib.tmp");
    std::fs::write(&tmp, text).and_then(|_| std::fs::rename(&tmp, p)).map_err(|e| anyhow::anyhow!("{} can't be written: {e}", p.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Author;
    fn paper(names: &[&str]) -> Work {
        Work { title: "Deep nets & you".into(), year: Some(2020), venue: "Journal of Tests".into(), venue_type: "journal".into(), volume: "5".into(), issue: "2".into(), pages: "10-19".into(), doi: "10.1/x_y".into(),
            authors: names.iter().map(|n| Author { name: n.to_string(), ..Default::default() }).collect(), ..Default::default() }
    }
    #[test]
    fn splits_names() {
        let s = |n: &str| { let (g, f) = split(n); format!("{f}|{g}") };
        assert_eq!(s("Ludwig van Beethoven"), "van Beethoven|Ludwig");
        assert_eq!(s("Martin Luther King Jr."), "King Jr.|Martin Luther");
        assert_eq!(s("Curie, Marie"), "Curie|Marie");
        assert_eq!(s("The ATLAS Collaboration"), "The ATLAS Collaboration|");
        assert_eq!(s("Plato"), "Plato|");
        assert_eq!(initials("Jean-Paul K", true), "J.-P. K.");
    }
    #[test]
    fn styles() {
        let w = paper(&["Jane Q. Doe", "Ludwig van Beethoven"]);
        assert_eq!(styled(&w, "apa"), "Doe, J. Q., & van Beethoven, L. (2020). Deep nets & you. Journal of Tests, 5(2), 10–19. https://doi.org/10.1/x_y");
        assert_eq!(styled(&w, "mla"), "Doe, Jane Q., and Ludwig van Beethoven. “Deep nets & you.” Journal of Tests, vol. 5, no. 2, 2020, pp. 10–19. https://doi.org/10.1/x_y");
        assert_eq!(styled(&w, "ieee"), "J. Q. Doe and L. van Beethoven, “Deep nets & you,” Journal of Tests, vol. 5, no. 2, pp. 10–19, 2020, doi: 10.1/x_y.");
        assert_eq!(styled(&w, "vancouver"), "Doe JQ, van Beethoven L. Deep nets & you. Journal of Tests. 2020;5(2):10–19. doi:10.1/x_y");
        assert!(styled(&paper(&["A B", "C D", "E F"]), "apa").starts_with("B, A., D, C., & F, E. (2020)."));
    }
    #[test]
    fn bibtex_is_escaped_and_keys_are_unique() {
        let b = bibtex(&paper(&["Ludwig van Beethoven", "Test Team"]), "k");
        assert!(b.contains("title = {{Deep nets \\& you}}") && b.contains("author = {van Beethoven, Ludwig and {Test Team}}") && b.contains("pages = {10--19}") && b.contains("doi = {10.1/x_y}"), "{b}");
        let k: Vec<String> = with_keys(vec![paper(&["A B"]), paper(&["A B"]), paper(&["A B"])]).into_iter().map(|x| x.0).collect();
        assert_eq!(k, ["b2020deep", "b2020deepa", "b2020deepb"]);
    }
}
