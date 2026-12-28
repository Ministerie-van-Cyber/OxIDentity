use crate::*;
use oxidentity_lang::{l, tr};
use std::io::Write;
use std::process::Command;

fn run(cmd: &mut Command) -> Result<String> {
    // Without a fixed locale the output is translated and cannot be parsed.
    let o = cmd.env("LC_ALL", "C").output().map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => Error::Msg(
            l("CUPS is niet geïnstalleerd (pakket cups-client).", "CUPS is not installed (package cups-client).")
                .into(),
        ),
        _ => Error::Io(e),
    })?;
    if o.status.success() {
        Ok(String::from_utf8_lossy(&o.stdout).into_owned())
    } else {
        Err(Error::Msg(String::from_utf8_lossy(&o.stderr).trim().to_string()))
    }
}

pub fn printers() -> Result<Vec<String>> {
    match run(Command::new("lpstat").arg("-e")) {
        Ok(s) => Ok(s.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect()),
        // lpstat reports an empty list as an error.
        Err(Error::Msg(m)) if m.contains("No destinations") || m.is_empty() => Ok(vec![]),
        Err(e) => Err(e),
    }
}

pub fn options(printer: &str) -> Vec<DriverOption> {
    run(Command::new("lpoptions").args(["-p", printer, "-l"])).map(|s| parse_options(&s)).unwrap_or_default()
}

/// Lines look like `Ribbon/Ribbon type: *YMCKO KO`.
fn parse_options(s: &str) -> Vec<DriverOption> {
    s.lines()
        .filter_map(|l| {
            let (head, tail) = l.split_once(": ")?;
            let (key, label) = head.split_once('/').unwrap_or((head, head));
            let mut default = String::new();
            let choices: Vec<String> = tail
                .split_whitespace()
                .map(|c| {
                    let v = c.trim_start_matches('*');
                    if c.starts_with('*') {
                        default = v.to_string();
                    }
                    v.to_string()
                })
                .collect();
            Some(DriverOption { key: key.into(), label: label.into(), choices, default })
        })
        .collect()
}

pub fn dpi(printer: &str, s: &DriverSettings) -> Option<f32> {
    let chosen = s.options.get("Resolution").cloned();
    let v = chosen.or_else(|| options(printer).into_iter().find(|o| o.key == "Resolution").map(|o| o.default))?;
    parse_dpi(&v)
}

/// `300dpi`, `600x300dpi`, or `DPI1200300` as older Evolis drivers call it.
fn parse_dpi(s: &str) -> Option<f32> {
    let digits = s.split(|c: char| !c.is_ascii_digit()).find(|p| !p.is_empty())?;
    let first = match digits.len() {
        6 => &digits[..3],
        7 => &digits[..4],
        _ => digits,
    };
    first.parse().ok()
}

/// The Evolis driver, recognised by its own option.
fn is_evolis(options: &[DriverOption]) -> bool {
    cfg!(target_os = "linux") && options.iter().any(|o| o.key == "FOverlayManagement")
}

fn writable(dir: &std::path::Path) -> bool {
    tempfile::tempfile_in(dir).is_ok()
}

pub fn overlay(printer: &str) -> Overlay {
    if !is_evolis(&options(printer)) {
        Overlay::ByHand
    } else if writable(&evolis::folder(printer)) {
        Overlay::Direct
    } else {
        Overlay::NeedsFolder
    }
}

pub fn prepare_overlay(printer: &str) -> Result<()> {
    let user = run(Command::new("id").arg("-u"))?;
    run(Command::new("pkexec").args(["sh", "-c", evolis::GRANT, "sh", user.trim()]).arg(evolis::folder(printer)))
        .map(|_| ())
        .map_err(|_| no_folder(printer))
}

fn no_folder(printer: &str) -> Error {
    let dir = evolis::folder(printer).display().to_string().replace('\'', r"'\''");
    let cmd = format!("sudo sh -c '{}' sh \"$USER\" '{dir}'", evolis::GRANT);
    Error::Msg(tr!(
        "De driver leest lakpatronen uit een map die nog niet klaarstaat. Voer dit één keer uit:\n{cmd}",
        "The driver reads varnish patterns from a folder that is not ready yet. Run this once:\n{cmd}"
    ))
}

type Choices = Vec<(String, String)>;

/// Upright pages for the Evolis driver, and the options for its varnish.
fn for_evolis(printer: &str, job: &Job, known: &[DriverOption]) -> Result<(Vec<Page>, Choices)> {
    let set = |key: &str| {
        let chosen = job.settings.options.get(key).map(String::as_str);
        chosen.or_else(|| known.iter().find(|o| o.key == key).map(|o| o.default.as_str()))
    };
    let dir = evolis::folder(printer);
    if job.pages.len() > 1 && !known.iter().any(|o| o.key == "Duplex") {
        return Err(Error::Msg(
            l(
                "Deze printer bedrukt één kant. Print eerst de voorkant, leg de kaart om en print dan de achterkant.",
                "This printer prints one side. Print the front first, turn the card over and then print the back.",
            )
            .into(),
        ));
    }
    let (mut pages, mut opts) = (vec![], vec![]);
    for (i, p) in job.pages.iter().enumerate() {
        let Some(sheet) = evolis::sheet(p) else { return Ok((vec![], vec![])) };
        pages.push(sheet);
        let Some(mask) = job.overlay.get(i).and_then(Option::as_ref) else { continue };
        let side = ["F", "B"][i.min(1)];
        let turned = set(&format!("{side}PageRotate180")) == Some("ON");
        let Some(data) = evolis::pattern(mask, (p.w_mm, p.h_mm), turned) else { continue };
        if !writable(&dir) {
            return Err(no_folder(printer));
        }
        evolis::clean(&dir);
        opts.push((format!("{side}OverlayManagement"), "BMPVARNISH".into()));
        opts.push((format!("I{side}OverlayCustom"), evolis::store(&dir, &data)?));
    }
    // The pages are upright already. Turning them again would leave the varnish
    // behind.
    if known.iter().any(|o| o.key == "Orientation") {
        opts.push(("Orientation".into(), "PORTRAIT".into()));
    }
    Ok((pages, opts))
}

/// The Magicard driver does not use `sides`: it has an option of its own, which
/// is front only by default.
fn magicard_sides(known: &[DriverOption], set: &BTreeMap<String, String>, pages: usize) -> Option<String> {
    let o = known.iter().find(|o| o.key == "UTDuplex")?;
    let choice = o.choices.iter().find(|c| c.ends_with(if pages > 1 { "Both" } else { "Front" }))?;
    (!set.contains_key("UTDuplex")).then(|| format!("UTDuplex={choice}"))
}

/// What the Evolis driver has to print on each side, which depends on the ribbon.
/// Its own default is black on both sides. Older drivers do not use `sides` and
/// have one option that also turns two-sided printing on.
fn evolis_sides(known: &[DriverOption], set: &BTreeMap<String, String>, pages: usize) -> Option<String> {
    let o = known.iter().find(|o| o.key == "GDuplexType" || o.key == "GDuplexMode")?;
    let ribbon = known.iter().find(|o| o.key == "GRibbonType")?;
    let ribbon = set.get("GRibbonType").unwrap_or(&ribbon.default);
    let choice = match ribbon.strip_prefix("RC_") {
        _ if pages < 2 => "SIMPLEX",
        // A second black panel, as in YMCKOK, is for the back.
        Some(panels) if panels.contains("OK") => "DUPLEX_CM",
        Some(_) => "DUPLEX_CC",
        None => "DUPLEX_MM",
    };
    (!set.contains_key(&o.key) && o.choices.iter().any(|c| c == choice)).then(|| format!("{}={choice}", o.key))
}

/// Whether the chosen paper, or else the default one, is taller than it is wide.
/// Lines look like `*PaperDimension CR80/CR80 card: "153.0 243.0"`.
fn portrait_paper(ppd: &str, size: Option<&str>) -> bool {
    let default = || ppd.lines().find_map(|l| l.strip_prefix("*DefaultPageSize:")).map(str::trim);
    let Some(size) = size.or_else(default) else { return false };
    ppd.lines()
        .filter_map(|l| l.strip_prefix("*PaperDimension ")?.split_once(':'))
        .find(|(name, _)| name.split('/').next().is_some_and(|n| n.trim() == size))
        .and_then(|(_, v)| {
            let mut n = v.trim().trim_matches('"').split_whitespace().map(|n| n.parse::<f32>().ok());
            Some(n.next()?? < n.next()??)
        })
        .unwrap_or(false)
}

pub fn native_dialog(_: &str, _: &mut DriverSettings) -> Result<()> {
    Err(Error::Msg(
        l("Stel de printer in met de opties hieronder.", "Set up the printer with the options below.").into(),
    ))
}

pub fn print(printer: &str, job: &Job) -> Result<()> {
    if !job.mag.is_empty() {
        return Err(Error::Msg(
            l(
                "De magneetstrip kan alleen via een Windows-driver worden beschreven.",
                "The magnetic stripe can only be written through a Windows driver.",
            )
            .into(),
        ));
    }
    let known = options(printer);
    let (sheets, varnish) = if is_evolis(&known) { for_evolis(printer, job, &known)? } else { Default::default() };
    let pdf = oxidentity_core::pdf::write(if sheets.is_empty() { job.pages } else { &sheets });
    if let Some(p) = job.output {
        return Ok(std::fs::write(p, pdf)?);
    }
    // A private temporary file: cards hold personal data.
    let mut f = tempfile::Builder::new().prefix("oxidentity").suffix(".pdf").tempfile()?;
    f.write_all(&pdf)?;
    f.flush()?;
    let mut c = Command::new("lp");
    c.args(["-d", printer, "-t", job.title]);
    let set = &job.settings.options;
    let first = &job.pages[0];
    if !set.contains_key("PageSize") && !set.contains_key("media") {
        // Card drivers have their own card format; only ordinary paper needs naming.
        if (first.w_mm - 210.0).abs() < 1.0 {
            c.args(["-o", "media=A4"]);
        }
    }
    if !set.contains_key("Duplex") && !set.contains_key("sides") {
        // Said out loud, because a driver may have two-sided as its default.
        let two = job.pages.len() > 1;
        c.args(["-o", if two { "sides=two-sided-long-edge" } else { "sides=one-sided" }]);
    }
    for o in [magicard_sides, evolis_sides].iter().filter_map(|f| f(&known, set, job.pages.len())) {
        c.args(["-o", &o]);
    }
    if cfg!(target_os = "macos") && !set.keys().any(|k| k == "orientation-requested" || k == "landscape") {
        // macOS does not turn a landscape page by itself: it cuts off what does
        // not fit on the portrait card of the driver.
        let size = set.get("PageSize").or_else(|| set.get("media")).map(String::as_str);
        let ppd = std::fs::read(format!("/etc/cups/ppd/{printer}.ppd")).unwrap_or_default();
        if first.w_mm > first.h_mm && portrait_paper(&String::from_utf8_lossy(&ppd), size) {
            c.args(["-o", "orientation-requested=4"]);
        }
    }
    for (k, v) in
        set.iter().filter(|(k, _)| !varnish.iter().any(|(o, _)| o == *k)).chain(varnish.iter().map(|(k, v)| (k, v)))
    {
        c.arg("-o").arg(format!("{k}={v}"));
    }
    // lp copies the file into the spool before it returns.
    run(c.arg("--").arg(f.path())).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resolutions() {
        for (s, d) in
            [("300dpi", 300.0), ("600x300dpi", 600.0), ("DPI300", 300.0), ("DPI300260", 300.0), ("DPI1200300", 1200.0)]
        {
            assert_eq!(parse_dpi(s), Some(d), "{s}");
        }
        assert_eq!(parse_dpi("Normal"), None);
    }

    #[test]
    fn magicard_prints_the_back() {
        let known = parse_options("UTDuplex/Duplex printing: *0Front 1Both 2Back\n");
        let mut set = BTreeMap::new();
        assert_eq!(magicard_sides(&known, &set, 2).as_deref(), Some("UTDuplex=1Both"));
        assert_eq!(magicard_sides(&known, &set, 1).as_deref(), Some("UTDuplex=0Front"));
        assert_eq!(magicard_sides(&[], &set, 2), None);
        set.insert("UTDuplex".into(), "2Back".into());
        assert_eq!(magicard_sides(&known, &set, 1), None);
    }

    #[test]
    fn evolis_prints_the_back_in_color() {
        let ribbons = "GRibbonType/Ribbon Type: *RC_YMCKO RC_YMCKOS RC_YMCKOK RC_YMCKOKOS RM_KBLACK\n";
        let new =
            parse_options(&format!("{ribbons}GDuplexType/Duplex Type: DUPLEX_CC DUPLEX_CM *DUPLEX_MM DUPLEX_MC\n"));
        let mut set = BTreeMap::new();
        assert_eq!(evolis_sides(&new, &set, 2).as_deref(), Some("GDuplexType=DUPLEX_CC"));
        assert_eq!(evolis_sides(&new, &set, 1), None);
        for (ribbon, sides) in [("RC_YMCKOS", "CC"), ("RC_YMCKOK", "CM"), ("RC_YMCKOKOS", "CM"), ("RM_KBLACK", "MM")] {
            set.insert("GRibbonType".into(), ribbon.into());
            assert_eq!(evolis_sides(&new, &set, 2), Some(format!("GDuplexType=DUPLEX_{sides}")), "{ribbon}");
        }
        set.insert("GDuplexType".into(), "DUPLEX_MC".into());
        assert_eq!(evolis_sides(&new, &set, 2), None);

        let set = BTreeMap::new();
        let old = parse_options(&format!("{ribbons}GDuplexMode/Duplex Mode: *SIMPLEX DUPLEX_CC DUPLEX_CM DUPLEX_MM\n"));
        assert_eq!(evolis_sides(&old, &set, 2).as_deref(), Some("GDuplexMode=DUPLEX_CC"));
        assert_eq!(evolis_sides(&old, &set, 1).as_deref(), Some("GDuplexMode=SIMPLEX"));
        // The Zenius prints one side.
        let zenius = parse_options(&format!("{ribbons}GDuplexMode/Duplex Mode: *SIMPLEX\n"));
        assert_eq!(evolis_sides(&zenius, &set, 2), None);
        assert_eq!(evolis_sides(&[], &set, 2), None);
    }

    #[test]
    fn paper_direction() {
        let ppd = "*DefaultPageSize: 1XCR80\n*PaperDimension 1XCR80:\t\t\"153.0 243.0\"\n\
                   *PaperDimension Wide/Wide card: \"243 153\"\n";
        assert!(portrait_paper(ppd, None));
        assert!(portrait_paper(ppd, Some("1XCR80")));
        assert!(!portrait_paper(ppd, Some("Wide")));
        assert!(!portrait_paper(ppd, Some("Unknown")));
        assert!(!portrait_paper("", None));
    }

    #[test]
    fn options_are_parsed() {
        let o = parse_options("Ribbon/Ribbon type: *YMCKO KO\nDuplex/2-Sided Printing: None *DuplexNoTumble\n");
        assert_eq!((o[0].key.as_str(), o[0].label.as_str(), o[0].default.as_str()), ("Ribbon", "Ribbon type", "YMCKO"));
        assert_eq!(o[1].choices, ["None", "DuplexNoTumble"]);
    }
}
