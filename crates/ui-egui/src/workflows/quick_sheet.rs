//! BailanCraft: the Quick Tools jobs that finish in the Quick Tools window ([`quick_jobs`]):
//! a short page of settings, the progress while the job runs, and what it saved. Jobs that need
//! the page in front of you still open BailanCraft ([`QuickTask::finishes_here`]).

use std::path::{Path, PathBuf};

use egui::{Color32, CornerRadius, Sense, Stroke, Vec2, vec2};

use super::quick_jobs::{self, Failure, Job, Level, Outcome, PageAction, PagesError, Picture, Running, SplitMode};
use super::quick_tools::{Files, QuickTask};
use crate::PdfCraftApp;
use crate::theme::{self, Tokens};

/// The colour of the "finishes here" badge and of a finished job's tick.
pub(crate) const DONE_GREEN: Color32 = Color32::from_rgb(0x1D, 0x9E, 0x75);

/// A job of the Quick Tools window from its settings to its result.
pub(crate) struct Sheet {
    pub task: QuickTask,
    pub files: Vec<PathBuf>,
    pub folder: PathBuf,
    pub name: String,
    /// "Use these settings next time without asking".
    pub remember: bool,
    /// Started without asking for its settings.
    pub skipped: bool,
    /// Why Start did nothing, until the next edit.
    pub problem: Option<String>,
    /// The name was typed and the folder chosen, rather than following the first file.
    pub name_typed: bool,
    pub folder_chosen: bool,
    /// Split/reorder: the PDF's page count (`None` when it can't be read), and the pages typed
    /// for extract, reorder and delete.
    pub page_count: Option<usize>,
    pub extract_pages: String,
    pub reorder_pages: String,
    pub delete_pages: String,
    pub stage: Stage,
}

pub(crate) enum Stage {
    Settings,
    Running(Running),
    Done(Outcome),
    Failed(String),
}

impl Sheet {
    fn new(task: QuickTask, files: Vec<PathBuf>, remember: bool) -> Sheet {
        let mut sheet = Sheet {
            task,
            files,
            folder: PathBuf::new(),
            name: String::new(),
            remember,
            skipped: false,
            problem: None,
            name_typed: false,
            folder_chosen: false,
            page_count: None,
            extract_pages: "1".into(),
            reorder_pages: String::new(),
            delete_pages: String::new(),
            stage: Stage::Settings,
        };
        if task == QuickTask::Split
            && let Some(first) = sheet.files.first()
        {
            sheet.page_count = quick_jobs::count_pages(first);
            if let Some(n) = sheet.page_count.filter(|n| *n > 1) {
                sheet.reorder_pages = format!("1-{n}");
            }
        }
        sheet.files_changed();
        sheet
    }

    /// The files were added, removed or put in another order: the result follows the first
    /// file (its name, its folder) unless a name was typed or a folder chosen.
    pub(crate) fn files_changed(&mut self) {
        self.problem = None;
        if !self.folder_chosen
            && let Some(first) = self.files.first()
        {
            self.folder = first
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .map(Path::to_path_buf)
                .unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
        }
        if !self.name_typed {
            self.name = default_name(self.task, &self.files);
        }
    }
}

/// The result's name: `{name} (combined).pdf` and the like, in the app's language.
pub(crate) fn default_name(task: QuickTask, files: &[PathBuf]) -> String {
    let stem = files.first().map(|f| quick_jobs::file_stem(f)).unwrap_or_else(|| "document".into());
    let named = |template: &str| crate::i18n::fmt(template, &[("name", &stem)]);
    match task {
        QuickTask::Combine => named(tl!("{name} (combined).pdf")),
        QuickTask::ImagesToPdf => format!("{stem}.pdf"),
        QuickTask::Split => named(tl!("{name} (split)")),
        QuickTask::PdfToImages => named(tl!("{name} (images)")),
        QuickTask::Ocr => format!("{stem} (OCR).pdf"),
        QuickTask::Compress => named(tl!("{name} (compressed).pdf")),
        _ => format!("{stem}.pdf"),
    }
}

/// The split/reorder job's result name, as set up now.
fn page_name(sheet: &Sheet, prefs: &quick_jobs::QuickPrefs) -> String {
    let stem = sheet.files.first().map(|f| quick_jobs::file_stem(f)).unwrap_or_else(|| "document".into());
    let named = |template: &str| crate::i18n::fmt(template, &[("name", &stem)]);
    match prefs.page_action {
        PageAction::Split => named(tl!("{name} (split)")),
        PageAction::Extract if prefs.one_file_each => named(tl!("{name} (pages)")),
        PageAction::Extract => {
            // The pages typed, as far as a file name can carry them.
            let pages: String = sheet
                .extract_pages
                .trim()
                .chars()
                .map(|c| if c.is_control() || matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') { '_' } else { c })
                .take(40)
                .collect();
            if pages.is_empty() {
                format!("{}.pdf", named(tl!("{name} (pages)")))
            } else {
                crate::i18n::fmt(tl!("{name} (pages {pages}).pdf"), &[("name", &stem), ("pages", pages.trim_end())])
            }
        }
        PageAction::Reorder => named(tl!("{name} (reordered).pdf")),
        PageAction::Delete => named(tl!("{name} (pages deleted).pdf")),
    }
}

/// The name of the other pages' PDF (extract, "save the other pages").
fn rest_name(sheet: &Sheet) -> String {
    let stem = sheet.files.first().map(|f| quick_jobs::file_stem(f)).unwrap_or_else(|| "document".into());
    crate::i18n::fmt(tl!("{name} (other pages).pdf"), &[("name", &stem)])
}

/// Whether the job's result is a folder rather than one PDF.
fn makes_folder(task: QuickTask, prefs: &quick_jobs::QuickPrefs) -> bool {
    match task {
        QuickTask::PdfToImages => true,
        QuickTask::Split => match prefs.page_action {
            PageAction::Split => true,
            PageAction::Extract => prefs.one_file_each,
            PageAction::Reorder | PageAction::Delete => false,
        },
        _ => false,
    }
}

/// The pages typed for extract, reorder or delete; empty for the other jobs.
fn listed_pages(sheet: &Sheet, prefs: &quick_jobs::QuickPrefs) -> Result<Vec<usize>, String> {
    if sheet.task != QuickTask::Split || prefs.page_action == PageAction::Split {
        return Ok(Vec::new());
    }
    let Some(count) = sheet.page_count else { return Err(tl!("Couldn't read the pages of this PDF").to_string()) };
    let text = match prefs.page_action {
        PageAction::Reorder => &sheet.reorder_pages,
        PageAction::Delete => &sheet.delete_pages,
        _ => &sheet.extract_pages,
    };
    let pages = quick_jobs::parse_pages(text, count).map_err(|e| match e {
        PagesError::Empty => tl!("Type the pages").to_string(),
        PagesError::Unknown(part) => crate::i18n::fmt(tl!("\"{part}\" isn't a page"), &[("part", &part)]),
        PagesError::OutOfRange(part) => crate::i18n::fmt(tl!("This file has {n} pages: {part}"), &[("n", &count.to_string()), ("part", &part)]),
        PagesError::TooMany => tl!("Too many pages listed").to_string(),
        PagesError::NoPages => tl!("No pages match").to_string(),
    })?;
    if prefs.page_action == PageAction::Delete && quick_jobs::other_pages(&pages, count).is_empty() {
        return Err(tl!("Keep at least one page").to_string());
    }
    Ok(pages)
}

/// Pages as people write them: "1-3, 7, 5" (1-based, runs going up joined), shortened when long.
fn page_list(pages: &[usize]) -> String {
    let mut runs: Vec<String> = Vec::new();
    let mut i = 0;
    while let Some(&start) = pages.get(i) {
        let mut end = i;
        while pages.get(end + 1).is_some_and(|&n| Some(n) == pages.get(end).and_then(|p| p.checked_add(1))) {
            end += 1;
        }
        let last = pages.get(end).copied().unwrap_or(start);
        runs.push(if end == i { format!("{}", start + 1) } else { format!("{}-{}", start + 1, last + 1) });
        i = end + 1;
        if runs.len() == 12 {
            if i < pages.len() {
                runs.push("…".into());
            }
            break;
        }
    }
    runs.join(", ")
}

/// What extract, reorder or delete will save, for the line under the settings.
fn page_preview(sheet: &Sheet, prefs: &quick_jobs::QuickPrefs) -> Result<Vec<String>, String> {
    let pages = listed_pages(sheet, prefs)?;
    let count = sheet.page_count.unwrap_or(0);
    let n_pages = |n: usize| crate::i18n::fmt(tl!("{n} pages"), &[("n", &n.to_string())]);
    let mut lines = Vec::new();
    match prefs.page_action {
        PageAction::Split => {}
        PageAction::Extract => {
            if prefs.one_file_each {
                let files = crate::i18n::fmt(tl!("{n} files"), &[("n", &pages.len().to_string())]);
                lines.push(format!("{}/ · {files}", sheet.name.trim()));
            } else {
                lines.push(format!("{} · {}: {}", sheet.name.trim(), n_pages(pages.len()), page_list(&pages)));
            }
            if prefs.save_rest {
                let rest = quick_jobs::other_pages(&pages, count);
                lines.push(if rest.is_empty() {
                    tl!("No other pages to save").to_string()
                } else {
                    format!("{} · {}: {}", rest_name(sheet), n_pages(rest.len()), page_list(&rest))
                });
            }
        }
        PageAction::Reorder => {
            lines.push(format!("{} · {}", sheet.name.trim(), page_list(&pages)));
            let missing = quick_jobs::other_pages(&pages, count);
            if !missing.is_empty() {
                lines.push(crate::i18n::fmt(tl!("Pages {pages} aren't listed and won't be in the new file"), &[("pages", &page_list(&missing))]));
            }
        }
        PageAction::Delete => {
            let left = quick_jobs::other_pages(&pages, count);
            lines.push(format!("{} · {}: {}", sheet.name.trim(), n_pages(left.len()), page_list(&left)));
        }
    }
    Ok(lines)
}

/// Where the Quick Tools window keeps [`quick_jobs::QuickPrefs`] in its own storage.
pub const QUICK_PREFS_KEY: &str = "bailancraft-quick-jobs";

impl PdfCraftApp {
    /// The jobs' settings, as stored under [`QUICK_PREFS_KEY`].
    pub fn quick_prefs_json(&self) -> String {
        serde_json::to_string(&self.quick_prefs).unwrap_or_default()
    }

    /// Settings stored by [`Self::quick_prefs_json`]; anything unreadable keeps the defaults.
    pub fn restore_quick_prefs(&mut self, json: &str) {
        if let Ok(prefs) = serde_json::from_str::<quick_jobs::QuickPrefs>(json) {
            self.quick_prefs = prefs.sanitized();
        }
    }

    /// Where the Quick Tools job stands (tests and automation): "settings", "running", "done"
    /// or "failed: …"; `None` while the jobs are listed.
    pub fn quick_job_stage(&self) -> Option<String> {
        self.quick_sheet.as_ref().map(|s| match &s.stage {
            Stage::Settings => "settings".to_string(),
            Stage::Running(_) => "running".to_string(),
            Stage::Done(_) => "done".to_string(),
            Stage::Failed(e) => format!("failed: {e}"),
        })
    }

    /// The file or folder the finished Quick Tools job saved.
    pub fn quick_job_saved(&self) -> Option<PathBuf> {
        match self.quick_sheet.as_ref().map(|s| &s.stage) {
            Some(Stage::Done(Outcome::Saved { path, .. } | Outcome::Folder { path, .. } | Outcome::Pages { path, .. })) => Some(path.clone()),
            _ => None,
        }
    }

    /// The files the Quick Tools job works on, in order.
    pub fn quick_job_files(&self) -> Vec<PathBuf> {
        self.quick_sheet.as_ref().map(|s| s.files.clone()).unwrap_or_default()
    }

    /// A job's files are chosen (picked or dropped): finish it here or open BailanCraft for it.
    pub(crate) fn quick_files_chosen(&mut self, task: QuickTask, paths: &[PathBuf]) {
        // BailanCraft: the cat starts its jobs in a window of their own.
        if self.quick_cat.is_some() {
            self.cat_files_chosen(task, paths);
            return;
        }
        if !task.finishes_here() {
            self.launch_quick_task(task, paths);
            return;
        }
        let mut files: Vec<PathBuf> = paths.iter().filter(|p| task.takes(p)).cloned().collect();
        if task.files() == Files::Pdf {
            files.truncate(1);
        }
        if files.is_empty() {
            self.notify_tr(match task.files() {
                Files::Images => "Choose images for this tool",
                Files::Pdf | Files::Pdfs => "Choose a PDF for this tool",
            });
            return;
        }
        let skip = self.quick_prefs.skips(task);
        let mut sheet = Sheet::new(task, files, skip);
        if skip {
            sheet.skipped = true;
            self.quick_sheet = Some(sheet);
            self.start_quick_job();
        } else {
            self.quick_sheet = Some(sheet);
        }
    }

    /// Start the job on the sheet, once its settings make sense.
    pub(crate) fn start_quick_job(&mut self) {
        let prefs = self.quick_prefs.clone();
        let Some(sheet) = self.quick_sheet.as_mut() else { return };
        if sheet.task == QuickTask::Split && !sheet.name_typed {
            sheet.name = page_name(sheet, &prefs);
        }
        let folder_result = makes_folder(sheet.task, &prefs);
        let typed = sheet.name.trim();
        // A name that is only ".pdf" has nothing before it: refused like an empty one.
        let bare = if folder_result || !typed.to_ascii_lowercase().ends_with(".pdf") {
            typed
        } else {
            typed.get(..typed.len().saturating_sub(4)).unwrap_or_default()
        };
        let mut name = if bare.trim().is_empty() { String::new() } else { typed.to_string() };
        if !folder_result && !name.is_empty() && !name.to_ascii_lowercase().ends_with(".pdf") {
            name.push_str(".pdf");
        }
        let pages = listed_pages(sheet, &prefs);
        sheet.problem = if let Err(problem) = &pages {
            Some(problem.clone())
        } else if sheet.task == QuickTask::Combine && sheet.files.len() < 2 {
            Some(tl!("Add at least two files to combine").to_string())
        } else if sheet.files.is_empty() {
            Some(tl!("Add a file first").to_string())
        } else if !quick_jobs::usable_name(&name) {
            Some(tl!("Type a name without \\ / : * ? \" < > |").to_string())
        } else if !sheet.folder.is_dir() {
            Some(tl!("Choose a folder to save in").to_string())
        } else {
            None
        };
        if sheet.problem.is_some() {
            // A job started without asking shows its settings instead.
            sheet.stage = Stage::Settings;
            return;
        }
        let (task, remember) = (sheet.task, sheet.remember);
        sheet.name = name.clone();
        let job = Job {
            task,
            files: sheet.files.clone(),
            folder: sheet.folder.clone(),
            name,
            pages: pages.unwrap_or_default(),
            rest_name: rest_name(sheet),
            prefs,
        };
        sheet.stage = Stage::Running(Running::start(job));
        self.quick_prefs.set_skip(task, remember);
    }

    /// Pick up a finished job. Called every frame.
    pub(crate) fn poll_quick_job(&mut self, ctx: &egui::Context) {
        let Some(sheet) = self.quick_sheet.as_mut() else { return };
        let Stage::Running(running) = &sheet.stage else { return };
        match running.finished() {
            None => ctx.request_repaint_after(std::time::Duration::from_millis(100)),
            Some(Ok(outcome)) => {
                // "Open the new PDF in BailanCraft" (split/reorder job).
                let open = match &outcome {
                    Outcome::Pages { path, folder: false, .. } if self.quick_prefs.open_result => Some(path.clone()),
                    _ => None,
                };
                sheet.stage = Stage::Done(outcome);
                if let Some(path) = open {
                    self.launch_bailancraft(vec!["--new-window".to_string(), path.to_string_lossy().into_owned()]);
                }
            }
            Some(Err(Failure::Cancelled)) => {
                if sheet.skipped {
                    self.quick_sheet = None;
                } else {
                    sheet.stage = Stage::Settings;
                }
            }
            Some(Err(Failure::Error(e))) => sheet.stage = Stage::Failed(e),
        }
    }

    /// Add files to a combine or images job.
    #[cfg(not(target_arch = "wasm32"))]
    fn add_quick_files(&mut self, task: QuickTask) {
        let dialog = rfd::AsyncFileDialog::new();
        let dialog = match task.files() {
            Files::Images => dialog.add_filter(tl!("Images"), &["png", "jpg", "jpeg", "tif", "tiff", "bmp", "gif", "webp"]),
            Files::Pdf | Files::Pdfs => dialog.add_filter("PDF", &["pdf", "PDF"]),
        };
        self.ask(crate::pickers::Ask::Files(dialog), None, move |app, paths| {
            if let Some(sheet) = app.quick_sheet.as_mut() {
                sheet.files.extend(paths.into_iter().filter(|p| task.takes(p)));
                sheet.files_changed();
            }
        });
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn choose_quick_folder(&mut self) {
        let mut dialog = rfd::AsyncFileDialog::new();
        if let Some(sheet) = &self.quick_sheet {
            dialog = dialog.set_directory(&sheet.folder);
        }
        self.ask(crate::pickers::Ask::Folder(dialog), None, |app, paths| {
            if let (Some(sheet), Some(folder)) = (app.quick_sheet.as_mut(), paths.into_iter().next()) {
                sheet.folder = folder;
                sheet.folder_chosen = true;
                sheet.problem = None;
            }
        });
    }
}

/// What the sheet's buttons asked for, done once drawing is over.
enum Act {
    Back,
    Start,
    FineTune,
    Cancel,
    AddFiles,
    ChooseFolder,
    Reveal(PathBuf),
    OpenPdf(PathBuf),
    AskNextTime,
}

/// The sheet, in place of the jobs.
pub(crate) fn show(app: &mut PdfCraftApp, ui: &mut egui::Ui) {
    let t = Tokens::get(ui.ctx());
    let mut act: Option<Act> = None;
    let Some(sheet) = app.quick_sheet.as_mut() else { return };
    let prefs = &mut app.quick_prefs;
    let task = sheet.task;
    egui::Frame::new()
        .fill(t.card)
        .stroke(Stroke::new(1.0, t.border))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(egui::Margin::same(18))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::hover());
                egui::Image::new(task.image()).fit_to_exact_size(Vec2::splat(36.0)).paint_at(ui, rect);
                ui.add_space(6.0);
                ui.vertical(|ui| {
                    ui.label(egui::RichText::new(tl!(task.label())).font(theme::semibold(16.0)).color(t.text));
                    let files = match sheet.files.as_slice() {
                        [one] => file_name(one),
                        many => crate::i18n::fmt(tl!("{n} files"), &[("n", &many.len().to_string())]),
                    };
                    ui.label(egui::RichText::new(files).font(theme::regular(12.0)).color(t.text_muted));
                });
            });
            ui.add_space(12.0);
            match &sheet.stage {
                Stage::Settings => act = settings(ui, &t, sheet, prefs),
                Stage::Running(running) => {
                    let (done, total) = running.progress();
                    let fraction = if total == 0 { 0.0 } else { done as f32 / total as f32 };
                    let text = if total == 0 {
                        tl!("Working…").to_string()
                    } else {
                        crate::i18n::fmt(tl!("{done} of {total}"), &[("done", &done.to_string()), ("total", &total.to_string())])
                    };
                    ui.add(egui::ProgressBar::new(fraction).text(text).animate(true));
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if crate::widgets::pill_button(ui, tl!("Cancel"), false).clicked() {
                                act = Some(Act::Cancel);
                            }
                        });
                    });
                }
                Stage::Done(outcome) => act = result(ui, &t, sheet.skipped, outcome),
                Stage::Failed(e) => {
                    ui.label(
                        egui::RichText::new(crate::i18n::fmt(tl!("Couldn't finish the job: {e}"), &[("e", e)])).color(ui.visuals().error_fg_color),
                    );
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if crate::widgets::pill_button(ui, tl!("Back"), false).clicked() {
                            act = Some(Act::Back);
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if crate::widgets::pill_button(ui, tl!("Fine-tune in BailanCraft"), false).clicked() {
                                act = Some(Act::FineTune);
                            }
                        });
                    });
                }
            }
        });
    let Some(act) = act else { return };
    match act {
        Act::Back => {
            let failed = matches!(app.quick_sheet.as_ref().map(|s| &s.stage), Some(Stage::Failed(_)));
            match app.quick_sheet.as_mut() {
                Some(sheet) if failed => sheet.stage = Stage::Settings,
                _ => app.quick_sheet = None,
            }
        }
        Act::Start => app.start_quick_job(),
        Act::FineTune => {
            if let Some(sheet) = app.quick_sheet.take() {
                app.launch_quick_task(sheet.task, &sheet.files);
            }
        }
        Act::Cancel => {
            if let Some(Stage::Running(running)) = app.quick_sheet.as_ref().map(|s| &s.stage) {
                running.cancel();
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        Act::AddFiles => app.add_quick_files(task),
        #[cfg(not(target_arch = "wasm32"))]
        Act::ChooseFolder => app.choose_quick_folder(),
        #[cfg(target_arch = "wasm32")]
        Act::AddFiles | Act::ChooseFolder => {}
        Act::Reveal(path) => {
            #[cfg(not(target_arch = "wasm32"))]
            if let Err(e) = crate::menus::tab_context::reveal(&path) {
                app.notify(e);
            }
            #[cfg(target_arch = "wasm32")]
            let _ = path;
        }
        Act::OpenPdf(path) => app.launch_bailancraft(vec!["--new-window".to_string(), path.to_string_lossy().into_owned()]),
        Act::AskNextTime => {
            app.quick_prefs.set_skip(task, false);
            app.quick_sheet = None;
        }
    }
}

fn file_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

fn heading(ui: &mut egui::Ui, t: &Tokens, text: &str) -> egui::Response {
    let label = ui.label(egui::RichText::new(text).font(theme::medium(12.5)).color(t.text_muted));
    ui.add_space(2.0);
    label
}

/// The job's settings, its name and folder, and Start.
fn settings(ui: &mut egui::Ui, t: &Tokens, sheet: &mut Sheet, prefs: &mut quick_jobs::QuickPrefs) -> Option<Act> {
    let mut act = None;
    let task = sheet.task;
    match task {
        QuickTask::Combine | QuickTask::ImagesToPdf => {
            heading(ui, t, tl!("Order of the files"));
            let mut moved: Option<(usize, usize)> = None;
            let mut removed: Option<usize> = None;
            let count = sheet.files.len();
            egui::ScrollArea::vertical().max_height(190.0).auto_shrink([false, true]).show(ui, |ui| {
                for (i, file) in sheet.files.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(format!("{}.", i + 1)).color(t.text_muted));
                        crate::widgets::label_ltr_truncated(ui, file_name(file), theme::regular(13.0), t.text)
                            .on_hover_text(file.display().to_string());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let remove = crate::i18n::fmt(tl!("Remove {name}"), &[("name", &file_name(file))]);
                            if crate::widgets::icons::button(ui, "trash-2", 26.0, false, &remove).clicked() {
                                removed = Some(i);
                            }
                            if ui
                                .add_enabled_ui(i + 1 < count, |ui| crate::widgets::icons::button(ui, "chevron-down", 26.0, false, tl!("Move down")))
                                .inner
                                .clicked()
                            {
                                moved = Some((i, i + 1));
                            }
                            if ui
                                .add_enabled_ui(i > 0, |ui| crate::widgets::icons::button(ui, "chevron-up", 26.0, false, tl!("Move up")))
                                .inner
                                .clicked()
                            {
                                moved = Some((i, i - 1));
                            }
                        });
                    });
                }
            });
            if let Some((from, to)) = moved {
                sheet.files.swap(from, to);
                sheet.files_changed();
            }
            if let Some(i) = removed {
                sheet.files.remove(i);
                sheet.files_changed();
            }
            if crate::widgets::ghost_button(ui, "plus", tl!("Add files")).clicked() {
                act = Some(Act::AddFiles);
            }
        }
        QuickTask::Split => page_settings(ui, t, sheet, prefs),
        QuickTask::PdfToImages => {
            heading(ui, t, tl!("Format"));
            ui.horizontal(|ui| {
                crate::widgets::radio_value(ui, &mut prefs.picture, Picture::Png, "PNG");
                crate::widgets::radio_value(ui, &mut prefs.picture, Picture::Jpeg, "JPEG");
            });
            ui.add_space(6.0);
            heading(ui, t, tl!("Resolution"));
            ui.horizontal(|ui| {
                crate::widgets::radio_value(ui, &mut prefs.dpi, 150, tl!("150 dpi (screen)"));
                crate::widgets::radio_value(ui, &mut prefs.dpi, 300, tl!("300 dpi (print)"));
            });
        }
        QuickTask::Ocr => {
            heading(ui, t, tl!("Language"));
            ui.horizontal(|ui| {
                for (code, name) in pdfcraft_engine::ocr::LANGUAGES {
                    crate::widgets::radio_value(ui, &mut prefs.ocr_language, code.to_string(), *name);
                }
            });
        }
        QuickTask::Compress => {
            heading(ui, t, tl!("How small"));
            ui.horizontal(|ui| {
                let width = ((ui.available_width() - 2.0 * 8.0) / 3.0).max(100.0);
                ui.spacing_mut().item_spacing.x = 8.0;
                for (level, title, detail) in [
                    (Level::Smallest, tl!("Smallest"), tl!("For e-mail")),
                    (Level::Balanced, tl!("Balanced"), tl!("For everyday use")),
                    (Level::Best, tl!("High quality"), tl!("For printing")),
                ] {
                    let (rect, resp) = ui.allocate_exact_size(vec2(width, 52.0), Sense::click());
                    let on = prefs.level == level;
                    let stroke = if on { Stroke::new(2.0, t.accent) } else { Stroke::new(1.0, t.border) };
                    let fill = if resp.hovered() { t.hover } else { t.card };
                    ui.painter().rect(rect, CornerRadius::same(8), fill, stroke, egui::StrokeKind::Inside);
                    ui.painter().text(rect.left_top() + vec2(10.0, 9.0), egui::Align2::LEFT_TOP, title, theme::medium(13.0), t.text);
                    ui.painter().text(rect.left_top() + vec2(10.0, 29.0), egui::Align2::LEFT_TOP, detail, theme::regular(11.5), t.text_muted);
                    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, title));
                    if theme::hand(resp).clicked() {
                        prefs.level = level;
                    }
                }
            });
        }
        _ => {}
    }
    ui.add_space(10.0);
    let label = heading(ui, t, if makes_folder(task, prefs) { tl!("New folder name") } else { tl!("Save as") });
    if ui.add(egui::TextEdit::singleline(&mut sheet.name).desired_width(f32::INFINITY)).labelled_by(label.id).changed() {
        sheet.name_typed = true;
        sheet.problem = None;
    }
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(tl!("Save in")).color(t.text_muted));
        crate::widgets::label_ltr_truncated(ui, sheet.folder.display().to_string(), theme::regular(12.5), t.text)
            .on_hover_text(sheet.folder.display().to_string());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if crate::widgets::ghost_button(ui, "folder-open", tl!("Change folder")).clicked() {
                act = Some(Act::ChooseFolder);
            }
        });
    });
    ui.label(egui::RichText::new(tl!("The original files are not changed.")).font(theme::regular(12.0)).color(t.text_muted));
    if prefs.may_skip(task) {
        ui.add_space(4.0);
        ui.add(crate::widgets::checkbox(&mut sheet.remember, tl!("Use these settings next time without asking")));
    }
    if let Some(problem) = &sheet.problem {
        ui.add_space(4.0);
        ui.label(egui::RichText::new(problem).color(ui.visuals().error_fg_color));
    }
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        if crate::widgets::pill_button(ui, tl!("Back"), false).clicked() {
            act = Some(Act::Back);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let start = match task {
                QuickTask::Combine => crate::i18n::fmt(tl!("Combine {n} files"), &[("n", &sheet.files.len().to_string())]),
                QuickTask::ImagesToPdf => tl!("Make the PDF").to_string(),
                QuickTask::Split => match prefs.page_action {
                    PageAction::Extract => tl!("Extract pages"),
                    PageAction::Reorder => tl!("Reorder"),
                    PageAction::Delete => tl!("Delete pages"),
                    PageAction::Split => tl!("Split"),
                }
                .to_string(),
                QuickTask::PdfToImages => tl!("Save the images").to_string(),
                QuickTask::Ocr => tl!("Recognize text").to_string(),
                QuickTask::Compress => tl!("Reduce").to_string(),
                _ => tl!("Start").to_string(),
            };
            if crate::widgets::pill_button(ui, &start, true).clicked() {
                act = Some(Act::Start);
            }
            if crate::widgets::pill_button(ui, tl!("Fine-tune in BailanCraft"), false).clicked() {
                act = Some(Act::FineTune);
            }
        });
    });
    act
}

/// The split/reorder job's settings: extract, reorder, delete or split, the pages, the options,
/// and what will be saved.
fn page_settings(ui: &mut egui::Ui, t: &Tokens, sheet: &mut Sheet, prefs: &mut quick_jobs::QuickPrefs) {
    let indent = 26.0;
    let pages_field = |ui: &mut egui::Ui, label: &str, text: &mut String, problem: &mut Option<String>| {
        ui.horizontal(|ui| {
            ui.add_space(indent);
            let label = ui.label(label);
            if ui.add(egui::TextEdit::singleline(text).desired_width(260.0)).labelled_by(label.id).changed() {
                *problem = None;
            }
        });
    };
    heading(ui, t, tl!("What to do"));
    crate::widgets::radio_value(ui, &mut prefs.page_action, PageAction::Extract, tl!("Extract pages to a new file"));
    if prefs.page_action == PageAction::Extract {
        pages_field(ui, tl!("Pages"), &mut sheet.extract_pages, &mut sheet.problem);
    }
    crate::widgets::radio_value(ui, &mut prefs.page_action, PageAction::Reorder, tl!("Put the pages in a new order"));
    if prefs.page_action == PageAction::Reorder {
        pages_field(ui, tl!("Order"), &mut sheet.reorder_pages, &mut sheet.problem);
    }
    crate::widgets::radio_value(ui, &mut prefs.page_action, PageAction::Delete, tl!("Delete pages"));
    if prefs.page_action == PageAction::Delete {
        pages_field(ui, tl!("Pages"), &mut sheet.delete_pages, &mut sheet.problem);
    }
    crate::widgets::radio_value(ui, &mut prefs.page_action, PageAction::Split, tl!("Split into several files"));
    if prefs.page_action == PageAction::Split {
        ui.indent("split-how", |ui| {
            crate::widgets::radio_value(ui, &mut prefs.split, SplitMode::EveryPage, tl!("One page per file"));
            ui.horizontal(|ui| {
                let every = crate::widgets::radio_value(ui, &mut prefs.split, SplitMode::Every, tl!("Files of"));
                let drag = ui.add(egui::DragValue::new(&mut prefs.split_every).range(1..=9_999)).labelled_by(every.id);
                if drag.changed() {
                    prefs.split = SplitMode::Every;
                }
                ui.label(tl!("pages"));
            });
            crate::widgets::radio_value(ui, &mut prefs.split, SplitMode::Bookmarks, tl!("Each top-level bookmark"));
        });
        return;
    }
    ui.label(egui::RichText::new(tl!("For example: 1, 3-5, 6-   ·   odd, even, last, reverse")).font(theme::regular(12.0)).color(t.text_muted));
    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        ui.add(crate::widgets::checkbox(&mut prefs.keep_bookmarks, tl!("Keep bookmarks")));
        if prefs.page_action == PageAction::Extract {
            ui.add(crate::widgets::checkbox(&mut prefs.save_rest, tl!("Also save the other pages as a PDF")));
            ui.add(crate::widgets::checkbox(&mut prefs.one_file_each, tl!("Save each page as a file of its own")));
        }
        if !makes_folder(QuickTask::Split, prefs) {
            ui.add(crate::widgets::checkbox(&mut prefs.open_result, tl!("Open the new PDF in BailanCraft")));
        }
    });
    if !sheet.name_typed {
        sheet.name = page_name(sheet, prefs);
    }
    ui.add_space(6.0);
    let preview = page_preview(sheet, prefs);
    egui::Frame::new().fill(t.hover).corner_radius(CornerRadius::same(8)).inner_margin(egui::Margin::symmetric(10, 8)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        match preview {
            Ok(lines) => {
                for (i, line) in lines.iter().enumerate() {
                    let text = if i == 0 { crate::i18n::fmt(tl!("You'll get: {what}"), &[("what", line)]) } else { line.clone() };
                    ui.label(egui::RichText::new(text).font(theme::regular(12.5)).color(t.text));
                }
            }
            Err(problem) => {
                ui.label(egui::RichText::new(problem).font(theme::regular(12.5)).color(ui.visuals().error_fg_color));
            }
        }
    });
}

/// What the job saved, and where to go next.
fn result(ui: &mut egui::Ui, t: &Tokens, skipped: bool, outcome: &Outcome) -> Option<Act> {
    let mut act = None;
    let (title, detail, place, pdf): (String, String, Option<PathBuf>, Option<PathBuf>) = match outcome {
        Outcome::Saved { path, before, after } => {
            let (b, a) = (crate::panels::human_size(*before as usize), crate::panels::human_size(*after as usize));
            let size = if after < before && *before > 0 {
                let pct = 100.0 * (1.0 - *after as f64 / *before as f64);
                crate::i18n::fmt(tl!("{before} → {after} ({pct}% smaller)"), &[("before", &b), ("after", &a), ("pct", &format!("{pct:.0}"))])
            } else {
                a
            };
            (tl!("Saved").to_string(), format!("{} · {size}", file_name(path)), Some(path.clone()), Some(path.clone()))
        }
        Outcome::Folder { path, count } => {
            let files = crate::i18n::fmt(tl!("{n} files"), &[("n", &count.to_string())]);
            (tl!("Saved").to_string(), format!("{} · {files}", file_name(path)), Some(path.clone()), None)
        }
        Outcome::Pages { path, pages, folder, rest } => {
            let what = if *folder { tl!("{n} files") } else { tl!("{n} pages") };
            let mut detail = format!("{} · {}", file_name(path), crate::i18n::fmt(what, &[("n", &pages.to_string())]));
            if let Some((other, n)) = rest {
                let pages = crate::i18n::fmt(tl!("{n} pages"), &[("n", &n.to_string())]);
                detail.push_str(&format!("\n{} · {pages}", file_name(other)));
            }
            (tl!("Saved").to_string(), detail, Some(path.clone()), (!*folder).then(|| path.clone()))
        }
        Outcome::AlreadySmall { size } => (
            tl!("Nothing to reduce").to_string(),
            crate::i18n::fmt(
                tl!("This file is already as small as it can be made ({size}). No copy was saved."),
                &[("size", &crate::panels::human_size(*size as usize))],
            ),
            None,
            None,
        ),
        Outcome::NoText => (tl!("No text found").to_string(), tl!("No words were recognized, so no copy was saved.").to_string(), None, None),
        Outcome::AlreadyText => {
            (tl!("Already has text").to_string(), tl!("Every page of this PDF already has text, so no copy was saved.").to_string(), None, None)
        }
    };
    ui.vertical_centered(|ui| {
        let saved = place.is_some();
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(44.0), Sense::hover());
        let colour = if saved { DONE_GREEN } else { t.text_muted };
        ui.painter().circle_filled(rect.center(), 22.0, colour.gamma_multiply(0.18));
        crate::widgets::icons::paint(ui, rect, if saved { "check" } else { "x" }, 24.0, colour);
        ui.add_space(6.0);
        ui.label(egui::RichText::new(title).font(theme::semibold(15.0)).color(t.text));
        ui.label(egui::RichText::new(detail).font(theme::regular(12.5)).color(t.text_muted));
        if saved {
            ui.label(egui::RichText::new(tl!("The original files are not changed.")).font(theme::regular(12.0)).color(t.text_muted));
        }
    });
    ui.add_space(14.0);
    ui.horizontal(|ui| {
        if skipped && crate::widgets::pill_button(ui, tl!("Ask for settings next time"), false).clicked() {
            act = Some(Act::AskNextTime);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if crate::widgets::pill_button(ui, tl!("Do another job"), true).clicked() {
                act = Some(Act::Back);
            }
            if let Some(pdf) = pdf
                && crate::widgets::pill_button(ui, tl!("Open in BailanCraft"), false).clicked()
            {
                act = Some(Act::OpenPdf(pdf));
            }
            if let Some(place) = place
                && crate::widgets::pill_button(ui, tl!("Open folder"), false).clicked()
            {
                act = Some(Act::Reveal(place));
            }
        });
    });
    act
}

/// The "finishes here" badge, a lightning bolt in a green dot, at `centre`.
pub(crate) fn paint_badge(painter: &egui::Painter, centre: egui::Pos2) {
    painter.circle_filled(centre, 9.0, DONE_GREEN);
    let p = |x: f32, y: f32| centre + vec2(x, y);
    // Two triangles overlapping in the middle: the tessellator fills convex shapes only.
    painter.add(egui::Shape::convex_polygon(vec![p(2.0, -6.5), p(-4.0, 1.2), p(1.2, 1.2)], Color32::WHITE, Stroke::NONE));
    painter.add(egui::Shape::convex_polygon(vec![p(-1.2, -1.2), p(4.0, -1.2), p(-2.0, 6.5)], Color32::WHITE, Stroke::NONE));
}
