//! `oxidentity-cli`: the same functions without a window.

use oxidentity_app::{batch::*, chip};
use oxidentity_core::{badgemaker, data, file, render::Renderer};
use oxidentity_lang::{l, tr};
use oxidentity_print::{DriverSettings, profile::single_sided};
use std::path::{Path, PathBuf};

const HELP_NL: &str = "\
Gebruik:
  oxidentity-cli printers                               printers tonen
  oxidentity-cli lezers                                 kaartlezers tonen
  oxidentity-cli lees                                   kaart op de eerste lezer uitlezen
  oxidentity-cli inspect  <bestand.bm>                  structuur tonen, zonder persoonsgegevens
  oxidentity-cli flipper lees <bestand.nfc>             Flipper .nfc-bestand tonen
  oxidentity-cli flipper ndef <ontwerp> <uit.nfc>       NFC-inhoud als Flipper .nfc-bestand
  oxidentity-cli import   <bestand.bm|zip|xml> <uit.roest>
  oxidentity-cli pdf      <ontwerp> <uit.pdf>  [opties]
  oxidentity-cli vel      <ontwerp> <uit.pdf>  [opties]  meerdere kaarten per A4
  oxidentity-cli png      <ontwerp> <map>      [opties]
  oxidentity-cli print    <ontwerp> <printer>  [opties]
Opties:
  --data <csv|xlsx>    gegevens inlezen (foto's uit dezelfde map)
  --rijen 1-5,8        alleen deze kaarten
  --sjabloon <naam>    welk sjabloon, als er meer in het project zitten
  --kant voor|achter   één kant printen, voor printers als de Zenius
  --optie Naam=Waarde  driveroptie (Linux/macOS)";

const HELP_EN: &str = "\
Usage:
  oxidentity-cli printers                             list printers
  oxidentity-cli readers                              list card readers
  oxidentity-cli read                                 read the card on the first reader
  oxidentity-cli inspect  <file.bm>                   show the structure, without personal data
  oxidentity-cli flipper read <file.nfc>              show a Flipper .nfc file
  oxidentity-cli flipper ndef <design> <out.nfc>      NFC content as a Flipper .nfc file
  oxidentity-cli import   <file.bm|zip|xml> <out.roest>
  oxidentity-cli pdf      <design> <out.pdf>  [options]
  oxidentity-cli sheet    <design> <out.pdf>  [options]  several cards per A4
  oxidentity-cli png      <design> <folder>   [options]
  oxidentity-cli print    <design> <printer>  [options]
Options:
  --data <csv|xlsx>    import data (photos from the same folder)
  --rows 1-5,8         only these cards
  --template <name>    which template, if the project holds several
  --side front|back    print one side, for printers such as the Zenius
  --option Name=Value  driver option (Linux/macOS)";

fn main() {
    oxidentity_lang::set_english(oxidentity_app::system_english());
    if let Err(e) = run() {
        eprintln!("{}: {e}", l("Fout", "Error"));
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut opt = |name: &str| -> Result<Option<String>, String> {
        let Some(i) = args.iter().position(|a| a == name) else { return Ok(None) };
        if i + 1 >= args.len() {
            return Err(tr!("{name} heeft een waarde nodig", "{name} needs a value"));
        }
        args.remove(i);
        Ok(Some(args.remove(i)))
    };
    let data_file = opt("--data")?;
    let rows = opt("--rijen")?.or(opt("--rows")?);
    let template = opt("--sjabloon")?.or(opt("--template")?);
    let sides = match opt("--kant")?.or(opt("--side")?).as_deref() {
        None => Sides::Both,
        Some("voor" | "front") => Sides::Front,
        Some("achter" | "back") => Sides::Back,
        Some(x) => return Err(tr!("Onbekende kant: {x}", "Unknown side: {x}")),
    };
    let mut settings = DriverSettings::default();
    while let Some(o) = opt("--optie")?.or(opt("--option")?) {
        let (k, v) = o.split_once('=').ok_or(l("--optie verwacht Naam=Waarde", "--option expects Name=Value"))?;
        settings.options.insert(k.into(), v.into());
    }
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    let s = |e: &dyn std::fmt::Display| e.to_string();
    match a[..] {
        ["printers"] => {
            for p in oxidentity_print::printers().map_err(|e| s(&e))? {
                let brand = oxidentity_print::profile::detect(&p).map_or("", |b| b.brand);
                println!("{p}\t{brand}");
            }
            Ok(())
        }
        ["lezers" | "readers"] => {
            let r = oxidentity_nfc::reader::Readers::new().map_err(|e| s(&e))?;
            r.list().map_err(|e| s(&e))?.iter().for_each(|r| println!("{r}"));
            Ok(())
        }
        ["lees" | "read"] => {
            let r = oxidentity_nfc::reader::Readers::new().map_err(|e| s(&e))?;
            let name = r
                .list()
                .map_err(|e| s(&e))?
                .into_iter()
                .next()
                .ok_or(l("Geen kaartlezer gevonden", "No card reader found"))?;
            let mut c = r.connect(&name).map_err(|e| s(&e))?;
            println!("{}", chip::describe(&mut c, &[]).map_err(|e| s(&e))?.1);
            Ok(())
        }
        ["inspect", f] => {
            println!("{}", badgemaker::inspect(Path::new(f)).map_err(|e| s(&e))?);
            Ok(())
        }
        ["flipper", "lees" | "read", f] => {
            let t = std::fs::read_to_string(f).map_err(|e| s(&e))?;
            print!("{}", oxidentity_nfc::flipper::Dump::parse(&t).map_err(|e| s(&e))?.describe());
            Ok(())
        }
        ["flipper", "ndef", design, out] => {
            let cards = file::load(Path::new(design)).map_err(|e| s(&e))?.cards;
            let p = match &template {
                Some(t) => cards
                    .into_iter()
                    .find(|c| c.name.to_lowercase() == t.to_lowercase())
                    .ok_or_else(|| l("Dit sjabloon is er niet", "There is no such template").to_string())?,
                None if cards.len() == 1 => cards.into_iter().next().unwrap(),
                None => {
                    return Err(l(
                        "Dit project heeft meer sjablonen. Kies er een met --sjabloon.",
                        "This project holds several templates. Choose one with --template.",
                    )
                    .into());
                }
            };
            let msg = chip::ndef_message(&p, p.records.first(), 1)?
                .ok_or_else(|| l("Dit ontwerp heeft geen NFC-inhoud", "This design has no NFC content").to_string())?;
            let d = oxidentity_nfc::flipper::Dump::from_ndef(&msg).map_err(|e| s(&e))?;
            std::fs::write(out, d.to_text()).map_err(|e| s(&e))?;
            println!("{}", tr!("{out} geschreven", "{out} written"));
            Ok(())
        }
        ["import", f, out] => {
            let i = badgemaker::import(Path::new(f)).map_err(|e| s(&e))?;
            i.report.iter().for_each(|r| println!("- {r}"));
            file::save(&i.project.into(), Path::new(out)).map_err(|e| s(&e))
        }
        [cmd @ ("pdf" | "vel" | "sheet" | "png" | "print"), design, out] => {
            let mut cards = file::load(Path::new(design)).map_err(|e| s(&e))?.cards;
            let names = || cards.iter().map(|c| format!("\n  {}", c.name)).collect::<String>();
            let i = match &template {
                Some(t) => cards.iter().position(|c| c.name.to_lowercase() == t.to_lowercase()).ok_or_else(|| {
                    tr!("Dit sjabloon is er niet. Wel:{}", "There is no such template. Available:{}", names())
                })?,
                None if cards.len() == 1 => 0,
                None => {
                    return Err(tr!(
                        "Dit project heeft meer sjablonen. Kies er een met --sjabloon:{}",
                        "This project holds several templates. Choose one with --template:{}",
                        names()
                    ));
                }
            };
            let mut p = cards.swap_remove(i);
            if let Some(d) = data_file {
                let d = Path::new(&d);
                let t = data::load_table(d).map_err(|e| s(&e))?;
                let dir = d.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
                let (_, missing) = data::import(&mut p, &t, Some(dir), false);
                missing.iter().for_each(|m| eprintln!("{}: {m}", l("Foto niet gevonden", "Photo not found")));
            }
            if sides == Sides::Back && p.back.is_none() {
                return Err(l("Dit ontwerp heeft geen achterkant", "This design has no back").into());
            }
            if cmd == "print" && sides == Sides::Both && p.back.is_some() && single_sided(out) {
                return Err(l(
                    "Deze printer print één kant per keer. Kies --kant voor of --kant achter.",
                    "This printer prints one side at a time. Choose --side front or --side back.",
                )
                .into());
            }
            p = one_pass(&p, sides);
            let target = match cmd {
                "pdf" => Target::PdfCards(out.into()),
                "vel" | "sheet" => Target::PdfSheet(out.into()),
                "png" => {
                    std::fs::create_dir_all(out).map_err(|e| s(&e))?;
                    Target::Png(PathBuf::from(out))
                }
                _ => {
                    let mag = oxidentity_print::profile::detect(out).and_then(|p| p.mag).unwrap_or([""; 3]);
                    Target::CardPrinter { printer: out.into(), settings, mag: mag.map(String::from) }
                }
            };
            let rows = match rows {
                Some(r) => parse_rows(&r, p.records.len())?,
                None => (0..p.records.len()).collect(),
            };
            let mut r = Renderer::new();
            let b = Batch { project: &p, rows, copies: 1, rotate_back: false };
            b.problems(&r, Some(&target)).iter().for_each(|w| eprintln!("{}: {w}", l("Let op", "Note")));
            let n = b.run(&mut r, &target, &mut |_, _| true)?;
            println!("{}", tr!("{n} kaart(en) klaar", "{n} card(s) done"));
            Ok(())
        }
        _ => {
            println!("{}", l(HELP_NL, HELP_EN));
            Ok(())
        }
    }
}
