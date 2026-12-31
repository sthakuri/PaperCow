//! What the user draws on a page with a pen. Unlike a highlight, a line is
//! remembered by where it is, since there are no words to tie it to.

use crate::{db, http::now};
use anyhow::{Result, bail};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};

pub const COLORS: [&str; 4] = ["black", "blue", "red", "green"];

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Line {
    pub id: i64,
    pub page: usize,
    pub color: String,
    /// In thousandths of the page's width, at medium pressure.
    pub width: f64,
    /// x, y and pressure of each point, one after the other, all from 0 to 1.
    pub points: Vec<f64>,
}

/// Oldest first, so that newer lines are drawn over older ones.
pub fn all(c: &Connection, paper: i64) -> Result<Vec<Line>> {
    let mut s = c.prepare("SELECT id,page,color,width,points FROM ink WHERE paper_id=?1 ORDER BY id")?;
    Ok(s.query_map([paper], |r| Ok(Line { id: r.get(0)?, page: r.get::<_, i64>(1)? as usize, color: r.get(2)?, width: r.get(3)?, points: serde_json::from_str(&r.get::<_, String>(4)?).unwrap_or_default() }))?
        .collect::<rusqlite::Result<_>>()?)
}

pub fn add(c: &Connection, paper: i64, l: &Line) -> Result<i64> {
    db::get(c, paper)?;
    if l.page == 0 || l.points.is_empty() || !l.points.len().is_multiple_of(3) || !l.points.iter().all(|v| (0.0..=1.0).contains(v)) { bail!("That line can't be read") }
    if l.points.len() > 300_000 { bail!("That line is too long") }
    if !COLORS.contains(&l.color.as_str()) { bail!("Unknown color") }
    if !(0.5..=50.0).contains(&l.width) { bail!("Unknown line width") }
    c.execute("INSERT INTO ink(paper_id,page,color,width,points,at) VALUES(?1,?2,?3,?4,?5,?6)",
        params![paper, l.page as i64, l.color, l.width, serde_json::to_string(&l.points)?, now()])?;
    Ok(c.last_insert_rowid())
}

pub fn delete(c: &Connection, paper: i64, id: i64) -> Result<()> {
    c.execute("DELETE FROM ink WHERE id=?1 AND paper_id=?2", params![id, paper])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lines_are_kept_checked_and_go_with_their_paper() {
        let t = tempfile::tempdir().unwrap();
        let mut c = db::open(t.path()).unwrap();
        let id = db::insert(&c, &Default::default(), true).unwrap();
        let line = Line { page: 2, color: "red".into(), width: 3.0, points: vec![0.1, 0.2, 0.5, 0.3, 0.4, 1.0], ..Default::default() };
        let one = add(&c, id, &line).unwrap();
        add(&c, id, &Line { color: "black".into(), ..line.clone() }).unwrap();
        for bad in [Line { page: 0, ..line.clone() }, Line { points: vec![0.1, 0.2], ..line.clone() }, Line { points: vec![0.1, 1.2, 0.5], ..line.clone() },
            Line { points: vec![], ..line.clone() }, Line { color: "url(x)".into(), ..line.clone() }, Line { width: 0.0, ..line.clone() }] {
            assert!(add(&c, id, &bad).is_err(), "{bad:?}");
        }
        assert!(add(&c, id + 1, &line).is_err(), "no such paper");
        let l = all(&c, id).unwrap();
        assert_eq!((l.len(), l[0].id, l[0].page, &l[0].points), (2, one, 2, &line.points));
        delete(&c, id + 1, one).unwrap();
        assert_eq!(all(&c, id).unwrap().len(), 2, "belongs to another paper");
        delete(&c, id, one).unwrap();
        assert_eq!(all(&c, id).unwrap()[0].color, "black");
        db::delete(&mut c, &[id]).unwrap();
        assert_eq!(c.query_row("SELECT COUNT(*) FROM ink", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    }
}
