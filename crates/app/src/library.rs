//! The projects on this computer: the project folder plus recently used files.

use crate::batch::display_name;
use oxidentity_core::{
    file,
    render::{Card, Pixmap, Renderer},
    track,
};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

pub struct Person {
    /// Kind of card within the project, and place in its list.
    pub card: usize,
    pub index: usize,
    pub card_name: String,
    pub name: String,
    pub printed: String,
    /// Everything about this person in lower case.
    text: String,
}

pub struct Entry {
    pub path: PathBuf,
    pub name: String,
    /// The project folder it sits in, if any: the first subfolder under the
    /// projects folder. `None` for projects straight in the folder or opened
    /// from elsewhere.
    pub group: Option<String>,
    pub modified: SystemTime,
    pub size_mm: (f32, f32),
    /// Number of kinds of card.
    pub cards: usize,
    pub people: Vec<Person>,
    pub printed: usize,
    /// `None` when the file cannot be read.
    pub picture: Option<Pixmap>,
}

pub enum Found {
    /// All projects there are, newest first.
    List(Vec<PathBuf>),
    /// The project folder's own subfolders, by name, so even empty ones show.
    Folders(Vec<String>),
    /// One that is new or has changed.
    Entry(Box<Entry>),
}

/// Where new projects go.
pub fn folder() -> Option<PathBuf> {
    Some(dirs::document_dir().or_else(dirs::home_dir)?.join("OxIDentity"))
}

fn modified(p: &Path) -> Option<SystemTime> {
    let m = std::fs::metadata(p).ok()?;
    if m.is_file() { m.modified().ok() } else { None }
}

fn is_project(p: &Path) -> bool {
    p.extension().is_some_and(|e| e == "roest" || e == "kevcard")
}

/// Collect project files in `dir` and its subfolders, a few levels deep, so
/// people can sort their projects into their own folders.
fn walk(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let p = e.path();
        let hidden = p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'));
        if hidden {
            continue;
        }
        if p.is_dir() {
            if depth > 0 {
                walk(&p, depth - 1, out);
            }
        } else if is_project(&p) {
            out.push(p);
        }
    }
}

/// The project folder a file sits in: the first subfolder under `root`, or
/// `None` when the file is straight in `root` or lives somewhere else.
fn group_of(path: &Path, root: Option<&Path>) -> Option<String> {
    let rel = path.strip_prefix(root?).ok()?;
    let mut parts = rel.components();
    let first = parts.next()?;
    // Only a folder if there is something after it (the file itself).
    parts.next().map(|_| first.as_os_str().to_string_lossy().into_owned())
}

pub fn scan(folder: Option<&Path>, recent: &[PathBuf], known: &BTreeMap<PathBuf, SystemTime>, out: &dyn Fn(Found)) {
    let mut inside = vec![];
    if let Some(d) = folder {
        walk(d, 4, &mut inside);
    }
    let mut all: Vec<(SystemTime, PathBuf)> = vec![];
    for p in inside.into_iter().chain(recent.iter().cloned()).filter(|p| is_project(p)) {
        if !all.iter().any(|(_, q)| *q == p)
            && let Some(t) = modified(&p)
        {
            all.push((t, p));
        }
    }
    all.sort_by(|a, b| b.cmp(a));
    out(Found::List(all.iter().map(|(_, p)| p.clone()).collect()));
    if let Some(d) = folder {
        let mut dirs: Vec<String> = std::fs::read_dir(d)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().is_dir())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| !n.starts_with('.'))
            .collect();
        dirs.sort_by_key(|s| s.to_lowercase());
        out(Found::Folders(dirs));
    }
    let mut r = None;
    for (t, p) in all {
        if known.get(&p) != Some(&t) {
            let group = group_of(&p, folder);
            out(Found::Entry(Box::new(read(p, group, t, r.get_or_insert_with(Renderer::new)))));
        }
    }
}

fn read(path: PathBuf, group: Option<String>, modified: SystemTime, r: &mut Renderer) -> Entry {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let Ok(b) = file::peek(&path) else {
        return Entry {
            cards: 0,
            path,
            name: stem,
            group,
            modified,
            size_mm: (85.6, 54.0),
            people: vec![],
            printed: 0,
            picture: None,
        };
    };
    let p = &b.cards[0];
    let card = Card { record: p.records.first(), number: 1, preview: true };
    let all =
        b.cards.iter().enumerate().flat_map(|(c, p)| p.records.iter().enumerate().map(move |(i, r)| (c, p, i, r)));
    let people: Vec<_> = all
        .map(|(card, p, index, rec)| Person {
            card,
            index,
            card_name: p.name.clone(),
            name: display_name(p, rec),
            printed: track::label(rec),
            text: rec.values().map(|v| v.to_lowercase()).collect::<Vec<_>>().join("\n"),
        })
        .collect();
    Entry {
        modified,
        group,
        name: if b.name.trim().is_empty() { stem } else { b.name.clone() },
        cards: b.cards.len(),
        size_mm: p.size_mm,
        printed: people.iter().filter(|p| !p.printed.is_empty()).count(),
        people,
        picture: Some(r.side(p, &p.front, card, 5.0)),
        path,
    }
}

impl Entry {
    /// People for whom every word of `query` (in lower case) occurs somewhere.
    pub fn search(&self, query: &str) -> impl Iterator<Item = &Person> {
        self.people.iter().filter(move |p| query.split_whitespace().all(|w| p.text.contains(w)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use oxidentity_core::{Bundle, Project, Record};
    use std::cell::RefCell;

    #[test]
    fn finds_projects_and_people() {
        let d = tempfile::tempdir().unwrap();
        let mut p = Project { fields: vec!["Naam".into()], ..Default::default() };
        for n in ["Jan Jansen", "Piet Pietersen"] {
            p.records.push(Record::from([("Naam".into(), n.into())]));
        }
        track::set_printed(&mut p.records[1], "2026-12-31 23:59", 1);
        let a = d.path().join("a.roest");
        file::save(&Bundle { name: "Club".into(), cards: vec![Project::default(), p] }, &a).unwrap();
        std::fs::write(d.path().join("kapot.roest"), "x").unwrap();
        std::fs::write(d.path().join("brief.txt"), "x").unwrap();
        // A project in a subfolder: its own group.
        std::fs::create_dir(d.path().join("Werk")).unwrap();
        file::save(&Bundle { name: "Baas".into(), cards: vec![Project::default()] }, &d.path().join("Werk/b.roest"))
            .unwrap();

        let seen = RefCell::new((vec![], vec![]));
        let run = |known: &BTreeMap<_, _>| {
            *seen.borrow_mut() = Default::default();
            // A recent file inside the folder counts once, one that is gone not at all.
            let recent = [a.clone(), d.path().join("weg.roest")];
            scan(Some(d.path()), &recent, known, &|f| match f {
                Found::List(l) => seen.borrow_mut().0 = l,
                Found::Entry(e) => seen.borrow_mut().1.push(*e),
                Found::Folders(_) => {}
            });
        };
        run(&BTreeMap::new());
        let known: BTreeMap<_, _> = {
            let s = seen.borrow();
            assert_eq!((s.0.len(), s.1.len()), (3, 3));
            let club = s.1.iter().find(|e| e.name == "Club").unwrap();
            assert_eq!((club.people.len(), club.printed), (2, 1));
            assert_eq!(club.group, None);
            assert_eq!(club.search("piet 2026").map(|p| (p.card, p.index)).collect::<Vec<_>>(), [(1, 1)]);
            assert_eq!(club.search("jan piet").count(), 0);
            assert!(s.1.iter().any(|e| e.name == "kapot" && e.picture.is_none()));
            // The subfolder project is grouped under its folder.
            let baas = s.1.iter().find(|e| e.name == "Baas").unwrap();
            assert_eq!(baas.group.as_deref(), Some("Werk"));
            s.1.iter().map(|e| (e.path.clone(), e.modified)).collect()
        };
        run(&known);
        assert_eq!((seen.borrow().0.len(), seen.borrow().1.len()), (3, 0));
    }
}
