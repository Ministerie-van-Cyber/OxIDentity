//! OxIDentity core: the card model, file format, data import and rendering.
//!
//! Everything here is independent of the GUI, printers and card readers.

pub mod art;
pub mod assets;
pub mod badgemaker;
pub mod barcode;
pub mod data;
pub mod fields;
pub mod file;
pub mod model;
pub mod pdf;
pub mod random;
pub mod render;
pub mod sheet;
pub mod templates;
pub mod track;

pub use model::*;
pub use oxidentity_lang as lang;
use oxidentity_lang::l;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("{what}: {0}", what = l("Afbeelding kan niet worden gelezen", "Picture cannot be read"))]
    Image(#[from] image::ImageError),
    #[error("{what}: {0}", what = l("Zip-bestand is beschadigd", "Zip file is damaged"))]
    Zip(#[from] zip::result::ZipError),
    #[error("{what}: {0}", what = l("Ontwerp kan niet worden gelezen", "Design cannot be read"))]
    Json(#[from] serde_json::Error),
    #[error("{0}")]
    Msg(String),
}

impl Error {
    pub fn msg(s: impl Into<String>) -> Self {
        Error::Msg(s.into())
    }
}

pub type Result<T, E = Error> = std::result::Result<T, E>;
