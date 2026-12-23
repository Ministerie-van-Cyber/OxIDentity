//! Interface language. Every text is written as a Dutch/English pair at the
//! place where it is used, so a translation cannot go missing.

use std::sync::atomic::{AtomicBool, Ordering};

static ENGLISH: AtomicBool = AtomicBool::new(false);

pub fn set_english(on: bool) {
    ENGLISH.store(on, Ordering::Relaxed);
}
pub fn english() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

/// Fixed text.
pub fn l(nl: &'static str, en: &'static str) -> &'static str {
    if english() { en } else { nl }
}

/// Text with `format!` arguments.
#[macro_export]
macro_rules! tr {
    ($nl:literal, $en:literal $(, $($arg:tt)*)?) => {
        if $crate::english() { format!($en $(, $($arg)*)?) } else { format!($nl $(, $($arg)*)?) }
    };
}
