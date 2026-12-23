//! `{Field}` placeholders.
//!
//! * `{Naam}`            value of a column
//! * `{Naam|upper}`      filters: `upper`, `lower`, `initial`, `initials`, `binary`
//! * `{_nr}`, `{_nr:5}`  position in the batch, optionally zero-padded
//! * `{_date}`           today, `{_date:%d-%m-%Y}` with an explicit format
//! * `{_uid}`            chip serial number read from the card
//! * `{{` and `}}`       literal braces

use crate::Record;

pub struct Ctx<'a> {
    pub record: Option<&'a Record>,
    /// 1-based.
    pub number: usize,
    /// In the editor unresolved fields show their name instead of nothing.
    pub preview: bool,
}

enum Part<'a> {
    Lit(&'a str),
    Field { name: &'a str, arg: Option<&'a str>, filters: Vec<&'a str> },
}

fn parse(t: &str) -> Vec<Part<'_>> {
    let mut out = vec![];
    let mut rest = t;
    while let Some(i) = rest.find(['{', '}']) {
        if i > 0 {
            out.push(Part::Lit(&rest[..i]));
        }
        let tail = &rest[i..];
        if tail.starts_with("{{") || tail.starts_with("}}") {
            out.push(Part::Lit(&tail[..1]));
            rest = &tail[2..];
            continue;
        }
        match tail.find('}') {
            Some(end) if tail.starts_with('{') && end > 1 => {
                let mut segs = tail[1..end].split('|');
                let head = segs.next().unwrap().trim();
                // Only builtins take arguments, so columns may contain ':'.
                let (name, arg) = match head.split_once(':') {
                    Some((n, a)) if n.starts_with('_') => (n, Some(a)),
                    _ => (head, None),
                };
                out.push(Part::Field { name, arg, filters: segs.map(str::trim).collect() });
                rest = &tail[end + 1..];
            }
            _ => {
                out.push(Part::Lit(&tail[..1]));
                rest = &tail[1..];
            }
        }
    }
    if !rest.is_empty() {
        out.push(Part::Lit(rest));
    }
    out
}

pub fn names(t: &str) -> Vec<String> {
    parse(t)
        .into_iter()
        .filter_map(|p| match p {
            Part::Field { name, .. } => Some(name.to_string()),
            _ => None,
        })
        .collect()
}

pub fn expand(t: &str, ctx: &Ctx) -> String {
    let mut out = String::new();
    for p in parse(t) {
        match p {
            Part::Lit(s) => out.push_str(s),
            Part::Field { name, arg, filters } => {
                let mut v = match name {
                    "_nr" => {
                        let width = arg.and_then(|a| a.parse().ok()).unwrap_or(0usize).min(20);
                        format!("{:0width$}", ctx.number)
                    }
                    "_date" => today(arg.unwrap_or("%d-%m-%Y")),
                    _ => match ctx.record.and_then(|r| r.get(name)) {
                        Some(v) if !v.is_empty() || !ctx.preview => v.clone(),
                        _ if ctx.preview => name.trim_start_matches('_').to_string(),
                        _ => String::new(),
                    },
                };
                for f in filters {
                    v = match f {
                        "upper" => v.to_uppercase(),
                        "lower" => v.to_lowercase(),
                        "initial" => v.trim().chars().take(1).collect(),
                        "initials" => {
                            v.split_whitespace().filter_map(|w| w.chars().next()).map(|c| format!("{c}.")).collect()
                        }
                        "binary" => binary_lines(&v),
                        _ => v,
                    };
                }
                out.push_str(&v);
            }
        }
    }
    out
}

/// Three lines of 31 characters like on a travel document, but every byte of
/// the text is written in binary and separated by `<`.
fn binary_lines(s: &str) -> String {
    let bytes: Vec<String> = s.bytes().map(|b| format!("{b:08b}")).collect();
    let mut lines: Vec<String> = bytes.chunks(3).map(|c| format!("{:<<31}", c.join("<"))).collect();
    while lines.len() < 3 {
        lines.push("<".repeat(31));
    }
    lines.join("\n")
}

fn today(fmt: &str) -> String {
    use chrono::format::{Item, StrftimeItems};
    let items: Vec<_> = StrftimeItems::new(fmt).collect();
    // chrono panics while formatting an invalid pattern.
    if items.iter().any(|i| matches!(i, Item::Error)) {
        return fmt.to_string();
    }
    chrono::Local::now().format_with_items(items.iter()).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(t: &str, preview: bool) -> String {
        let r: Record =
            [("Naam", "jan de Vries"), ("Leeg", ""), ("a:b", "x")].map(|(k, v)| (k.to_string(), v.to_string())).into();
        expand(t, &Ctx { record: Some(&r), number: 7, preview })
    }

    #[test]
    fn expands() {
        assert_eq!(run("Hoi {Naam|upper}!", false), "Hoi JAN DE VRIES!");
        assert_eq!(run("{Naam|initials|upper}", false), "J.D.V.");
        let b = binary_lines("Hoi!");
        assert_eq!(b.lines().next().unwrap(), "01001000<01101111<01101001<<<<<");
        assert_eq!(b.lines().map(str::len).collect::<Vec<_>>(), [31, 31, 31]);
        assert_eq!(run("{_nr:4}", false), "0007");
        assert_eq!(run("{a:b}", false), "x");
        assert_eq!(run("[{Leeg}{Weg}]", false), "[]");
        assert_eq!(run("[{Leeg}|{Weg}]", true), "[Leeg|Weg]");
        assert_eq!(run("{{x}} {} {open", false), "{x} {} {open");
        assert_eq!(run("{_date:%Q}", false), "%Q");
    }
}
