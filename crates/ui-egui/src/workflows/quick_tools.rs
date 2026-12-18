//! BailanCraft: Quick Tools, a small window of sixteen everyday jobs (`--quick-tools`, the
//! "BailanCraft Quick Tools" shortcut). A job asks for its files, then starts BailanCraft in a
//! window of its own with `--quick-task <job> <files…>`, which opens them and goes straight to
//! the job's tool ([`PdfCraftApp::begin_quick_task`]). Files dropped on a job do the same. The
//! window stays open for the next job.
//!
//! The icons are original artwork (assets/quick-tools, see its LICENSE.txt), drawn in colour.

use egui::{CornerRadius, Rect, Sense, Stroke, Vec2, vec2};

use crate::PdfCraftApp;
use crate::theme::{self, Tokens};

/// What a job asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Files {
    /// One PDF.
    Pdf,
    /// One or more PDFs.
    Pdfs,
    /// One or more images.
    Images,
}

/// One job of the Quick Tools window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuickTask {
    Combine,
    Split,
    Rotate,
    Nup,
    HeaderFooter,
    TextWatermark,
    ImageWatermark,
    Stamp,
    ImagesToPdf,
    PdfToImages,
    Ocr,
    Compress,
    Form,
    FillSign,
    Password,
    Properties,
}

/// The jobs in the window's order, by group (English sources; [`tl!`] translates).
pub const GROUPS: [(&str, [QuickTask; 4]); 4] = [
    ("Pages and files", [QuickTask::Combine, QuickTask::Split, QuickTask::Rotate, QuickTask::Nup]),
    ("Add to the document", [QuickTask::HeaderFooter, QuickTask::TextWatermark, QuickTask::ImageWatermark, QuickTask::Stamp]),
    ("Convert", [QuickTask::ImagesToPdf, QuickTask::PdfToImages, QuickTask::Ocr, QuickTask::Compress]),
    ("Forms, security and information", [QuickTask::Form, QuickTask::FillSign, QuickTask::Password, QuickTask::Properties]),
];

impl QuickTask {
    pub const ALL: [QuickTask; 16] = [
        QuickTask::Combine,
        QuickTask::Split,
        QuickTask::Rotate,
        QuickTask::Nup,
        QuickTask::HeaderFooter,
        QuickTask::TextWatermark,
        QuickTask::ImageWatermark,
        QuickTask::Stamp,
        QuickTask::ImagesToPdf,
        QuickTask::PdfToImages,
        QuickTask::Ocr,
        QuickTask::Compress,
        QuickTask::Form,
        QuickTask::FillSign,
        QuickTask::Password,
        QuickTask::Properties,
    ];

    /// Its name on the command line (`--quick-task`) and its icon's file name.
    pub fn id(self) -> &'static str {
        match self {
            QuickTask::Combine => "combine",
            QuickTask::Split => "split",
            QuickTask::Rotate => "rotate",
            QuickTask::Nup => "nup",
            QuickTask::HeaderFooter => "header-footer",
            QuickTask::TextWatermark => "text-watermark",
            QuickTask::ImageWatermark => "image-watermark",
            QuickTask::Stamp => "stamp",
            QuickTask::ImagesToPdf => "images-to-pdf",
            QuickTask::PdfToImages => "pdf-to-images",
            QuickTask::Ocr => "ocr",
            QuickTask::Compress => "compress",
            QuickTask::Form => "form",
            QuickTask::FillSign => "fill-sign",
            QuickTask::Password => "password",
            QuickTask::Properties => "properties",
        }
    }

    pub fn parse(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.id() == id)
    }

    /// Its label (English source).
    pub fn label(self) -> &'static str {
        match self {
            QuickTask::Combine => "Combine PDFs",
            QuickTask::Split => "Split or reorder pages",
            QuickTask::Rotate => "Rotate or crop pages",
            QuickTask::Nup => "Several pages per sheet",
            QuickTask::HeaderFooter => "Header and footer",
            QuickTask::TextWatermark => "Text watermark",
            QuickTask::ImageWatermark => "Image watermark",
            QuickTask::Stamp => "Thai stamps",
            QuickTask::ImagesToPdf => "Images to PDF",
            QuickTask::PdfToImages => "PDF to images",
            QuickTask::Ocr => "Thai OCR",
            QuickTask::Compress => "Reduce file size",
            QuickTask::Form => "Create or edit form fields",
            QuickTask::FillSign => "Fill & Sign",
            QuickTask::Password => "Add or remove a password",
            QuickTask::Properties => "Document information",
        }
    }

    /// Whether the job finishes in the Quick Tools window ([`super::quick_sheet`]) rather than
    /// opening BailanCraft: the jobs that need no page in front of you.
    pub fn finishes_here(self) -> bool {
        matches!(self, QuickTask::Combine | QuickTask::Split | QuickTask::ImagesToPdf | QuickTask::PdfToImages | QuickTask::Ocr | QuickTask::Compress)
    }

    /// Whether the job may start without asking for its settings. Combine and images to PDF
    /// always show their order: the file picker doesn't promise one.
    pub fn may_skip_settings(self) -> bool {
        matches!(self, QuickTask::Split | QuickTask::PdfToImages | QuickTask::Ocr | QuickTask::Compress)
    }

    pub fn files(self) -> Files {
        match self {
            QuickTask::Combine => Files::Pdfs,
            QuickTask::ImagesToPdf => Files::Images,
            _ => Files::Pdf,
        }
    }

    /// The commands run, in order, once its PDF has opened.
    pub fn commands(self) -> &'static [&'static str] {
        match self {
            QuickTask::Combine | QuickTask::ImagesToPdf => &[],
            QuickTask::Split => &["page.organize"],
            // The crop tool stays on for the page after the rotate dialog closes.
            QuickTask::Rotate => &["page.crop", "page.rotate_dialog"],
            QuickTask::Nup => &["print.dialog"],
            QuickTask::HeaderFooter => &["edit.header_footer"],
            QuickTask::TextWatermark | QuickTask::ImageWatermark => &["edit.watermark"],
            QuickTask::Stamp => &["comment.stamp"],
            QuickTask::PdfToImages => &["export.image"],
            QuickTask::Ocr => &["ocr.recognize"],
            QuickTask::Compress => &["optimize.reduce"],
            QuickTask::Form => &["form.prepare"],
            QuickTask::FillSign => &["sign.fill.text"],
            QuickTask::Password => &["protect.password"],
            QuickTask::Properties => &["file.properties"],
        }
    }

    /// The icon, drawn in colour.
    pub fn icon(self) -> &'static [u8] {
        match self {
            QuickTask::Combine => include_bytes!("../../../../assets/quick-tools/combine.svg"),
            QuickTask::Split => include_bytes!("../../../../assets/quick-tools/split.svg"),
            QuickTask::Rotate => include_bytes!("../../../../assets/quick-tools/rotate.svg"),
            QuickTask::Nup => include_bytes!("../../../../assets/quick-tools/nup.svg"),
            QuickTask::HeaderFooter => include_bytes!("../../../../assets/quick-tools/header-footer.svg"),
            QuickTask::TextWatermark => include_bytes!("../../../../assets/quick-tools/text-watermark.svg"),
            QuickTask::ImageWatermark => include_bytes!("../../../../assets/quick-tools/image-watermark.svg"),
            QuickTask::Stamp => include_bytes!("../../../../assets/quick-tools/stamp.svg"),
            QuickTask::ImagesToPdf => include_bytes!("../../../../assets/quick-tools/images-to-pdf.svg"),
            QuickTask::PdfToImages => include_bytes!("../../../../assets/quick-tools/pdf-to-images.svg"),
            QuickTask::Ocr => include_bytes!("../../../../assets/quick-tools/ocr.svg"),
            QuickTask::Compress => include_bytes!("../../../../assets/quick-tools/compress.svg"),
            QuickTask::Form => include_bytes!("../../../../assets/quick-tools/form.svg"),
            QuickTask::FillSign => include_bytes!("../../../../assets/quick-tools/fill-sign.svg"),
            QuickTask::Password => include_bytes!("../../../../assets/quick-tools/password.svg"),
            QuickTask::Properties => include_bytes!("../../../../assets/quick-tools/properties.svg"),
        }
    }

    pub(crate) fn image(self) -> egui::ImageSource<'static> {
        egui::ImageSource::Bytes { uri: format!("bytes://quick-tools/{}.svg", self.id()).into(), bytes: self.icon().into() }
    }

    /// Whether `path` is a file this job takes, by its extension.
    pub fn takes(self, path: &std::path::Path) -> bool {
        let ext = path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).unwrap_or_default();
        match self.files() {
            Files::Images => matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "tif" | "tiff" | "bmp" | "gif" | "webp"),
            Files::Pdf | Files::Pdfs => ext == "pdf",
        }
    }

    /// The arguments that start BailanCraft on `files` for this job.
    pub fn arguments(self, files: &[std::path::PathBuf]) -> Vec<String> {
        let mut args = vec!["--new-window".to_string(), "--quick-task".to_string(), self.id().to_string()];
        let files = files.iter().filter(|p| self.takes(p));
        match self.files() {
            Files::Pdf => args.extend(files.take(1).map(|p| p.to_string_lossy().into_owned())),
            Files::Pdfs | Files::Images => args.extend(files.map(|p| p.to_string_lossy().into_owned())),
        }
        args
    }
}

/// The Quick Tools window's own icon (the shortcut's, as an image).
pub const WINDOW_ICON_PNG: &[u8] = include_bytes!("../../../../assets/quick-tools/quick-tools-256.png");

impl PdfCraftApp {
    /// Show the Quick Tools window instead of documents (`--quick-tools`).
    pub fn set_quick_tools(&mut self, on: bool) {
        self.quick_tools = on;
    }

    pub fn quick_tools_showing(&self) -> bool {
        self.quick_tools
    }

    /// `--quick-task`: open `files` for `task` and go to its tool once the PDF has opened.
    /// Desktop only: it opens files from disk (a command-line switch of the desktop app).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn begin_quick_task(&mut self, task: QuickTask, files: &[String]) {
        match task {
            QuickTask::Combine => {
                self.open_combine_tab();
                let paths: Vec<std::path::PathBuf> = files.iter().map(std::path::PathBuf::from).collect();
                if !paths.is_empty() {
                    self.use_paths(crate::files::FilePurpose::Combine, &paths);
                }
            }
            QuickTask::ImagesToPdf => {
                if files.is_empty() {
                    self.execute("create.images");
                } else if let Err(e) = self.begin_image_import_paths(files) {
                    self.notify(e);
                }
            }
            _ => match files.first() {
                Some(path) => {
                    self.open_path(path);
                    self.quick_task = Some(task);
                }
                None => self.notify_tr("Choose a PDF for this tool"),
            },
        }
    }

    /// `--quick-tools --quick-task <job> <files…>` (from the cat): the Quick Tools window opens on
    /// that job.
    pub fn begin_quick_tools_job(&mut self, task: QuickTask, files: &[String]) {
        let paths: Vec<std::path::PathBuf> = files.iter().map(std::path::PathBuf::from).collect();
        self.quick_files_chosen(task, &paths);
    }

    /// The job waiting for its PDF: run once the document is showing. Called every frame.
    pub(crate) fn poll_quick_task(&mut self) {
        let Some(task) = self.quick_task else { return };
        #[cfg(not(target_arch = "wasm32"))]
        let opening = !self.pending_opens.is_empty();
        #[cfg(target_arch = "wasm32")]
        let opening = false;
        if opening || self.password_prompt.is_some() || self.active.is_none() {
            // A PDF that failed to open leaves nothing to wait for.
            if !opening && self.password_prompt.is_none() && self.views.is_empty() {
                self.quick_task = None;
            }
            return;
        }
        self.quick_task = None;
        for command in task.commands() {
            self.execute(command);
        }
        match task {
            QuickTask::Nup => {
                // Several pages per sheet, saved as a PDF (Print ▸ Multiple, Save as PDF).
                self.print_draft.handling = crate::print_ui::Handling::Multiple;
                self.print_draft.printer = None;
                self.print_draft.printer_picked = true;
            }
            QuickTask::ImageWatermark => self.marks_draft.use_file = true,
            _ => {}
        }
    }

    /// Ask for `task`'s files, then start it.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn pick_for_quick_task(&mut self, task: QuickTask) {
        let dialog = rfd::AsyncFileDialog::new();
        let dialog = match task.files() {
            Files::Images => dialog.add_filter(tl!("Images"), &["png", "jpg", "jpeg", "tif", "tiff", "bmp", "gif", "webp"]),
            Files::Pdf | Files::Pdfs => dialog.add_filter("PDF", &["pdf", "PDF"]),
        };
        let ask = match task.files() {
            Files::Pdf => crate::pickers::Ask::File(dialog),
            Files::Pdfs | Files::Images => crate::pickers::Ask::Files(dialog),
        };
        self.ask(ask, None, move |app, paths| {
            if !paths.is_empty() {
                app.quick_files_chosen(task, &paths);
            }
        });
    }

    /// Start BailanCraft on `paths` for `task`, in a window of its own.
    pub(crate) fn launch_quick_task(&mut self, task: QuickTask, paths: &[std::path::PathBuf]) {
        let args = task.arguments(paths);
        if args.len() <= 3 {
            self.notify_tr(match task.files() {
                Files::Images => "Choose images for this tool",
                Files::Pdf | Files::Pdfs => "Choose a PDF for this tool",
            });
            return;
        }
        self.launch_bailancraft(args);
    }

    /// Start BailanCraft with `args` (recorded instead in tests).
    pub(crate) fn launch_bailancraft(&mut self, args: Vec<String>) {
        if let Some(launched) = self.quick_launches.as_mut() {
            launched.push(args);
            return;
        }
        let started = std::env::current_exe().and_then(|exe| std::process::Command::new(exe).args(&args).spawn());
        if let Err(e) = started {
            self.notify_fmt("Couldn't start BailanCraft: {e}", &[("e", &e.to_string())]);
        }
    }
}

/// The Quick Tools window, which fills the app's window.
pub(crate) fn show(app: &mut PdfCraftApp, ui: &mut egui::Ui) {
    let t = Tokens::get(ui.ctx());
    let dropped: Vec<std::path::PathBuf> =
        ui.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect());
    let dragging = ui.input(|i| !i.raw.hovered_files.is_empty());
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let mut chosen: Option<QuickTask> = None;
    let mut dropped_on: Option<QuickTask> = None;
    let mut open_app = false;
    let mut show_cat = false;
    egui::Panel::bottom("quick-tools-footer").frame(egui::Frame::new().fill(t.panel).inner_margin(egui::Margin::symmetric(16, 10))).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(tl!("Click a tool, then choose a file. Or drop files on a tool.")).color(t.text_muted).font(theme::regular(12.0)),
            );
            ui.add_space(8.0);
            let (badge, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
            super::quick_sheet::paint_badge(ui.painter(), badge.center());
            ui.label(egui::RichText::new(tl!("Finishes in this window")).color(t.text_muted).font(theme::regular(12.0)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if crate::widgets::pill_button(ui, tl!("Open BailanCraft"), false).clicked() {
                    open_app = true;
                }
                // BailanCraft: the cat that opens these jobs from the corner of the screen.
                if super::quick_cat::show_cat_button(ui, tl!("Show the cat")).clicked() {
                    show_cat = true;
                }
            });
        });
    });
    egui::CentralPanel::default().frame(egui::Frame::new().fill(t.pasteboard).inner_margin(egui::Margin::symmetric(16, 8))).show(ui, |ui| {
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            if app.quick_sheet.is_some() {
                ui.add_space(8.0);
                super::quick_sheet::show(app, ui);
                return;
            }
            let mut number = 0;
            for (group, tasks) in GROUPS {
                ui.add_space(8.0);
                ui.label(egui::RichText::new(tl!(group)).color(t.text_muted).font(theme::semibold(12.0)));
                ui.add_space(4.0);
                let gap = 10.0;
                let width = ((ui.available_width() - gap * 3.0) / 4.0).max(90.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for task in tasks {
                        number += 1;
                        let (rect, resp) = ui.allocate_exact_size(vec2(width, 104.0), Sense::click());
                        let under_drag = dragging && pointer.is_some_and(|p| rect.contains(p));
                        let hovered = resp.hovered() || under_drag;
                        let fill = if hovered { t.hover } else { t.card };
                        let stroke = Stroke::new(if under_drag { 2.0 } else { 1.0 }, if under_drag { t.accent } else { t.border });
                        ui.painter().rect(rect, CornerRadius::same(12), fill, stroke, egui::StrokeKind::Inside);
                        let icon = Rect::from_center_size(rect.center_top() + vec2(0.0, 36.0), Vec2::splat(48.0));
                        egui::Image::new(task.image()).fit_to_exact_size(Vec2::splat(48.0)).paint_at(ui, icon);
                        if task.finishes_here() {
                            super::quick_sheet::paint_badge(ui.painter(), rect.right_top() + vec2(-15.0, 15.0));
                        }
                        let label = format!("{number}. {}", tl!(task.label()));
                        let galley = ui.painter().layout(label.clone(), theme::regular(12.5), t.text, rect.width() - 12.0);
                        let at = egui::pos2(rect.center().x - galley.size().x / 2.0, rect.top() + 68.0);
                        ui.painter().galley(at, galley, t.text);
                        // A screen reader (and the tests) know each card by its label.
                        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
                        let resp = theme::hand(resp).on_hover_text(label);
                        if resp.clicked() {
                            chosen = Some(task);
                        }
                        if !dropped.is_empty() && pointer.is_some_and(|p| rect.contains(p)) {
                            dropped_on = Some(task);
                        }
                    }
                });
            }
            ui.add_space(8.0);
        });
    });
    let on_sheet = app.quick_sheet.as_ref().map(|s| (s.task, matches!(s.stage, super::quick_sheet::Stage::Settings)));
    if let Some((task, settings)) = on_sheet {
        // Files dropped on a combine or images job join its list; other jobs take what they have.
        if !dropped.is_empty() {
            match app.quick_sheet.as_mut() {
                Some(sheet) if settings && task.files() != Files::Pdf && dropped.iter().any(|p| task.takes(p)) => {
                    sheet.files.extend(dropped.iter().filter(|p| task.takes(p)).cloned());
                    sheet.files_changed();
                }
                _ => app.notify_tr("Finish or go back from this job first"),
            }
        }
    } else if let Some(task) = dropped_on {
        app.quick_files_chosen(task, &dropped);
    } else if !dropped.is_empty() {
        app.notify_tr("Drop the files on one of the tools");
    }
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(task) = chosen {
        app.pick_for_quick_task(task);
    }
    #[cfg(target_arch = "wasm32")]
    let _ = chosen;
    if open_app {
        app.launch_bailancraft(vec!["--new-window".to_string()]);
    }
    if show_cat {
        app.launch_bailancraft(vec!["--quick-cat".to_string()]);
    }
    // Keep the drop highlight following the pointer while files are dragged over.
    if dragging {
        ui.ctx().request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_job_has_an_id_a_label_an_icon_and_a_way_in() {
        let mut ids = std::collections::HashSet::new();
        for task in QuickTask::ALL {
            assert!(ids.insert(task.id()), "{} twice", task.id());
            assert_eq!(QuickTask::parse(task.id()), Some(task));
            assert!(std::str::from_utf8(task.icon()).is_ok_and(|svg| svg.starts_with("<svg")), "{}", task.id());
            // Text in an icon needs a font the SVG loader may not have: shapes only.
            assert!(!std::str::from_utf8(task.icon()).unwrap_or_default().contains("<text"), "{}", task.id());
            for command in task.commands() {
                assert!(pdfcraft_engine::commands::command(command).is_some(), "{} runs unknown {command}", task.id());
            }
        }
        assert_eq!(GROUPS.iter().flat_map(|(_, t)| t).count(), 16);
        assert_eq!(QuickTask::parse("nothing"), None);
    }

    #[test]
    fn a_job_starts_bailancraft_on_the_files_it_takes() {
        let files = |names: &[&str]| names.iter().map(std::path::PathBuf::from).collect::<Vec<_>>();
        assert_eq!(
            QuickTask::Combine.arguments(&files(&["a.pdf", "b.PDF", "notes.txt"])),
            ["--new-window", "--quick-task", "combine", "a.pdf", "b.PDF"]
        );
        // One PDF for a job on one document.
        assert_eq!(QuickTask::TextWatermark.arguments(&files(&["a.pdf", "b.pdf"])), ["--new-window", "--quick-task", "text-watermark", "a.pdf"]);
        assert_eq!(
            QuickTask::ImagesToPdf.arguments(&files(&["scan.JPG", "a.pdf", "b.png"])),
            ["--new-window", "--quick-task", "images-to-pdf", "scan.JPG", "b.png"]
        );
        // Nothing it takes: nothing to start.
        assert_eq!(QuickTask::Ocr.arguments(&files(&["photo.png"])).len(), 3);
    }
}
