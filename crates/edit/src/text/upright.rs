//! BailanCraft: a paragraph prepared for the styled rewrite, which lays rows out left to right
//! along the page's x axis in the fonts their runs name. Two kinds of paragraph aren't like that:
//!
//! * Turned text. A copier writes a page sideways with `/Rotate`, so the text recognised on it
//!   runs along the page's y axis. The page is turned until the paragraph is upright, laid out,
//!   and drawn through the untouched CTM, so the rows land where they were ([`Turn`]).
//! * Recognised (OCR) text whose font has no glyphs: every character is one em wide and draws
//!   nothing, stretched over the word's box. Revealed in that font the new text was missing, or
//!   squeezed. Its runs become Helvetica (Thai goes to the bundled Thai face), as large as makes
//!   the recognised words as wide as they are on the scan ([`stand_in`]).

use super::{HashMap, Matrix, TextBlock, TextLine, union};

/// The page turned so that text running along `dir` (a unit vector in user space) is upright.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Turn {
    dir: (f64, f64),
}

impl Turn {
    fn matrix(self) -> Matrix {
        let (c, s) = self.dir;
        Matrix([c, -s, s, c, 0.0, 0.0])
    }

    fn back(self) -> Matrix {
        let (c, s) = self.dir;
        Matrix([c, s, -s, c, 0.0, 0.0])
    }

    pub(crate) fn point(self, [x, y]: [f64; 2]) -> [f64; 2] {
        let (x, y) = self.matrix().apply(x, y);
        [x, y]
    }

    /// The box around the user-space `rect`, turned.
    pub(crate) fn rect(self, rect: [f64; 4]) -> [f64; 4] {
        self.matrix().bbox(rect)
    }

    /// The user-space box around the turned `rect`. An unbounded one stays unbounded.
    pub(crate) fn rect_back(self, rect: [f64; 4]) -> [f64; 4] {
        if rect.iter().all(|v| v.is_finite()) { self.back().bbox(rect) } else { rect }
    }

    /// The CTM in user space of content whose CTM in the turned page is `ctm`.
    pub(crate) fn ctm_back(self, ctm: [f64; 6]) -> [f64; 6] {
        Matrix(ctm).then(&self.back()).0
    }

    /// `line` as it lies on the turned page. Its own frame (along and across its baseline) stays.
    fn line(self, line: &TextLine) -> TextLine {
        let mut turned = line.clone();
        let [x, baseline] = self.point([line.origin.x, line.origin.baseline]);
        turned.origin.x = x;
        turned.origin.baseline = baseline;
        turned.origin.ctm = Matrix(line.origin.ctm).then(&self.matrix()).0;
        turned.rect = if turned.upright() { line.frame_rect() } else { self.rect(line.rect) };
        turned.ink = line.ink.iter().map(|ink| self.rect(*ink)).collect();
        turned
    }
}

/// A page's lines and paragraphs with one paragraph made ready for the styled rewrite.
pub(crate) struct Prepared {
    pub lines: Vec<TextLine>,
    pub blocks: Vec<TextBlock>,
    /// How the page was turned for it, when it was.
    pub turn: Option<Turn>,
    /// Its runs stand in for a font without glyphs.
    pub stand_in: bool,
}

/// Prepares paragraph `index` for a rewrite with `text`. `None` when it is upright and in fonts of
/// its own, and for turned text without Thai (or in a script the styled rewrite doesn't lay out),
/// which is rewritten in its own text space.
pub(crate) fn prepare(lines: &[TextLine], blocks: &[TextBlock], index: usize, text: &str) -> Option<Prepared> {
    let block = blocks.get(index)?;
    let members = || block.lines.iter().filter_map(|i| lines.get(*i));
    if text.chars().any(crate::bidi::is_hebrew) || members().any(|line| line.visual_order || line.unreadable_mode.is_some()) {
        return None;
    }
    let turn = members().next().map(|line| Turn { dir: line.direction() }).filter(|_| !members().all(TextLine::upright));
    // Turned recognised text is laid out here whatever its font: a phrase is several runs, which the
    // turned rewrite would wrap at the width they had.
    let stand_in = block.invisible && (turn.is_some() || members().any(without_glyphs));
    if !stand_in && (turn.is_none() || !pdfcraft_fonts::thai_draw::has_thai(text)) {
        return None;
    }
    let mut prepared = Prepared { lines: lines.to_vec(), blocks: blocks.to_vec(), turn, stand_in };
    if let Some(turn) = turn {
        prepared.lines = lines.iter().map(|line| turn.line(line)).collect();
        // Runs of one row share a direction to a rounding error; more than that isn't one paragraph.
        if !block.lines.iter().filter_map(|i| prepared.lines.get(*i)).all(TextLine::upright) {
            return None;
        }
        let angle = turn.dir.1.atan2(turn.dir.0).to_degrees();
        for block in &mut prepared.blocks {
            let rects = block.lines.iter().filter_map(|i| prepared.lines.get(*i)).map(|line| line.rect);
            block.rect = rects.reduce(union).unwrap_or(block.rect);
            block.rotation -= angle;
        }
    }
    if stand_in {
        let block = prepared.blocks.get_mut(index)?;
        self::stand_in(block, &mut prepared.lines);
    }
    Some(prepared)
}

/// The paragraph as its editor should show it: turned upright, and recognised text in the size it
/// will be written in. The box of the paragraph on the page is still the one passed in.
pub fn upright_paragraph(block: &TextBlock, lines: &[TextLine]) -> (TextBlock, Vec<TextLine>) {
    let turned = !block.lines.iter().filter_map(|i| lines.get(*i)).all(TextLine::upright);
    // Any turned paragraph is shown upright, whatever its script and whichever rewrite it gets.
    let text = if turned { "ก" } else { "" };
    let prepared = prepare(lines, std::slice::from_ref(block), 0, text);
    match prepared.map(|p| (p.blocks.into_iter().next(), p.lines)) {
        Some((Some(block), lines)) => (block, lines),
        _ => (block.clone(), lines.to_vec()),
    }
}

/// Whether `line` is set in a font made only to be searched: the one this app writes over a scan
/// (`PCOcr0`…, when the words aren't all Latin), Tesseract's, or Acrobat's.
fn without_glyphs(line: &TextLine) -> bool {
    let name = line.base_font.to_ascii_lowercase();
    line.font.starts_with(OCR_FONT) || name.contains("glyphless") || name.contains("hiddenhorzocr")
}

/// The resource name of this app's searchable fonts (`engine::ocr::layer`), whose text spans the
/// box a word was found in rather than standing on its baseline.
const OCR_FONT: &str = "PCOcr";

/// Gives the runs of recognised text `block` a font that draws, at the scanned text's size.
fn stand_in(block: &mut TextBlock, lines: &mut [TextLine]) {
    let latin = |text: &str, size: f64| crate::added::Family::Helvetica.std14(false, false).text_width(text, size);
    let mut placed: HashMap<usize, (f64, f64)> = HashMap::new();
    for row in &block.rows {
        let words: Vec<(usize, &TextLine)> = row.iter().filter_map(|i| lines.get(*i).map(|line| (*i, line))).collect();
        // One size for the row: the one its words come out as wide as they are on the scan in. The
        // middle one by length, so a tick or a rule read as a character has no say.
        let mut sizes: Vec<(f64, f64)> = words
            .iter()
            .map(|(_, line)| (line.rect[2] - line.rect[0], pdfcraft_fonts::thai_draw::width(line.text.trim(), 1.0, latin)))
            .filter(|(scanned, natural)| *scanned > 0.0 && *natural > 0.0)
            .map(|(scanned, natural)| (scanned / natural, natural))
            .collect();
        sizes.sort_by(|a, b| a.0.total_cmp(&b.0));
        let half = sizes.iter().map(|(_, natural)| natural).sum::<f64>() / 2.0;
        let mut passed = 0.0;
        let middle = sizes.iter().find(|(_, natural)| {
            passed += natural;
            passed >= half
        });
        let height = words.iter().map(|(_, line)| line.rect[3] - line.rect[1]).fold(0.0, f64::max);
        let extents: Vec<(&TextLine, [f64; 2])> =
            words.iter().map(|(_, line)| (*line, pdfcraft_fonts::thai_draw::ink_extent(line.text.trim()).unwrap_or(CAPITALS))).collect();
        let tallest = extents.iter().map(|(_, [low, high])| high - low).fold(0.0, f64::max);
        if !(height > 0.0 && tallest > 0.0 && height.is_finite() && tallest.is_finite()) {
            continue;
        }
        // Misread or letterspaced words: never much taller than the box they were found in, nor a
        // speck in it.
        let fitted = height / tallest;
        let size = middle.map_or(fitted, |(size, _)| *size);
        let size = size.clamp(fitted * 0.3, fitted * 1.3);
        if !(size.is_finite() && size > 0.0) {
            continue;
        }
        // The ink is centred in its box, which can be the word's own or its whole line's. A word
        // at another height (a stray mark) doesn't move the row.
        let mut baselines: Vec<f64> =
            extents
                .iter()
                .map(|(line, [low, high])| {
                    if line.font.starts_with(OCR_FONT) {
                        (line.rect[1] + line.rect[3]) / 2.0 - size * (low + high) / 2.0
                    } else {
                        line.origin.baseline
                    }
                })
                .collect();
        baselines.sort_by(f64::total_cmp);
        let Some(baseline) = baselines.get(baselines.len() / 2).copied() else { continue };
        placed.extend(words.iter().map(|(i, _)| (*i, (size, baseline))));
    }
    for (index, (size, baseline)) in placed {
        let Some(line) = lines.get_mut(index) else { continue };
        let Some(back) = Matrix(line.origin.ctm).invert() else { continue };
        let x = line.rect[0];
        line.font = STAND_IN.0.to_owned();
        line.base_font = STAND_IN.1.to_owned();
        line.face = None;
        line.decodable = true;
        (line.bold, line.italic) = (false, false);
        line.size = size;
        let origin = &mut line.origin;
        origin.tm = Matrix([size, 0.0, 0.0, size, x, baseline]).then(&back).0;
        (origin.x, origin.baseline, origin.k) = (x, baseline, size);
        let state = &mut origin.state;
        state.font = Some((STAND_IN.0.to_owned(), 1.0));
        (state.char_spacing, state.word_spacing, state.leading, state.rise, state.scale) = (0.0, 0.0, 0.0, 0.0, 1.0);
    }
    if let Some(first) = block.lines.first().and_then(|i| lines.get(*i)) {
        block.size = first.size;
        block.base_font = first.base_font.clone();
        (block.bold, block.italic) = (first.bold, first.italic);
    }
}

/// Resource and `/BaseFont` of the font standing in; the styled rewrite adds the resources named
/// `PCRange…` to the page itself.
const STAND_IN: (&str, &str) = ("PCRangeHelvetica", "Helvetica");

/// Where the ink of a line reaches, in em, when no face can say: Helvetica's capitals and digits.
const CAPITALS: [f64; 2] = [0.0, 0.718];
