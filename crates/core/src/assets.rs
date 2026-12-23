//! Pictures embedded in a project, addressed by a content hash.

use crate::{Error, Result};
use image::{DynamicImage, ImageDecoder, ImageReader, Limits};
use oxidentity_lang::l;
use std::collections::BTreeMap;
use std::io::Cursor;
use std::sync::Arc;

/// 1600 px is roughly 480 dpi across a whole card.
const MAX_EDGE: u32 = 1600;
const PREFIX: &str = "asset:";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Assets(BTreeMap<String, Arc<Vec<u8>>>);

impl Assets {
    pub fn is_id(s: &str) -> bool {
        s.starts_with(PREFIX)
    }

    /// Embed a picture. Rotates it according to its EXIF tag and shrinks
    /// oversized photos so projects stay small.
    pub fn add_image(&mut self, bytes: &[u8]) -> Result<String> {
        let (img, rotated) = decode(bytes)?;
        let keep_original = !rotated && img.width().max(img.height()) <= MAX_EDGE && is_png_or_jpeg(bytes);
        let data = if keep_original {
            bytes.to_vec()
        } else {
            let img = if img.width().max(img.height()) > MAX_EDGE {
                img.resize(MAX_EDGE, MAX_EDGE, image::imageops::FilterType::Lanczos3)
            } else {
                img
            };
            let mut out = Cursor::new(vec![]);
            if img.color().has_alpha() {
                img.to_rgba8().write_to(&mut out, image::ImageFormat::Png)?;
            } else {
                let enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 92);
                img.to_rgb8().write_with_encoder(enc)?;
            }
            out.into_inner()
        };
        let id = format!("{PREFIX}{:016x}{:08x}", fnv(&data), data.len());
        self.0.insert(id.clone(), Arc::new(data));
        Ok(id)
    }

    pub(crate) fn insert_raw(&mut self, id: String, data: Vec<u8>) {
        self.0.insert(id, Arc::new(data));
    }
    /// Take over the pictures of another collection. They share the memory.
    pub fn merge(&mut self, other: &Assets) {
        self.0.extend(other.0.iter().map(|(k, v)| (k.clone(), v.clone())));
    }
    pub fn get(&self, id: &str) -> Option<&Arc<Vec<u8>>> {
        self.0.get(id)
    }
    pub fn iter(&self) -> impl Iterator<Item = (&String, &Arc<Vec<u8>>)> {
        self.0.iter()
    }
    pub fn retain(&mut self, f: impl Fn(&str) -> bool) {
        self.0.retain(|k, _| f(k));
    }
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

fn is_png_or_jpeg(b: &[u8]) -> bool {
    b.starts_with(b"\x89PNG") || b.starts_with(&[0xFF, 0xD8, 0xFF])
}

/// Decode with memory limits, applying EXIF orientation.
pub fn decode(bytes: &[u8]) -> Result<(DynamicImage, bool)> {
    let mut reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(20_000);
    limits.max_image_height = Some(20_000);
    limits.max_alloc = Some(512 << 20);
    reader.limits(limits);
    let mut dec = reader.into_decoder()?;
    let orientation = dec.orientation()?;
    let mut img = DynamicImage::from_decoder(dec)?;
    if img.width() == 0 || img.height() == 0 {
        return Err(Error::msg(l("Lege afbeelding", "Empty picture")));
    }
    img.apply_orientation(orientation);
    Ok((img, orientation != image::metadata::Orientation::NoTransforms))
}

fn fnv(data: &[u8]) -> u64 {
    data.iter().fold(0xcbf29ce484222325, |h, b| (h ^ *b as u64).wrapping_mul(0x100000001b3))
}
