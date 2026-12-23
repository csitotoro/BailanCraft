use super::{Arc, BTreeMap, Color32, FontFamily, FontId, LineEditor, Rect};
use pdfcraft_fonts::letter_size::LetterSize;

/// The look shown for a paragraph: the family and weight guessed from its PDF font name.
pub(super) fn source_look(base_font: &str, size: f64, color: [f64; 3], detected_bold: bool, detected_italic: bool) -> pdfcraft_engine::AddedText {
    use pdfcraft_engine::FontFamily as F;
    let name = base_font.to_ascii_lowercase();
    let family = if ["courier", "mono", "consolas", "menlo", "monaco", "lucida console"].iter().any(|s| name.contains(s)) {
        F::Courier
    } else if !name.contains("sans") && ["times", "serif", "roman", "cambria", "georgia", "palatino", "garamond"].iter().any(|s| name.contains(s)) {
        F::Times
    } else {
        F::Helvetica
    };
    pdfcraft_engine::AddedText {
        family,
        bold: detected_bold || ["bold", "black", "heavy", "semibold", "demi"].iter().any(|s| name.contains(s)),
        italic: detected_italic || ["italic", "oblique", "slanted"].iter().any(|s| name.contains(s)),
        size: (size * 10.0).round() / 10.0,
        color,
        ..Default::default()
    }
}

pub(super) fn look_of(b: &pdfcraft_engine::TextBlock) -> pdfcraft_engine::AddedText {
    source_look(&b.base_font, b.size, b.color, b.bold, b.italic)
}

pub(crate) fn editor_font(look: &pdfcraft_engine::AddedText, size: f32) -> FontId {
    let family = match (look.family, look.bold) {
        (pdfcraft_engine::FontFamily::Courier, _) => FontFamily::Monospace,
        (_, true) => FontFamily::Name("semibold".into()),
        (_, false) => FontFamily::Proportional,
    };
    FontId::new(size, family)
}

/// BailanCraft: [`editor_font`] for added text, in its installed face once the interface has it
/// ([`installed_face_family`]), so the box being typed in shows the font chosen for it.
pub(crate) fn added_editor_font(ctx: &egui::Context, look: &pdfcraft_engine::AddedText, size: f32) -> FontId {
    match look.face.as_deref().and_then(|face| installed_face_family(ctx, face)) {
        Some(family) => FontId::new(size, family),
        None => editor_font(look, size),
    }
}

/// BailanCraft: the interface font family that shows the installed face `postscript`, when the
/// interface has it. Otherwise it is loaded (one at a time: a newly chosen face replaces the last)
/// and ready on a later frame; until then `None`, and the box shows the standard font.
pub(crate) fn installed_face_family(ctx: &egui::Context, postscript: &str) -> Option<FontFamily> {
    const PREFIX: &str = "bc-face-";
    let key = pdfcraft_fonts::embedding::face_key(postscript);
    if key.is_empty() {
        return None;
    }
    let name = format!("{PREFIX}{key}");
    let family = FontFamily::Name(name.clone().into());
    if ctx.fonts(|f| f.definitions().families.contains_key(&family)) {
        return Some(family);
    }
    // New fonts take effect on the next pass: ask once, and again only if they were since replaced
    // (a theme or language change installs the interface fonts afresh).
    let asked = egui::Id::unique((PREFIX, key.as_str()));
    let pass = ctx.cumulative_pass_nr();
    if ctx.data(|d| d.get_temp::<u64>(asked)).is_some_and(|at| pass.saturating_sub(at) < 30) {
        return None;
    }
    ctx.data_mut(|d| d.insert_temp(asked, pass));
    let program = pdfcraft_fonts::installed_face_program(postscript)?;
    let mut definitions = ctx.fonts(|f| f.definitions().clone());
    definitions.font_data.retain(|data, _| !data.starts_with(PREFIX));
    definitions.families.retain(|f, _| !matches!(f, FontFamily::Name(n) if n.starts_with(PREFIX)));
    definitions.font_data.insert(name.clone(), Arc::new(egui::FontData::from_owned(program.to_vec())));
    // What the face lacks comes from the interface's own fonts.
    let mut stack = vec![name];
    if let Some(fallback) = definitions.families.get(&FontFamily::Proportional) {
        stack.extend(fallback.iter().cloned());
    }
    definitions.families.insert(family, stack);
    ctx.set_fonts(definitions);
    ctx.request_repaint();
    None
}

pub(super) fn color32(color: [f64; 3]) -> Color32 {
    Color32::from_rgb(
        (color[0].clamp(0.0, 1.0) * 255.0).round() as u8,
        (color[1].clamp(0.0, 1.0) * 255.0).round() as u8,
        (color[2].clamp(0.0, 1.0) * 255.0).round() as u8,
    )
}

/// The dark box behind text too pale to read on white.
pub(super) const DARK_EDITOR_FILL: Color32 = Color32::from_gray(0x26);

/// WCAG relative luminance of an sRGB colour.
pub(super) fn luminance(c: Color32) -> f32 {
    let channel = |v: u8| {
        let v = f32::from(v) / 255.0;
        if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * channel(c.r()) + 0.7152 * channel(c.g()) + 0.0722 * channel(c.b())
}

/// WCAG contrast ratio between two colours (1 to 21).
pub(super) fn contrast(a: Color32, b: Color32) -> f32 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// The inline editor's background for text drawn in `text`: white, or a dark box when the text
/// reads better on that (white or pale text, which would vanish on white).
pub(crate) fn editor_fill(text: Color32) -> Color32 {
    if contrast(text, Color32::WHITE) >= contrast(text, DARK_EDITOR_FILL) { Color32::WHITE } else { DARK_EDITOR_FILL }
}

/// BailanCraft: `stack` with its Latin and Thai interface faces drawing letters as tall as a source
/// font's are (`letters`), as the rewrite sizes its stand-ins. At the source's point size, what TH
/// Sarabun's subset lacks was typed half as large again as the letters around it.
fn fitted_stack(definitions: &mut egui::FontDefinitions, prefix: &str, letters: LetterSize, stack: Vec<String>) -> Vec<String> {
    let latin = letters.fit(LetterSize::of_program(pdfcraft_fonts::INTER_REGULAR));
    let thai = pdfcraft_fonts::thai_draw::static_thai_face().map_or(1.0, |face| letters.fit(LetterSize::of_program(face)));
    let thai_faces: Vec<String> = pdfcraft_fonts::ui_thai_fonts().iter().map(|face| face.name()).collect();
    stack
        .into_iter()
        .map(|name| {
            let fit = if name.starts_with("Inter") {
                latin
            } else if thai_faces.contains(&name) {
                thai
            } else {
                1.0
            };
            let Some(data) = definitions.font_data.get(&name).filter(|_| fit != 1.0) else { return name };
            // The bytes are the interface's own static ones: this copies none.
            let mut data = egui::FontData::clone(data);
            data.tweak.scale *= fit as f32;
            let fitted = format!("{prefix}-{name}");
            definitions.font_data.insert(fitted.clone(), Arc::new(data));
            fitted
        })
        .collect()
}

/// One TextEdit lays out all source runs; its caret and selection span the whole region.
pub(crate) fn install_source_fonts(ctx: &egui::Context, doc: &pdfcraft_engine::Document, page: usize) -> BTreeMap<String, String> {
    let programs = doc.text_editor_fonts(page);
    let letters = doc.text_letter_sizes(page);
    let mut definitions = ctx.fonts(|f| f.definitions().clone());
    // Only the current editor's document fonts live in the atlas. Never accumulate the
    // programs of previously opened files or add them to the interface's default families.
    definitions.font_data.retain(|name, _| !name.starts_with("pdf-source-"));
    definitions.families.retain(|family, _| !matches!(family, FontFamily::Name(name) if name.starts_with("pdf-source-")));
    let mut families = BTreeMap::new();
    for (index, program) in programs.iter().enumerate() {
        let name = format!("pdf-source-{index}");
        definitions.font_data.insert(name.clone(), Arc::new(egui::FontData::from_owned(program.bytes.clone())));
        families.insert(program.resource.clone(), name);
    }
    for program in &programs {
        let Some(name) = families.get(&program.resource) else { continue };
        // Word-created PDFs often split one face into several subsets. Use all of the
        // document's matching subsets before falling back for newly inserted characters.
        let mut stack = vec![name.clone()];
        stack.extend(
            programs
                .iter()
                .filter(|p| {
                    pdfcraft_fonts::embedding::face_key(&p.face) == pdfcraft_fonts::embedding::face_key(&program.face)
                        && p.resource != program.resource
                })
                .filter_map(|p| families.get(&p.resource).cloned()),
        );
        // BailanCraft: then the same face installed on this computer, which the rewrite takes too.
        if let Some(installed) = installed_source_face(&mut definitions, &program.face) {
            stack.push(installed);
        }
        let fallback = definitions.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
        let size = letters.iter().find(|(resource, ..)| *resource == program.resource).map(|(.., size)| *size).unwrap_or_default();
        stack.extend(fitted_stack(&mut definitions, name, size, fallback));
        definitions.families.insert(FontFamily::Name(name.clone().into()), stack);
    }
    // BailanCraft: a Thai font whose program can't be shown (PDFium's subsets, CFF) is stood in for
    // by the interface's faces: at its size, not at its point size.
    for (index, (resource, face, size)) in letters.iter().enumerate() {
        if size.thai.is_none() || families.contains_key(resource) {
            continue;
        }
        let name = format!("pdf-source-thai-{index}");
        let family = if source_look(face, 0.0, [0.0; 3], false, false).bold { FontFamily::Name("semibold".into()) } else { FontFamily::Proportional };
        let stack = definitions.families.get(&family).cloned().unwrap_or_default();
        let stack = fitted_stack(&mut definitions, &name, *size, stack);
        definitions.families.insert(FontFamily::Name(name.clone().into()), stack);
        families.insert(resource.clone(), name);
    }
    if !families.is_empty() {
        ctx.set_fonts(definitions);
    }
    families
}

/// BailanCraft: the installed face named `face` in `definitions`, for as long as the document's
/// fonts are there.
fn installed_source_face(definitions: &mut egui::FontDefinitions, face: &str) -> Option<String> {
    let key = pdfcraft_fonts::embedding::face_key(face);
    let name = format!("pdf-source-installed-{key}");
    if !definitions.font_data.contains_key(&name) {
        let program = pdfcraft_fonts::system_faces::matching(face).into_iter().find_map(pdfcraft_fonts::system_faces::program)?;
        definitions.font_data.insert(name.clone(), Arc::new(egui::FontData::from_owned(program.to_vec())));
    }
    Some(name)
}

pub(super) fn editor_job(ui: &egui::Ui, ed: &LineEditor, text: &str, scale: f32, width: f32) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    // An unchanged PDF row already has an authoritative line break. Do not rewrap it
    // because font rounding or a fallback face measures a fraction of a pixel wider.
    job.wrap.max_width = if text == ed.original && ed.look == ed.look0 && ed.extras == ed.extras0 { f32::INFINITY } else { width };
    if let Some((block, lines)) = &ed.source {
        let lefts: Vec<_> = block.rows.iter().filter_map(|r| r.first().and_then(|i| lines.get(*i)).map(|l| l.rect[0])).collect();
        let left_span = lefts.iter().copied().fold(f64::NEG_INFINITY, f64::max) - lefts.iter().copied().fold(f64::INFINITY, f64::min);
        let centered = block.rows.len() > 1
            && left_span > block.size * 0.5
            && block.rows.iter().all(|row| {
                let rect = row
                    .iter()
                    .filter_map(|i| lines.get(*i))
                    .map(|l| l.rect)
                    .reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]);
                rect.is_some_and(|r| ((r[0] + r[2] - block.rect[0] - block.rect[2]) / 2.0).abs() < block.size)
            });
        if centered {
            job.halign = egui::Align::Center;
        }
        for (range, index) in block.edited_spans(text) {
            let Some(line) = lines.get(index) else { continue };
            let mut look = source_look(&line.base_font, line.size, line.color, line.bold, line.italic);
            look.size = line.size;
            if ed.look.family != ed.look0.family || ed.family_chosen {
                look.family = ed.look.family;
            }
            if ed.look.bold != ed.look0.bold {
                look.bold = ed.look.bold;
            }
            if ed.look.italic != ed.look0.italic {
                look.italic = ed.look.italic;
            }
            if ed.look.color != ed.look0.color {
                look.color = ed.look.color;
            }
            if ed.look.size != ed.look0.size {
                look.size = ed.look.size;
            }
            let mut font = editor_font(&look, (look.size as f32 * scale).clamp(1.0, 300.0));
            let original_face =
                ed.look.family == ed.look0.family && !ed.family_chosen && ed.look.bold == ed.look0.bold && ed.look.italic == ed.look0.italic;
            let embedded = original_face && ed.fonts.contains_key(&line.font);
            if embedded && let Some(name) = ed.fonts.get(&line.font) {
                font.family = FontFamily::Name(name.clone().into());
            }
            let native_width = ui.fonts_mut(|f| f.layout_no_wrap(line.text.clone(), font.clone(), Color32::BLACK).size().x);
            let target_width = ((line.rect[2] - line.rect[0]) * look.size / line.size.max(0.01)) as f32 * scale;
            // BailanCraft: a run of marks alone has no width to hold what is typed after it to.
            let spacing = if original_face && target_width > 0.0 {
                (target_width - native_width) / line.text.chars().count().saturating_sub(1).max(1) as f32
            } else {
                0.0
            };
            job.append(
                text.get(range).unwrap_or_default(),
                0.0,
                egui::TextFormat {
                    font_id: font,
                    extra_letter_spacing: spacing + ed.extras.char_spacing as f32 * scale,
                    color: color32(look.color),
                    italics: look.italic && !embedded,
                    ..Default::default()
                },
            );
        }
    } else {
        job.append(
            text,
            0.0,
            egui::TextFormat {
                font_id: editor_font(&ed.look, ed.size),
                color: color32(ed.look.color),
                italics: ed.look.italic,
                ..Default::default()
            },
        );
    }
    job
}

/// `galley` drawn in no colour: its rows still place the caret and the selection.
pub(super) fn unseen(mut galley: Arc<egui::Galley>) -> Arc<egui::Galley> {
    for placed in &mut Arc::make_mut(&mut galley).rows {
        for vertex in &mut Arc::make_mut(&mut placed.row).visuals.mesh.vertices {
            vertex.color = Color32::TRANSPARENT;
        }
    }
    galley
}

/// Align the editable galley's baselines to the source rows instead of egui's interface
/// leading. Glyphs, meshes, caret and selection receive the same transform.
pub(super) fn editor_galley(ui: &egui::Ui, ed: &LineEditor, text: &str, scale: f32, width: f32) -> Arc<egui::Galley> {
    let mut job = editor_job(ui, ed, text, scale, width);
    let centered = job.halign == egui::Align::Center;
    job.halign = egui::Align::LEFT;
    let mut galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
    let Some((block, lines)) = &ed.source else { return galley };
    let sources: Vec<_> = block
        .rows
        .iter()
        .filter_map(|row| {
            let first = row.first().and_then(|i| lines.get(*i))?;
            let rect = row
                .iter()
                .filter_map(|i| lines.get(*i))
                .map(|l| l.rect)
                .reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])])?;
            Some((first.baseline()[1], rect))
        })
        .collect();
    let Some((first_baseline, first_rect)) = sources.first().copied() else { return galley };
    let leading = if ed.extras.line_spacing > 0.0 {
        ed.extras.line_spacing * ed.look.size
    } else {
        let fallback = if block.lines.len() == 1 && !text.contains('\n') {
            block.lines.first().and_then(|i| lines.get(*i)).map_or(block.size * 1.2, |line| line.wrap_leading())
        } else {
            block.size * 1.5
        };
        sources.windows(2).map(|r| (r[0].0 - r[1].0).abs()).rfind(|v| *v > 0.0).unwrap_or(fallback)
    };
    let g = Arc::make_mut(&mut galley);
    let mut bounds = Rect::NOTHING;
    let mut meshes = Rect::NOTHING;
    // Which line of the text (between `\n`s) each row is on: rows aligned on their own go where
    // the rewrite will put them, in the paragraph's width.
    let mut line = 0usize;
    for (index, placed) in g.rows.iter_mut().enumerate() {
        let own = ed.look.aligns.get(line).copied().flatten();
        if placed.ends_with_newline {
            line = line.saturating_add(1);
        }
        let (last_baseline, last_rect) = sources.last().copied().unwrap_or((first_baseline, first_rect));
        let (baseline, source_rect) = sources
            .get(index)
            .copied()
            .unwrap_or((last_baseline - index.saturating_add(1).saturating_sub(sources.len()) as f64 * leading, last_rect));
        let changed_size = ed.look.size != ed.look0.size;
        let ratio = if changed_size { ed.look.size / ed.look0.size.max(0.01) } else { 1.0 };
        let ascent = (source_rect[3] - sources.get(index).map_or(last_baseline, |s| s.0)) as f32 * scale * ratio as f32;
        let descent = (sources.get(index).map_or(last_baseline, |s| s.0) - source_rect[1]) as f32 * scale * ratio as f32;
        let base_y = (block.rect[3] - baseline) as f32 * scale;
        let row = Arc::make_mut(&mut placed.row);
        placed.pos.y = base_y - ascent;
        let free = (width - row.size.x).max(0.0);
        placed.pos.x = match own {
            Some(pdfcraft_engine::TextAlign::Center) => free / 2.0,
            Some(pdfcraft_engine::TextAlign::Right) => free,
            Some(pdfcraft_engine::TextAlign::Left | pdfcraft_engine::TextAlign::Justify) => 0.0,
            None if centered => (width - row.size.x) / 2.0,
            None => (source_rect[0] - block.rect[0]) as f32 * scale,
        };
        for glyph in &mut row.glyphs {
            let dy = ascent - glyph.pos.y;
            glyph.pos.y = ascent;
            glyph.font_ascent = ascent;
            glyph.font_height = ascent + descent;
            glyph.line_height = ascent + descent;
            if !glyph.uv_rect.is_nothing() {
                for vertex in row.visuals.mesh.vertices.iter_mut().skip(glyph.first_vertex as usize).take(4) {
                    vertex.pos.y += dy;
                }
            }
        }
        row.size.y = (ascent + descent).max(1.0);
        row.visuals.mesh_bounds = row.visuals.mesh.vertices.iter().fold(Rect::NOTHING, |r, v| r.union(Rect::from_min_max(v.pos, v.pos)));
        bounds = bounds.union(Rect::from_min_size(placed.pos, row.size));
        meshes = meshes.union(row.visuals.mesh_bounds.translate(placed.pos.to_vec2()));
    }
    g.rect = Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(bounds.right().max(0.0), bounds.bottom().max(0.0)));
    g.mesh_bounds = meshes;
    galley
}

/// Caret colour that stays visible on a field filled with `fill`: black on light fills, white on dark ones.
pub(crate) fn caret_color_on(fill: Color32) -> Color32 {
    let luma = 299 * u32::from(fill.r()) + 587 * u32::from(fill.g()) + 114 * u32::from(fill.b());
    if luma > 127_500 { Color32::BLACK } else { Color32::WHITE }
}

#[cfg(test)]
mod bailancraft_face_tests {
    use super::*;

    /// BailanCraft: the box being typed in shows the installed face chosen for it, without
    /// committing the text first (Inter stands in for an installed face).
    #[test]
    fn the_box_being_typed_in_switches_to_the_chosen_face() {
        assert!(pdfcraft_fonts::register_face(include_bytes!("../../../../../assets/fonts/Inter-Regular.ttf").to_vec()).is_some());
        let look = pdfcraft_engine::AddedText { face: Some("Inter-Regular".into()), ..Default::default() };
        let plain = pdfcraft_engine::AddedText::default();
        let mut ready = false;
        let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(200.0, 100.0)).build_ui_state(
            move |ui, fonts: &mut Vec<FontId>| {
                let ctx = ui.ctx();
                if !ready {
                    crate::theme::install_fonts(ctx);
                    ready = true;
                    return;
                }
                fonts.push(added_editor_font(ctx, &look, 14.0));
                assert_eq!(added_editor_font(ctx, &plain, 14.0), editor_font(&plain, 14.0), "a standard family is unchanged");
                // The font laid out with must exist in this frame's interface fonts.
                if let Some(font) = fonts.last() {
                    ctx.fonts_mut(|f| f.layout_no_wrap("ทดสอบ Inter".into(), font.clone(), Color32::BLACK));
                }
            },
            Vec::new(),
        );
        h.run_steps(6);
        let shown = h.state().last().cloned();
        assert_eq!(shown.map(|f| f.family), Some(FontFamily::Name("bc-face-interregular".into())));
    }
}
