//! `.roest`: a zip with `project.json` and the embedded pictures.

use crate::{Bundle, Error, FORMAT_VERSION, Project, Result, assets::Assets};
use oxidentity_lang::l;
use serde::{Deserialize, Serialize};
use std::io::{Cursor, Read, Write};
use std::path::Path;
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

/// Upper bound for one unpacked entry and for a whole archive.
const MAX_ENTRY: u64 = 200 << 20;
const MAX_TOTAL: u64 = 1 << 30;

#[derive(Serialize)]
struct Out<'a> {
    version: u32,
    name: &'a str,
    cards: &'a [Project],
}

#[derive(Deserialize)]
struct In {
    version: u32,
    #[serde(default)]
    name: String,
    /// Up to version 2 a file was a single card.
    cards: Option<Vec<Project>>,
}

pub fn to_bytes(b: &Bundle) -> Result<Vec<u8>> {
    let mut assets = Assets::default();
    for p in &b.cards {
        let mut p = p.clone();
        p.drop_unused_assets();
        assets.merge(&p.assets);
    }
    let mut z = ZipWriter::new(Cursor::new(vec![]));
    let opt = SimpleFileOptions::default();
    z.start_file("project.json", opt)?;
    z.write_all(&serde_json::to_vec_pretty(&Out { version: FORMAT_VERSION, name: &b.name, cards: &b.cards })?)?;
    let stored = opt.compression_method(zip::CompressionMethod::Stored);
    for (id, data) in assets.iter() {
        z.start_file(format!("assets/{}", id.trim_start_matches("asset:")), stored)?;
        z.write_all(data)?;
    }
    Ok(z.finish()?.into_inner())
}

pub fn from_bytes(bytes: &[u8]) -> Result<Bundle> {
    let mut json = None;
    let mut assets = Assets::default();
    read_zip(bytes, |name, data| {
        if name == "project.json" {
            json = Some(data);
        } else if let Some(id) = name.strip_prefix("assets/") {
            assets.insert_raw(format!("asset:{id}"), data);
        }
    })?;
    let mut b = parse(&json.ok_or_else(not_ours)?)?;
    for p in &mut b.cards {
        p.assets.merge(&assets);
        p.drop_unused_assets();
    }
    Ok(b)
}

fn not_ours() -> Error {
    Error::msg(l("Dit is geen OxIDentity-bestand.", "This is not an OxIDentity file."))
}

fn parse(json: &[u8]) -> Result<Bundle> {
    let i: In = serde_json::from_slice(json)?;
    if i.version > FORMAT_VERSION {
        return Err(Error::msg(l(
            "Dit bestand is gemaakt met een nieuwere versie van OxIDentity.",
            "This file was made with a newer version of OxIDentity.",
        )));
    }
    let mut b = match i.cards {
        Some(cards) => Bundle { name: i.name, cards },
        None => serde_json::from_slice::<Project>(json)?.into(),
    };
    if b.cards.is_empty() {
        return Err(not_ours());
    }
    b.cards.iter_mut().for_each(Project::sanitize);
    Ok(b)
}

/// Write to a temporary file first, so a crash never leaves half a project.
pub fn save(b: &Bundle, path: &Path) -> Result<()> {
    let bytes = to_bytes(b)?;
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = std::path::PathBuf::from(tmp);
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

pub fn load(path: &Path) -> Result<Bundle> {
    from_bytes(&std::fs::read(path)?)
}

/// Everything except pictures; only the first card of the first kind has those.
/// Much faster for an overview than `load`.
pub fn peek(path: &Path) -> Result<Bundle> {
    let mut z = ZipArchive::new(std::io::BufReader::new(std::fs::File::open(path)?))?;
    let mut read = |name: &str| -> Result<Vec<u8>> {
        let mut data = vec![];
        z.by_name(name)?.take(MAX_ENTRY + 1).read_to_end(&mut data)?;
        if data.len() as u64 > MAX_ENTRY {
            return Err(Error::msg(l("Het bestand is te groot.", "The file is too large.")));
        }
        Ok(data)
    };
    let mut b = parse(&read("project.json")?)?;
    let p = &mut b.cards[0];
    for id in p.used_assets(&p.records[..p.records.len().min(1)]) {
        // A missing picture is no reason to hide the project.
        if let Ok(d) = read(&format!("assets/{}", id.trim_start_matches("asset:"))) {
            p.assets.insert_raw(id, d);
        }
    }
    Ok(b)
}

/// Visit every file in a zip while guarding against zip bombs.
pub(crate) fn read_zip(bytes: &[u8], mut f: impl FnMut(String, Vec<u8>)) -> Result<()> {
    let mut z = ZipArchive::new(Cursor::new(bytes))?;
    let mut total = 0;
    for i in 0..z.len().min(20_000) {
        let entry = z.by_index(i)?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().to_string();
        let mut data = vec![];
        entry.take(MAX_ENTRY + 1).read_to_end(&mut data)?;
        total += data.len() as u64;
        if data.len() as u64 > MAX_ENTRY || total > MAX_TOTAL {
            return Err(Error::msg(l(
                "Het zip-bestand is uitgepakt te groot.",
                "The zip file is too large when unpacked.",
            )));
        }
        f(name, data);
    }
    Ok(())
}
