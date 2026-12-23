//! Import people / card data from CSV and spreadsheets.

use crate::{Error, Project, Record, Result, assets::Assets};
use calamine::{Data, Reader};
use oxidentity_lang::{l, tr};
use std::collections::HashSet;
use std::path::Path;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Table {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

pub const EXTENSIONS: &[&str] = &["csv", "txt", "tsv", "xlsx", "xlsm", "xls", "xlsb", "ods"];

pub fn load_table(path: &Path) -> Result<Table> {
    let ext = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    match ext.as_str() {
        "csv" | "txt" | "tsv" => parse_csv(&std::fs::read(path)?),
        _ => load_sheet(path),
    }
}

/// Text from Windows programs is often UTF-16 or Windows-1252.
pub(crate) fn decode_text(bytes: &[u8]) -> String {
    if let Some((enc, _)) = encoding_rs::Encoding::for_bom(bytes) {
        return enc.decode(bytes).0.into_owned();
    }
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => encoding_rs::WINDOWS_1252.decode(bytes).0.into_owned(),
    }
}

pub fn parse_csv(bytes: &[u8]) -> Result<Table> {
    let text = decode_text(bytes);
    let first = text.lines().next().unwrap_or("");
    // Dutch Excel writes semicolons; pick whichever separator the header uses most.
    let delim =
        b";,\t|".iter().copied().max_by_key(|d| (first.bytes().filter(|b| b == d).count(), *d == b';')).unwrap();
    let mut rdr =
        csv::ReaderBuilder::new().delimiter(delim).flexible(true).has_headers(false).from_reader(text.as_bytes());
    let mut rows = vec![];
    for r in rdr.records() {
        let r = r.map_err(|e| Error::msg(format!("CSV: {e}")))?;
        rows.push(r.iter().map(|s| s.trim().to_string()).collect());
    }
    table(rows)
}

fn load_sheet(path: &Path) -> Result<Table> {
    let err = |e: calamine::Error| Error::msg(format!("Spreadsheet: {e}"));
    let mut wb = calamine::open_workbook_auto(path).map_err(err)?;
    let range = wb
        .worksheet_range_at(0)
        .ok_or_else(|| Error::msg(l("De spreadsheet heeft geen werkblad.", "The spreadsheet has no worksheet.")))?
        .map_err(err)?;
    let cell = |c: &Data| match c {
        // A personnel number must not turn into "1234.0".
        Data::Float(f) if f.fract() == 0.0 && f.abs() < 1e15 => format!("{}", *f as i64),
        Data::DateTime(d) => match d.as_datetime() {
            Some(d) if d.time() == Default::default() => d.format("%d-%m-%Y").to_string(),
            Some(d) => d.format("%d-%m-%Y %H:%M").to_string(),
            None => d.to_string(),
        },
        Data::Empty => String::new(),
        c => c.to_string().trim().to_string(),
    };
    table(range.rows().map(|r| r.iter().map(cell).collect()).collect())
}

fn table(mut rows: Vec<Vec<String>>) -> Result<Table> {
    rows.retain(|r| r.iter().any(|c| !c.is_empty()));
    if rows.is_empty() {
        return Err(Error::msg(l("Het bestand bevat geen gegevens.", "The file contains no data.")));
    }
    let mut columns: Vec<String> = vec![];
    for (i, name) in rows.remove(0).into_iter().enumerate() {
        // Braces and pipes would break the {placeholder} syntax.
        let clean: String = name.chars().filter(|c| !"{}|".contains(*c)).collect();
        let mut clean = clean.trim().trim_start_matches('_').to_string();
        if clean.is_empty() {
            clean = tr!("Kolom {}", "Column {}", i + 1);
        }
        let base = clean.clone();
        let mut n = 2;
        while columns.contains(&clean) {
            clean = format!("{base} {n}");
            n += 1;
        }
        columns.push(clean);
    }
    for r in &mut rows {
        r.resize(columns.len(), String::new());
    }
    Ok(Table { columns, rows })
}

/// Put a table in the project. Cells that name a picture inside `photo_dir`
/// are embedded. Returns the number of embedded pictures and any that were
/// named but not found. A new version of the list keeps what is known about
/// printed cards.
pub fn import(p: &mut Project, t: &Table, photo_dir: Option<&Path>, append: bool) -> (usize, Vec<String>) {
    let mut old = vec![];
    if !append {
        old = std::mem::take(&mut p.records);
        p.fields.clear();
    }
    for c in &t.columns {
        if !p.fields.contains(c) {
            p.fields.push(c.clone());
        }
    }
    let (mut found, mut missing) = (0, vec![]);
    for row in &t.rows {
        let mut rec = Record::new();
        for (c, v) in t.columns.iter().zip(row) {
            let mut v = v.clone();
            // An id in the data could only point at something unrelated.
            if Assets::is_id(&v) {
                v.clear();
            }
            if is_image_name(&v) {
                match photo_dir.and_then(|d| find_photo(d, &v)).and_then(|b| p.assets.add_image(&b).ok()) {
                    Some(id) => {
                        found += 1;
                        v = id;
                    }
                    None => missing.push(v.clone()),
                }
            }
            rec.insert(c.clone(), v);
        }
        p.records.push(rec);
    }
    crate::track::carry_over(&old, &mut p.records);
    (found, missing)
}

/// Add the people of another kind of card, with the values of the fields that
/// have the same name. People who are already there are left out. Returns their
/// number and the fields that were filled.
pub fn copy_people(from: &Project, to: &mut Project) -> (usize, Vec<String>) {
    let pairs: Vec<(&String, String)> = to
        .fields
        .iter()
        .filter_map(|t| Some((from.fields.iter().find(|f| f.to_lowercase() == t.to_lowercase())?, t.clone())))
        .collect();
    if pairs.is_empty() {
        return (0, vec![]);
    }
    let shared = |r: &Record, name: fn(&(&String, String)) -> String| -> Vec<String> {
        pairs.iter().map(|p| r.get(&name(p)).cloned().unwrap_or_default()).collect()
    };
    let mut known: HashSet<_> = to.records.iter().map(|r| shared(r, |p| p.1.clone())).collect();
    let before = to.records.len();
    for r in &from.records {
        let values = shared(r, |p| p.0.clone());
        if values.iter().all(String::is_empty) || !known.insert(values.clone()) {
            continue;
        }
        let mut new: Record = to.fields.iter().map(|f| (f.clone(), String::new())).collect();
        new.extend(pairs.iter().map(|p| p.1.clone()).zip(values));
        to.records.push(new);
    }
    let fields = pairs.into_iter().map(|p| p.1).collect();
    to.assets.merge(&from.assets);
    to.drop_unused_assets();
    (to.records.len() - before, fields)
}

fn is_image_name(v: &str) -> bool {
    let l = v.to_lowercase();
    [".jpg", ".jpeg", ".png", ".bmp", ".gif", ".webp", ".tif", ".tiff"].iter().any(|e| l.ends_with(e))
}

/// Only the file name is used, so data cannot reach outside the chosen folder.
fn find_photo(dir: &Path, name: &str) -> Option<Vec<u8>> {
    let base = name.rsplit(['/', '\\']).next()?;
    if base.is_empty() || base == ".." {
        return None;
    }
    if let Ok(b) = std::fs::read(dir.join(base)) {
        return Some(b);
    }
    let hit =
        std::fs::read_dir(dir).ok()?.flatten().find(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case(base))?;
    std::fs::read(hit.path()).ok()
}

pub fn to_csv(p: &Project) -> Result<Vec<u8>> {
    let mut w = csv::WriterBuilder::new().delimiter(b';').from_writer(b"\xEF\xBB\xBF".to_vec());
    let err = |e: csv::Error| Error::msg(e.to_string());
    let mut cols = p.fields.clone();
    let kept = crate::track::KEPT.iter().filter(|k| p.records.iter().any(|r| r.contains_key(**k)));
    cols.extend(kept.map(|k| k.to_string()));
    w.write_record(&cols).map_err(err)?;
    for r in &p.records {
        w.write_record(cols.iter().map(|c| r.get(c).map(String::as_str).unwrap_or(""))).map_err(err)?;
    }
    w.into_inner().map_err(|e| Error::msg(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn people_go_to_another_card() {
        let rec = |v: &[(&str, &str)]| v.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect::<Record>();
        let mut from = Project { fields: vec!["Naam".into(), "Zone".into()], ..Default::default() };
        from.records = vec![rec(&[("Naam", "An"), ("Zone", "A"), ("_printed", "x")]), rec(&[("Naam", "Bo")]), rec(&[])];
        let mut to = Project { fields: vec!["naam".into(), "Uitgever".into()], ..Default::default() };
        to.records = vec![rec(&[("naam", "Bo"), ("Uitgever", "MvC")])];
        assert_eq!(copy_people(&from, &mut to), (1, vec!["naam".to_string()]));
        assert_eq!(to.records[1], rec(&[("naam", "An"), ("Uitgever", "")]));
        assert_eq!(copy_people(&from, &mut to).0, 0);
        to.fields = vec!["Iets".into()];
        assert_eq!(copy_people(&from, &mut to), (0, vec![]));
    }

    #[test]
    fn csv_variants() {
        let t = parse_csv("Naam;Nr\nJosé;007\n;\n".as_bytes()).unwrap();
        assert_eq!(t.columns, ["Naam", "Nr"]);
        assert_eq!(t.rows, [["José", "007"]]);
        let t = parse_csv(b"Naam,Naam,\n\"a,b\",Jos\xE9\n").unwrap();
        assert_eq!(t.columns, ["Naam", "Naam 2", "Kolom 3"]);
        assert_eq!(t.rows, [["a,b", "José", ""]]);
        let utf16: Vec<u8> =
            [0xFF, 0xFE].into_iter().chain("A\tB\n1\t2".encode_utf16().flat_map(|u| u.to_le_bytes())).collect();
        assert_eq!(parse_csv(&utf16).unwrap().rows, [["1", "2"]]);
        assert!(parse_csv(b"").is_err());
    }
}
