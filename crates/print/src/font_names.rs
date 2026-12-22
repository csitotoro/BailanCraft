//! BailanCraft: tells apart the embedded fonts of a print job that carry the same name.
//!
//! Windows draws a job into an XPS file with one font for each PDF font, holding only the glyphs
//! it draws and with `maxp` limits computed from those glyphs. Word and Excel write a face twice (a `WinAnsiEncoding`
//! font for its Latin text and an `Identity-H` one for its Thai) over one font program, so both
//! XPS fonts have the same name. Some drivers (FUJIFILM ApeosPort PCL 6) take fonts of one name
//! for one font: they download the first one's header and add the other's glyphs to it. When the
//! first drew only a dotted line, its header allowed 31 points a glyph and the printer left out
//! every Thai letter with more. With a name of its own, each font keeps its own header.

use std::collections::HashMap;
use std::sync::Arc;

use pdfcraft_cos::{DecodeBudget, Dict, Document, ObjRef, Object, SaveOptions, Stream, write_full};

/// The largest font program renamed; a larger one keeps its name.
const MAX_FONT: usize = 64 << 20;
/// The most font data decoded for one job, twice (to read the names, then to write the copies).
const MAX_FONTS: usize = 256 << 20;
/// The most tables read in a font program; real fonts have a few dozen.
const MAX_TABLES: usize = 256;

/// A font that embeds an sfnt program.
struct Use {
    font: ObjRef,
    /// The descriptor's key for the program: `FontFile2` or `FontFile3`.
    key: &'static [u8],
    program: ObjRef,
}

/// The print-ready `pdf` with a name of its own for every embedded font whose name another one
/// has, or `None` when all the names differ already (or it can't be read): it prints as it is.
pub(crate) fn with_distinct_font_names(pdf: &[u8]) -> Option<Vec<u8>> {
    let mut doc = Document::open(Arc::new(pdf.to_vec())).ok()?;
    let uses = embedded_fonts(&doc);
    let mut names: HashMap<ObjRef, Vec<String>> = HashMap::new();
    let mut budget = DecodeBudget::new(MAX_FONTS, 0);
    for u in &uses {
        names.entry(u.program).or_insert_with(|| program(&doc, u.program, &mut budget).map(|f| font_names(&f)).unwrap_or_default());
    }
    let mut holders: HashMap<&str, usize> = HashMap::new();
    for name in uses.iter().filter_map(|u| names.get(&u.program)).flatten() {
        *holders.entry(name).or_default() += 1;
    }
    let shared = |u: &Use| names.get(&u.program).is_some_and(|n| n.iter().any(|n| holders.get(n.as_str()).is_some_and(|c| *c > 1)));
    let mut budget = DecodeBudget::new(MAX_FONTS, 0);
    let mut renamed = false;
    for (i, u) in uses.iter().enumerate().filter(|(_, u)| shared(u)) {
        let Some(mut bytes) = program(&doc, u.program, &mut budget) else { continue };
        let name = distinct_name(&bytes, i);
        if rename(&mut bytes, &name).is_some() {
            renamed |= embed(&mut doc, u, &bytes).is_some();
        }
    }
    if !renamed {
        return None;
    }
    write_full(&doc, &SaveOptions::default()).ok()
}

/// The fonts of `doc` that embed an sfnt program (a `CIDFont` counts, not the `Type0` font over
/// it), in object order.
fn embedded_fonts(doc: &Document) -> Vec<Use> {
    let mut uses: Vec<Use> = doc
        .scan_objects()
        .filter_map(|(font, object)| {
            let descriptor = doc.dict(object.as_dict()?.get(b"FontDescriptor")?)?;
            let key = [b"FontFile2".as_slice(), b"FontFile3".as_slice()].into_iter().find(|k| descriptor.contains(k))?;
            Some(Use { font, key, program: descriptor.reference(key)? })
        })
        .collect();
    uses.sort_by_key(|u| u.font.num);
    uses
}

fn program(doc: &Document, r: ObjRef, budget: &mut DecodeBudget) -> Option<Vec<u8>> {
    match &*doc.get(r) {
        Object::Stream(s) => budget.decode_within(s, MAX_FONT).ok(),
        _ => None,
    }
}

/// Gives the font its own descriptor and its own program, `bytes`.
fn embed(doc: &mut Document, u: &Use, bytes: &[u8]) -> Option<()> {
    let font = doc.get(u.font);
    let mut descriptor = doc.dict(font.as_dict()?.get(b"FontDescriptor")?)?;
    let mut dict = match &*doc.get(u.program) {
        Object::Stream(s) => s.dict.clone(),
        _ => Dict::new(),
    };
    if dict.contains(b"Length1") {
        dict.set(b"Length1".to_vec(), Object::Int(i64::try_from(bytes.len()).ok()?));
    }
    let program = doc.add(Object::Stream(Stream::flate(dict, bytes)));
    descriptor.set(u.key.to_vec(), Object::Ref(program));
    let descriptor = doc.add(Object::Dict(descriptor));
    doc.update_dict(u.font, |d| d.set(b"FontDescriptor".to_vec(), Object::Ref(descriptor))).ok()
}

/// A name no other font of the job has, the same for the same font in every job of the document
/// (a driver may keep fonts by name between jobs): short enough for GDI's 31 characters.
fn distinct_name(font: &[u8], index: usize) -> String {
    let fnv = |hash: u64, b: &u8| (hash ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3);
    let hash = index.to_be_bytes().iter().fold(font.iter().fold(0xcbf2_9ce4_8422_2325, fnv), fnv);
    format!("BC{hash:016X}")
}

fn u16_at(bytes: &[u8], at: usize) -> Option<usize> {
    bytes.get(at..at.checked_add(2)?)?.try_into().ok().map(u16::from_be_bytes).map(usize::from)
}

fn u32_at(bytes: &[u8], at: usize) -> Option<usize> {
    bytes.get(at..at.checked_add(4)?)?.try_into().ok().map(u32::from_be_bytes).and_then(|v| usize::try_from(v).ok())
}

/// Where the directory entry of the table `tag` is.
fn table_entry(font: &[u8], tag: &[u8]) -> Option<usize> {
    if !matches!(font.get(..4)?, [0, 1, 0, 0] | b"true" | b"OTTO") {
        return None;
    }
    (0..u16_at(font, 4)?.min(MAX_TABLES)).map(|i| 12 + i * 16).find(|&at| font.get(at..at + 4) == Some(tag))
}

/// The full and PostScript names in the font's `name` table, in every language, lower-cased.
fn font_names(font: &[u8]) -> Vec<String> {
    let read = || {
        let entry = table_entry(font, b"name")?;
        let (at, len) = (u32_at(font, entry + 8)?, u32_at(font, entry + 12)?);
        let table = font.get(at..at.checked_add(len)?)?;
        let strings = u16_at(table, 4)?;
        let mut names = Vec::new();
        for record in (0..u16_at(table, 2)?).map(|i| 6 + i * 12) {
            let Some(id) = u16_at(table, record + 6) else { break };
            let (Some(platform), Some(len), Some(offset)) = (u16_at(table, record), u16_at(table, record + 8), u16_at(table, record + 10)) else {
                break;
            };
            if !matches!(id, 4 | 6) {
                continue;
            }
            let Some(text) = table.get(strings + offset..strings + offset + len) else { continue };
            let text = if platform == 1 {
                text.iter().map(|b| char::from(*b)).collect::<String>()
            } else {
                String::from_utf16_lossy(&text.as_chunks::<2>().0.iter().map(|c| u16::from_be_bytes(*c)).collect::<Vec<_>>())
            };
            let text = text.trim().to_lowercase();
            if !text.is_empty() && !names.contains(&text) {
                names.push(text);
            }
        }
        Some(names)
    };
    read().unwrap_or_default()
}

/// Replaces the font's `name` table with one that calls it `name`, keeping its style.
fn rename(font: &mut Vec<u8>, name: &str) -> Option<()> {
    let entry = table_entry(font, b"name")?;
    let head = u32_at(font, table_entry(font, b"head")? + 8)?;
    let style = match u16_at(font, head.checked_add(44)?)? & 3 {
        0 => "Regular",
        1 => "Bold",
        2 => "Italic",
        _ => "Bold Italic",
    };
    let table = name_table(name, style)?;
    font.resize(font.len().next_multiple_of(4), 0);
    let offset = u32::try_from(font.len()).ok()?;
    for (at, value) in [(4, checksum(&table)), (8, offset), (12, u32::try_from(table.len()).ok()?)] {
        font.get_mut(entry + at..entry + at + 4)?.copy_from_slice(&value.to_be_bytes());
    }
    font.extend_from_slice(&table);
    let adjustment = head.checked_add(8)?..head.checked_add(12)?;
    font.get_mut(adjustment.clone())?.fill(0);
    let sum = 0xb1b0_afba_u32.wrapping_sub(checksum(font));
    font.get_mut(adjustment)?.copy_from_slice(&sum.to_be_bytes());
    Some(())
}

/// A `name` table for the family `name` with the Windows records, for a symbol font (encoding 0)
/// and for any other (1).
fn name_table(name: &str, style: &str) -> Option<Vec<u8>> {
    let utf16 = |s: &str| s.encode_utf16().flat_map(u16::to_be_bytes).collect::<Vec<u8>>();
    let (name, style) = (utf16(name), utf16(style));
    let ids = [1_u16, 2, 3, 4, 6];
    let count = u16::try_from(ids.len() * 2).ok()?;
    let mut table: Vec<u8> = [0, count, 6 + 12 * count].into_iter().flat_map(u16::to_be_bytes).collect();
    for encoding in [0_u16, 1] {
        for id in ids {
            let (len, offset) = if id == 2 { (style.len(), name.len()) } else { (name.len(), 0) };
            let record = [3, encoding, 0x409, id, u16::try_from(len).ok()?, u16::try_from(offset).ok()?];
            table.extend(record.into_iter().flat_map(u16::to_be_bytes));
        }
    }
    table.extend_from_slice(&name);
    table.extend_from_slice(&style);
    Some(table)
}

fn checksum(data: &[u8]) -> u32 {
    data.chunks(4).fold(0, |sum: u32, chunk| {
        let mut word = [0; 4];
        for (a, b) in word.iter_mut().zip(chunk) {
            *a = *b;
        }
        sum.wrapping_add(u32::from_be_bytes(word))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An sfnt with the tables renaming reads: `head` and `name`, and one it must leave alone.
    fn sfnt(name: &str, mac_style: u8) -> Vec<u8> {
        let mut head = vec![0; 54];
        head[45] = mac_style;
        let tables = [(b"glyf", b"outlines".to_vec()), (b"head", head), (b"name", name_table(name, "Regular").unwrap())];
        let mut font = vec![0, 1, 0, 0, 0, 3, 0, 0, 0, 0, 0, 0];
        let mut data = Vec::new();
        for (tag, table) in &tables {
            font.extend_from_slice(*tag);
            for v in [checksum(table), 60 + data.len() as u32, table.len() as u32] {
                font.extend_from_slice(&v.to_be_bytes());
            }
            data.extend_from_slice(table);
            data.resize(data.len().next_multiple_of(4), 0);
        }
        font.extend_from_slice(&data);
        font
    }

    /// A page whose fonts F0, F1… embed `programs[uses[i]]`, each through a descriptor of its own.
    fn page_with_fonts(programs: &[Vec<u8>], uses: &[usize]) -> Vec<u8> {
        let mut doc = Document::new_empty();
        let programs: Vec<ObjRef> = programs.iter().map(|p| doc.add(Object::Stream(Stream::flate(Dict::new(), p)))).collect();
        let mut fonts = Dict::new();
        for (i, &p) in uses.iter().enumerate() {
            let mut descriptor = Dict::new();
            descriptor.set(b"Type".to_vec(), Object::name("FontDescriptor"));
            descriptor.set(b"FontFile2".to_vec(), Object::Ref(programs[p]));
            let descriptor = doc.add(Object::Dict(descriptor));
            let mut font = Dict::new();
            font.set(b"Type".to_vec(), Object::name("Font"));
            font.set(b"FontDescriptor".to_vec(), Object::Ref(descriptor));
            font.set(b"Tag".to_vec(), Object::Int(i as i64));
            let font = doc.add(Object::Dict(font));
            fonts.set(format!("F{i}").into_bytes(), Object::Ref(font));
        }
        let mut root = doc.root().unwrap();
        if doc.dict(&Object::Ref(root)).is_none() {
            root = doc.add(Object::Dict(Dict::new()));
        }
        doc.update_dict(root, |d| d.set(b"Fonts".to_vec(), Object::Dict(fonts))).unwrap();
        write_full(&doc, &SaveOptions::default()).unwrap()
    }

    /// Each font's program, in the order of the page's fonts.
    fn programs(pdf: &[u8]) -> Vec<Vec<u8>> {
        let doc = Document::open(Arc::new(pdf.to_vec())).unwrap();
        let mut found: Vec<(i64, Vec<u8>)> = embedded_fonts(&doc)
            .iter()
            .map(|u| {
                let tag = doc.get(u.font).as_dict().unwrap().int(b"Tag").unwrap();
                (tag, program(&doc, u.program, &mut DecodeBudget::new(MAX_FONTS, 0)).unwrap())
            })
            .collect();
        found.sort();
        found.into_iter().map(|(_, p)| p).collect()
    }

    /// An Excel form printed on an ApeosPort lost every Thai letter of more than 31 points: its
    /// dotted lines (a WinAnsi font) and its Thai (Identity-H) share the program THSarabunPSK, and
    /// the driver merged the two fonts of that name under the first one's limits.
    #[test]
    fn fonts_of_one_name_get_names_of_their_own() {
        let sarabun = || sfnt("THSarabunPSK", 0);
        // F0 and F1 share a program; F2 is another subset of the face; F3 is a face used once.
        let another = [sarabun(), b"other glyphs".to_vec()].concat();
        let tahoma = sfnt("Tahoma", 0);
        let pdf = page_with_fonts(&[sarabun(), another, tahoma.clone()], &[0, 0, 1, 2]);
        let out = programs(&with_distinct_font_names(&pdf).unwrap());
        let names: Vec<Vec<String>> = out.iter().map(|p| font_names(p)).collect();
        assert!(names.iter().all(|n| n.len() == 1 && n[0].len() <= 31), "{names:?}");
        assert_eq!(names.iter().collect::<std::collections::HashSet<_>>().len(), 4, "every name differs: {names:?}");
        assert_eq!(out[3], tahoma, "a font whose name is its own prints as it is");
        for font in &out[..3] {
            assert_eq!(checksum(font), 0xb1b0_afba, "the program's checksum is right");
            assert_eq!(font[60..68], *b"outlines", "the glyphs are untouched");
        }
    }

    #[test]
    fn a_renamed_font_keeps_its_style_and_its_name_from_job_to_job() {
        let pdf = page_with_fonts(&[sfnt("THSarabunPSK-Bold", 1)], &[0, 0]);
        let out = with_distinct_font_names(&pdf).unwrap();
        assert_eq!(programs(&out), programs(&with_distinct_font_names(&pdf).unwrap()));
        let bold: Vec<u8> = "Bold".encode_utf16().flat_map(u16::to_be_bytes).collect();
        assert!(programs(&out).iter().all(|f| f.ends_with(&bold)));
    }

    #[test]
    fn a_job_whose_font_names_differ_is_not_rewritten() {
        assert!(with_distinct_font_names(&page_with_fonts(&[sfnt("A", 0), sfnt("B", 0)], &[0, 1])).is_none());
        assert!(with_distinct_font_names(&page_with_fonts(&[], &[])).is_none());
        assert!(with_distinct_font_names(b"not a PDF").is_none());
    }

    /// Damaged programs are left alone, wherever the damage is.
    #[test]
    fn damaged_font_programs_do_not_stop_the_job() {
        let good = sfnt("THSarabunPSK", 0);
        for len in 0..good.len() {
            let cut = good[..len].to_vec();
            let _ = font_names(&cut);
            let _ = rename(&mut cut.clone(), "BC");
        }
        for at in 0..good.len() {
            let mut bad = good.clone();
            bad[at] = 0xff;
            let _ = font_names(&bad);
            let _ = rename(&mut bad, "BC");
        }
        let pdf = page_with_fonts(&[good[..70].to_vec(), good], &[0, 1, 1]);
        assert_eq!(programs(&with_distinct_font_names(&pdf).unwrap()).len(), 3);
    }

    /// For checking a driver by hand: writes what the spooler gets for the print-ready PDF
    /// `BAILANCRAFT_PRINT_IN` to `BAILANCRAFT_PRINT_OUT`.
    #[test]
    #[ignore = "needs BAILANCRAFT_PRINT_IN and BAILANCRAFT_PRINT_OUT"]
    fn write_what_the_spooler_gets() {
        let pdf = std::fs::read(std::env::var("BAILANCRAFT_PRINT_IN").unwrap()).unwrap();
        let start = std::time::Instant::now();
        let out = with_distinct_font_names(&pdf);
        eprintln!("renamed: {}, {:?}, {} -> {} bytes", out.is_some(), start.elapsed(), pdf.len(), out.as_ref().map_or(0, Vec::len));
        std::fs::write(std::env::var("BAILANCRAFT_PRINT_OUT").unwrap(), out.unwrap_or(pdf)).unwrap();
    }
}
