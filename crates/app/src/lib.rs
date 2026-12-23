//! Logic shared by the desktop program and the command line tool.

pub mod batch;
pub mod chip;
pub mod library;

/// English, unless the system is set to Dutch.
pub fn system_english() -> bool {
    !sys_locale::get_locale().is_some_and(|l| l.to_lowercase().starts_with("nl"))
}
