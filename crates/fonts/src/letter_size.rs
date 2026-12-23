//! BailanCraft: how large a face's letters are at a given font size.
//!
//! A point size says little about how tall letters come out. TH Sarabun, Angsana New and Cordia
//! New draw theirs about two thirds as tall as Helvetica or Noto Sans Thai do, so text moved from
//! one of them to a stand-in at the same size grew by half. Letter heights are compared with one
//! reference face (Inter for Latin letters and digits, the bundled Thai face for Thai), letter by
//! letter, so fonts that share none of theirs can still be compared.
use crate::pdf::Metrics;
use pdfcraft_cos::{DecodeBudget, Dict, Document, Object};
use skrifa::instance::{LocationRef, Size};
use skrifa::{FontRef, GlyphId, MetadataProvider as _};
use std::collections::HashMap;

/// The height of a face's letters, as a share of the reference face's at the same font size.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LetterSize {
    pub latin: Option<f64>,
    pub thai: Option<f64>,
}

/// Capitals, digits and small letters, which nearly every subset has some of.
const LATIN: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789abcdehklmnorstuvwxz";

/// Differences smaller than this are the ordinary ones between text faces: the size stays as it is.
const ALIKE: f64 = 0.06;

/// The Latin capital height of Inter, which the standard faces' own (their AFM files) are held to.
const INTER_CAPITALS: f64 = 0.727;

impl LetterSize {
    /// The letters of a document's `font`, from its embedded program or, without a usable one, its
    /// descriptor's `/CapHeight`.
    pub fn of_document_font(doc: &Document, font: &Dict) -> Self {
        Self::of_document_font_within(doc, font, &mut crate::pdf::one_program())
    }

    /// [`Self::of_document_font`], decoding against `budget`, which the fonts of a page share.
    pub fn of_document_font_within(doc: &Document, font: &Dict, budget: &mut DecodeBudget) -> Self {
        let metrics = Metrics::from_dict(doc, font);
        if let Some(bytes) = crate::pdf::embedded_sfnt_within(doc, font, budget)
            && let Ok(face) = FontRef::new(&bytes)
        {
            let glyphs = Glyphs::of(doc, font);
            let charmap = face.charmap();
            let found = Self::measured(&face, |c| match &glyphs {
                Glyphs::Unicode => charmap.map(c),
                Glyphs::Cids(map) => {
                    let code = metrics.encode(c.encode_utf8(&mut [0; 4])).and_then(|bytes| metrics.codes(&bytes).first().map(|(code, _)| *code))?;
                    let cid = metrics.cid(code);
                    match map {
                        None => Some(GlyphId::new(cid)),
                        Some(map) => {
                            let at = usize::try_from(cid).ok()?.checked_mul(2)?;
                            let pair: [u8; 2] = map.get(at..at.checked_add(2)?)?.try_into().ok()?;
                            Some(GlyphId::new(u32::from(u16::from_be_bytes(pair))))
                        }
                    }
                }
                Glyphs::Unknown => None,
            });
            if found != Self::default() {
                return found;
            }
        }
        let holder = descendant(doc, font);
        let descriptor = holder.as_ref().unwrap_or(font).get(b"FontDescriptor").map(|d| doc.resolve(d));
        let capitals = descriptor.as_deref().and_then(Object::as_dict).and_then(|d| d.get(b"CapHeight")).and_then(|h| doc.resolve(h).as_f64());
        // Some writers put the ascent, or nothing, there.
        Self { latin: capitals.map(|h| h / 1000.0).filter(|h| (0.3..0.8).contains(h)).map(|h| h / INTER_CAPITALS), thai: None }
    }

    /// The letters of a standalone font program with a Unicode `cmap`.
    pub fn of_program(bytes: &[u8]) -> Self {
        let Ok(face) = FontRef::new(bytes) else { return Self::default() };
        let charmap = face.charmap();
        Self::measured(&face, |c| charmap.map(c))
    }

    /// The letters of a standard-14 text face.
    pub fn of_standard(base: &str) -> Self {
        let capitals = match base.split('-').next().unwrap_or_default() {
            "Helvetica" => 0.718,
            "Times" => 0.662,
            "Courier" => 0.562,
            _ => return Self::default(),
        };
        Self { latin: Some(capitals / INTER_CAPITALS), thai: None }
    }

    fn measured(face: &FontRef<'_>, glyph: impl Fn(char) -> Option<GlyphId>) -> Self {
        let tops = |face: &FontRef<'_>, gid: GlyphId| {
            let bounds = face.glyph_metrics(Size::new(1.0), LocationRef::default()).bounds(gid)?;
            (bounds.y_max > bounds.y_min && bounds.y_max > 0.0).then_some(f64::from(bounds.y_max))
        };
        let middle = |letters: &mut dyn Iterator<Item = char>, reference: Option<&[u8]>| {
            let reference = FontRef::new(reference?).ok()?;
            let charmap = reference.charmap();
            let mut ratios: Vec<f64> = letters
                .filter_map(|c| Some(tops(face, glyph(c)?)? / tops(&reference, charmap.map(c)?)?))
                .filter(|r| r.is_finite() && *r > 0.0)
                .collect();
            ratios.sort_by(f64::total_cmp);
            ratios.get(ratios.len() / 2).copied()
        };
        Self {
            latin: middle(&mut LATIN.chars(), Some(crate::INTER_REGULAR)), thai: middle(&mut ('ก'..='ฮ'), crate::thai_draw::static_thai_face())
        }
    }

    /// What the font size is multiplied by for `stand_in` to draw letters as tall as this face's.
    /// 1 when they are about as tall already, or when it can't be told.
    pub fn fit(self, stand_in: Self) -> f64 {
        let ratio = |own: Option<f64>, other: Option<f64>| Some(own? / other?).filter(|r| r.is_finite() && *r > 0.0);
        // A subset of digits stood in for by a Thai face, too, is compared by what both have.
        let fit = ratio(self.thai, stand_in.thai).or_else(|| ratio(self.latin, stand_in.latin)).unwrap_or(1.0);
        if (fit - 1.0).abs() < ALIKE { 1.0 } else { fit.clamp(0.4, 1.6) }
    }
}

/// How a document font's characters are taken to glyphs of its program.
enum Glyphs {
    /// Through the program's own `cmap`.
    Unicode,
    /// Through `/ToUnicode` and `/CIDToGIDMap` (`None`: the identity).
    Cids(Option<Vec<u8>>),
    Unknown,
}

impl Glyphs {
    fn of(doc: &Document, font: &Dict) -> Self {
        if font.name(b"Subtype") != Some(b"Type0") {
            return Self::Unicode;
        }
        match descendant(doc, font).as_ref().and_then(|d| d.get(b"CIDToGIDMap")).map(|o| doc.resolve(o)).as_deref() {
            None | Some(Object::Name(_)) => Self::Cids(None),
            Some(Object::Stream(map)) => map.decoded_within(1 << 17).map_or(Self::Unknown, |map| Self::Cids(Some(map))),
            Some(_) => Self::Unknown,
        }
    }
}

fn descendant(doc: &Document, font: &Dict) -> Option<Dict> {
    let fonts = doc.resolve(font.get(b"DescendantFonts")?);
    doc.resolve(fonts.as_array()?.first()?).as_dict().cloned()
}

/// The fits of the stand-ins one paragraph uses, by the resource names of its own font and the
/// stand-in.
#[derive(Clone, Debug, Default)]
pub struct Fits {
    stand_ins: HashMap<String, LetterSize>,
    fits: HashMap<(String, String), f64>,
}

impl Fits {
    /// `name` is the resource of a face standing in for another design.
    pub fn stand_in(&mut self, name: &str, size: LetterSize) {
        self.stand_ins.insert(name.to_owned(), size);
    }

    /// Works out how `shown` fits text whose own font is `source`; nothing unless it stands in.
    pub fn note(&mut self, doc: &Document, fonts: &Dict, source: &str, shown: &str) {
        let Some(stand_in) = self.stand_ins.get(shown).copied().filter(|_| source != shown) else { return };
        let key = (source.to_owned(), shown.to_owned());
        if self.fits.contains_key(&key) {
            return;
        }
        let own = fonts.get(source.as_bytes()).and_then(|f| doc.resolve(f).as_dict().cloned()).map(|f| LetterSize::of_document_font(doc, &f));
        self.fits.insert(key, own.unwrap_or_default().fit(stand_in));
    }

    /// The factor for text of font `source` drawn in `shown`.
    pub fn get(&self, source: &str, shown: &str) -> f64 {
        if source == shown || self.fits.is_empty() {
            return 1.0;
        }
        self.fits.get(&(source.to_owned(), shown.to_owned())).copied().unwrap_or(1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stand_in_is_fitted_to_the_letters_it_replaces() {
        let sarabun = LetterSize { latin: Some(0.62), thai: Some(0.66) };
        let noto = LetterSize { latin: Some(0.98), thai: Some(1.0) };
        assert!((sarabun.fit(noto) - 0.66).abs() < 1e-9, "Thai is compared with Thai");
        assert!((sarabun.fit(LetterSize::of_standard("Helvetica-Bold")) - 0.628).abs() < 0.001);
        assert!((LetterSize { latin: Some(0.62), thai: None }.fit(noto) - 0.62 / 0.98).abs() < 1e-9);
        let arial = LetterSize { latin: Some(0.985), thai: None };
        assert_eq!(arial.fit(LetterSize::of_standard("Helvetica")), 1.0, "alike faces keep their size");
        assert_eq!(LetterSize::default().fit(noto), 1.0, "nothing to compare");
    }

    #[test]
    fn the_reference_face_is_as_large_as_itself() {
        let inter = LetterSize::of_program(crate::INTER_REGULAR);
        assert_eq!(inter.latin, Some(1.0));
        assert_eq!(LetterSize::of_program(b"not a font"), LetterSize::default());
    }
}
