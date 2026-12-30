//! The whole library as one .zip file, and bringing one back.
//!
//! A restore is unpacked and checked right away, but only takes the library's
//! place the next time the program starts, before anything has it open. The
//! library that was there is kept in a folder of its own.

use crate::{config::Settings, http::now, insight::iso_day, pdf::MAX_PDF};
use anyhow::{Context, Result, anyhow, bail};
use rusqlite::Connection;
use serde_json::{Value, json};
use std::{fs::{self, File}, io::{Read, Seek, Write}, path::Path};
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

const FORMAT: u64 = 1;
const STAGED: &str = "restore";

/// Write a backup. API keys and saved lookups are left out.
pub fn write(dir: &Path, out: &mut File) -> Result<()> {
    let tmp = tempfile::tempdir_in(dir)?;
    let snap = tmp.path().join("library.db");
    // A copy taken in one go, so changes made meanwhile can't tear it.
    Connection::open(dir.join("library.db"))?.execute("VACUUM INTO ?1", [snap.to_str().context("the library's folder has an unusual name")?])?;
    let c = Connection::open(&snap)?;
    c.execute_batch("PRAGMA journal_mode=DELETE; DELETE FROM http_cache; VACUUM;")?;
    let ids: Vec<i64> = c.prepare("SELECT id FROM papers WHERE has_pdf=1 ORDER BY id")?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    let papers: i64 = c.query_row("SELECT COUNT(*) FROM papers", [], |r| r.get(0))?;
    drop(c);

    let mut z = ZipWriter::new(out);
    let packed = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated).large_file(true);
    let plain = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    z.start_file("papercow-backup.json", packed)?;
    z.write_all(json!({"app": "papercow", "format": FORMAT, "version": env!("CARGO_PKG_VERSION"), "made": now(), "papers": papers}).to_string().as_bytes())?;
    z.start_file("library.db", packed)?;
    std::io::copy(&mut File::open(&snap)?, &mut z)?;
    let mut s = Settings::load(dir)?;
    for k in [&mut s.openalex_key, &mut s.s2_key, &mut s.anthropic_key, &mut s.openai_key, &mut s.zotero_key, &mut s.bib_file] { k.clear() }
    z.start_file("settings.json", packed)?;
    z.write_all(&serde_json::to_vec_pretty(&s)?)?;
    for id in ids {
        // A paper removed since the copy was taken has no file any more.
        let Ok(mut f) = File::open(dir.join("pdf").join(format!("{id}.pdf"))) else { continue };
        z.start_file(format!("pdf/{id}.pdf"), plain)?;
        std::io::copy(&mut f, &mut z)?;
    }
    z.finish()?.flush()?;
    Ok(())
}

pub fn pending(dir: &Path) -> bool { dir.join(STAGED).is_dir() }
pub fn cancel(dir: &Path) -> Result<()> { if pending(dir) { fs::remove_dir_all(dir.join(STAGED))? } Ok(()) }

/// Unpack and check a backup, ready for the next start.
pub fn stage(dir: &Path, file: impl Read + Seek) -> Result<Value> {
    let not = || anyhow!("That file is not a PaperCow backup");
    let mut z = ZipArchive::new(file).map_err(|_| not())?;
    let mut text = String::new();
    z.by_name("papercow-backup.json").map_err(|_| not())?.take(10_000).read_to_string(&mut text).map_err(|_| not())?;
    let about: Value = serde_json::from_str(&text).map_err(|_| not())?;
    if about["app"] != "papercow" { return Err(not()) }
    if about["format"].as_u64().is_none_or(|f| f > FORMAT) { bail!("This backup was made by a newer PaperCow. Update PaperCow first.") }

    let tmp = tempfile::tempdir_in(dir)?;
    fs::create_dir(tmp.path().join("pdf"))?;
    for i in 0..z.len() {
        let mut f = z.by_index(i).context("The backup is damaged")?;
        // Only names a backup really has, so nothing can be written anywhere else.
        let name = f.name().map(|n| n.to_string()).unwrap_or_default();
        let is_pdf = name.strip_prefix("pdf/").and_then(|n| n.strip_suffix(".pdf")).is_some_and(|n| !n.is_empty() && n.len() < 19 && n.bytes().all(|b| b.is_ascii_digit()));
        if !(is_pdf || name == "library.db" || name == "settings.json") { continue }
        let mut o = File::create(tmp.path().join(&name))?;
        let n = std::io::copy(&mut (&mut f).take(if is_pdf { MAX_PDF as u64 + 1 } else { u64::MAX }), &mut o).context("The backup is damaged, or the disk is full")?;
        if is_pdf && n > MAX_PDF as u64 { bail!("The backup is damaged") }
    }
    let papers: i64 = {
        if !tmp.path().join("library.db").exists() { bail!("The backup is damaged") }
        let c = Connection::open(tmp.path().join("library.db"))?;
        let ok: String = c.query_row("PRAGMA quick_check", [], |r| r.get(0)).map_err(|_| anyhow!("The backup is damaged"))?;
        if ok != "ok" { bail!("The backup is damaged") }
        // Files on the other computer; the paths may mean nothing here.
        let _ = c.execute("UPDATE collections SET bib_file=''", []);
        c.query_row("SELECT COUNT(*) FROM papers", [], |r| r.get(0)).map_err(|_| not())?
    };
    let aside = (1..).map(|n| format!("before-restore-{}{}", iso_day(now()), if n == 1 { String::new() } else { format!("-{n}") })).find(|a| !dir.join(a).exists()).unwrap();
    fs::write(tmp.path().join("aside.txt"), &aside)?;
    cancel(dir)?;
    fs::rename(tmp.keep(), dir.join(STAGED))?;
    Ok(json!({"papers": papers, "made": about["made"], "aside": dir.join(aside).display().to_string()}))
}

/// Put a staged backup in place. Returns what to tell the user. If it stops
/// half way, the next start carries on where it left off.
pub fn apply(dir: &Path) -> Result<Option<String>> {
    let staged = dir.join(STAGED);
    if !staged.is_dir() { return Ok(None) }
    let name = fs::read_to_string(staged.join("aside.txt"))?;
    let aside = dir.join(name.trim());
    let (old, new) = (dir.join("library.db"), staged.join("library.db"));
    if new.exists() && old.exists() {
        // Fold the write-ahead log into the file. This fails while another PaperCow has the library open.
        let c = Connection::open(&old)?;
        let mode: String = c.query_row("PRAGMA journal_mode=DELETE", [], |r| r.get(0))?;
        if mode != "delete" { bail!("the library is open in another PaperCow") }
    }
    fs::create_dir_all(&aside)?;
    for part in ["library.db", "pdf"] {
        let (new, now) = (staged.join(part), dir.join(part));
        if !new.exists() { continue }
        if now.exists() { fs::rename(&now, aside.join(part))? }
        fs::rename(&new, &now)?;
    }
    // Settings and keys of this computer win; a fresh install takes those of the backup.
    if !dir.join("settings.json").exists() && staged.join("settings.json").exists() { fs::rename(staged.join("settings.json"), dir.join("settings.json"))? }
    fs::remove_dir_all(&staged)?;
    Ok(Some(format!("Your backup has been restored. The library that was here before is kept in {}. Delete that folder when you no longer need it.", aside.display())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{db, model::Work};
    use std::io::{Cursor, SeekFrom};
    fn library(title: &str, pdf: &[u8]) -> tempfile::TempDir {
        let t = tempfile::tempdir().unwrap();
        fs::create_dir(t.path().join("pdf")).unwrap();
        let mut c = db::open(t.path()).unwrap();
        let id = db::insert(&c, &Work { title: title.into(), ..Default::default() }, true).unwrap();
        db::set_text(&mut c, id, &["Some text that is long enough to index".into()]).unwrap();
        fs::write(t.path().join("pdf").join(format!("{id}.pdf")), pdf).unwrap();
        Settings { anthropic_key: "secret-key".into(), model: "m1".into(), ..Default::default() }.save(t.path()).unwrap();
        t
    }
    fn title(d: &Path) -> String { db::works(&db::open(d).unwrap()).unwrap()[0].1.title.clone() }

    #[test]
    fn a_backup_comes_back_and_the_old_library_is_kept() {
        let (a, b) = (library("From A", b"pdf A"), library("From B", b"pdf B"));
        let mut f = tempfile::tempfile().unwrap();
        write(a.path(), &mut f).unwrap();
        f.seek(SeekFrom::Start(0)).unwrap();
        let mut raw = vec![];
        f.read_to_end(&mut raw).unwrap();
        let mut z = ZipArchive::new(Cursor::new(&raw)).unwrap();
        let mut s = String::new();
        z.by_name("settings.json").unwrap().read_to_string(&mut s).unwrap();
        assert!(s.contains("m1") && !s.contains("secret-key"), "keys are not in the backup");

        let r = stage(b.path(), Cursor::new(&raw)).unwrap();
        assert_eq!(r["papers"], 1);
        assert_eq!(title(b.path()), "From B", "nothing changes until the next start");
        {
            let open = db::open(b.path()).unwrap();
            open.query_row("SELECT COUNT(*) FROM papers", [], |r| r.get::<_, i64>(0)).unwrap();
            assert!(apply(b.path()).is_err(), "not while the library is open elsewhere");
        }
        assert_eq!(title(b.path()), "From B");
        assert!(apply(b.path()).unwrap().unwrap().contains("before-restore-"));
        assert_eq!(title(b.path()), "From A");
        assert_eq!(fs::read(b.path().join("pdf").join("1.pdf")).unwrap(), b"pdf A");
        assert!(fs::read_to_string(b.path().join("settings.json")).unwrap().contains("secret-key"), "this computer's settings stay");
        let kept = fs::read_dir(b.path()).unwrap().flatten().find(|e| e.file_name().to_string_lossy().starts_with("before-restore")).unwrap().path();
        assert_eq!(title(&kept), "From B");
        assert_eq!(fs::read(kept.join("pdf").join("1.pdf")).unwrap(), b"pdf B");
        assert!(apply(b.path()).unwrap().is_none());
    }

    #[test]
    fn other_files_are_refused() {
        let t = library("Mine", b"x");
        assert!(stage(t.path(), Cursor::new(b"not a zip")).is_err());
        let zip = |files: &[(&str, &str)]| { let mut z = ZipWriter::new(Cursor::new(vec![])); for (n, b) in files { z.start_file(*n, SimpleFileOptions::default().compression_method(CompressionMethod::Stored)).unwrap(); z.write_all(b.as_bytes()).unwrap() } z.finish().unwrap() };
        assert!(stage(t.path(), zip(&[("a.txt", "x")])).is_err());
        assert!(stage(t.path(), zip(&[("papercow-backup.json", r#"{"app":"papercow","format":9}"#)])).unwrap_err().to_string().contains("newer"));
        assert!(stage(t.path(), zip(&[("papercow-backup.json", r#"{"app":"papercow","format":1}"#), ("../evil.txt", "x"), ("library.db", "junk")])).is_err());
        assert!(!t.path().parent().unwrap().join("evil.txt").exists() && !pending(t.path()));
        assert_eq!(fs::read_dir(t.path()).unwrap().flatten().filter(|e| e.path().is_dir()).count(), 1, "nothing is left behind");
    }
}
