//! BailanCraft: the Quick Tools jobs that finish in the Quick Tools window itself (combine,
//! split, images to PDF, PDF to images, OCR, reduce file size). Each runs on a worker thread
//! with the engine alone, reports its progress, can be cancelled, and writes only new files:
//! a name already taken gets " (2)", " (3)", … and nothing is ever overwritten. The sources are
//! never changed.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

use super::quick_tools::QuickTask;

/// The most a job reads from one file.
const MAX_INPUT: u64 = 512 * 1024 * 1024;
/// How many names a job tries before giving up (" (2)" … " (9999)").
const MAX_NAMES: usize = 9_999;

/// How hard Reduce file size works.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Level {
    /// For e-mail: pictures to 96 ppi.
    Smallest,
    /// Reduce File Size's own settings: pictures to 150 ppi.
    #[default]
    Balanced,
    /// For printing: pictures to 225 ppi, better JPEG quality.
    Best,
}

/// How Split cuts the document.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SplitMode {
    #[default]
    EveryPage,
    /// Every [`QuickPrefs::split_every`] pages.
    Every,
    /// Before each top-level bookmark.
    Bookmarks,
}

/// The picture format of PDF to images.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Picture {
    #[default]
    Png,
    Jpeg,
}

/// The most pages a page list may name (a list like "1-, 1-, 1-" repeats them).
const MAX_LISTED: usize = 100_000;

/// What the split/reorder job does with the pages.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PageAction {
    /// Copy the pages listed into a new PDF (Split Pages From … To …).
    #[default]
    Extract,
    /// A new PDF with the pages in the order listed.
    Reorder,
    /// A new PDF without the pages listed.
    Delete,
    /// Cut the whole document into parts ([`SplitMode`]).
    Split,
}

/// Why a page list can't be used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PagesError {
    /// Nothing was typed.
    Empty,
    /// A part that is not a page, a range or a word the list knows.
    Unknown(String),
    /// A page the document doesn't have.
    OutOfRange(String),
    /// More than [`MAX_LISTED`] pages.
    TooMany,
    /// The words match no page ("even" in a one-page document).
    NoPages,
}

/// The pages (0-based, in the order given) a page list names in a document of `count` pages.
/// Parts are separated by commas or semicolons: a page ("3"), a range ("3-5", "5-3" backwards,
/// "6-" to the end, "-3" from the start, "5-last"), and the words odd, even, last, all and
/// reverse, in Thai too (คี่, คู่, สุดท้าย, ทั้งหมด, กลับด้าน). Thai digits count as digits.
/// "reverse" turns the whole list around (all the pages, when it is alone).
pub fn parse_pages(text: &str, count: usize) -> Result<Vec<usize>, PagesError> {
    let text: String = text
        .chars()
        .map(|c| match c {
            '๐'..='๙' => char::from_u32(u32::from(c) - u32::from('๐') + u32::from('0')).unwrap_or(c),
            '–' | '—' | '−' => '-',
            '，' | '、' => ',',
            _ => c,
        })
        .collect::<String>()
        .to_lowercase();
    let mut parts: Vec<&str> = Vec::new();
    for part in text.split([',', ';']).map(str::trim).filter(|p| !p.is_empty()) {
        // "1 3 5" lists three pages; "1 - 3" is still one range.
        if part.contains('-') {
            parts.push(part);
        } else {
            parts.extend(part.split_whitespace());
        }
    }
    if parts.is_empty() {
        return Err(PagesError::Empty);
    }
    let endpoint = |t: &str, part: &str| -> Result<usize, PagesError> {
        let t = t.trim();
        if matches!(t, "last" | "สุดท้าย" | "หน้าสุดท้าย") {
            return count.checked_sub(1).ok_or_else(|| PagesError::OutOfRange(part.into()));
        }
        match t.parse::<usize>() {
            Ok(n) if (1..=count).contains(&n) => Ok(n - 1),
            Ok(_) => Err(PagesError::OutOfRange(part.into())),
            Err(_) => Err(PagesError::Unknown(part.into())),
        }
    };
    let mut pages: Vec<usize> = Vec::new();
    let mut reverse = false;
    for part in parts {
        match part {
            "reverse" | "กลับด้าน" | "กลับหน้า" | "ย้อนกลับ" | "กลับลำดับ" => {
                reverse = true
            }
            "all" | "ทั้งหมด" | "ทุกหน้า" => pages.extend(0..count),
            "odd" | "คี่" | "หน้าคี่" => pages.extend((0..count).step_by(2)),
            "even" | "คู่" | "หน้าคู่" => pages.extend((1..count).step_by(2)),
            _ => match part.split_once('-') {
                Some((from, to)) => {
                    let from = if from.trim().is_empty() { 0 } else { endpoint(from, part)? };
                    let to = if to.trim().is_empty() {
                        count.checked_sub(1).ok_or_else(|| PagesError::OutOfRange(part.into()))?
                    } else {
                        endpoint(to, part)?
                    };
                    if to.abs_diff(from) >= MAX_LISTED {
                        return Err(PagesError::TooMany);
                    }
                    if from <= to {
                        pages.extend(from..=to);
                    } else {
                        pages.extend((to..=from).rev());
                    }
                }
                None => pages.push(endpoint(part, part)?),
            },
        }
        if pages.len() > MAX_LISTED {
            return Err(PagesError::TooMany);
        }
    }
    if reverse {
        if pages.is_empty() {
            pages.extend(0..count);
        }
        pages.reverse();
    }
    if pages.is_empty() {
        return Err(PagesError::NoPages);
    }
    Ok(pages)
}

/// The page count of the PDF at `path`, if it can be read.
pub fn count_pages(path: &Path) -> Option<usize> {
    let bytes = Arc::new(read_capped(path).ok()?);
    pdfcraft_engine::Session::new().page_count_of(&file_name(path), &bytes).ok()
}

/// The pages of a `count`-page document that `listed` leaves out, in order.
pub fn other_pages(listed: &[usize], count: usize) -> Vec<usize> {
    let listed: std::collections::HashSet<usize> = listed.iter().copied().collect();
    (0..count).filter(|p| !listed.contains(p)).collect()
}

/// The settings the jobs use, kept between runs (quick-tools.ron).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct QuickPrefs {
    pub level: Level,
    pub split: SplitMode,
    pub split_every: u32,
    /// Extract, reorder, delete or split (the split/reorder job).
    pub page_action: PageAction,
    /// Bookmarks of the pages taken come along.
    pub keep_bookmarks: bool,
    /// Extract also saves the pages not taken, as a second PDF.
    pub save_rest: bool,
    /// Extract saves each page taken as a PDF of its own, in a new folder.
    pub one_file_each: bool,
    /// The PDF made opens in BailanCraft when the job is done.
    pub open_result: bool,
    pub picture: Picture,
    pub dpi: u32,
    /// OCR language, a code from `pdfcraft_engine::ocr::LANGUAGES`.
    pub ocr_language: String,
    /// The jobs that start without asking for their settings ("Use these settings next time").
    pub skip_settings: Vec<String>,
}

impl Default for QuickPrefs {
    fn default() -> Self {
        QuickPrefs {
            level: Level::Balanced,
            split: SplitMode::EveryPage,
            split_every: 2,
            page_action: PageAction::Extract,
            keep_bookmarks: true,
            save_rest: false,
            one_file_each: false,
            open_result: true,
            picture: Picture::Png,
            dpi: 150,
            ocr_language: "th".into(),
            skip_settings: Vec::new(),
        }
    }
}

impl QuickPrefs {
    /// Whether `task` starts without asking for its settings.
    pub fn skips(&self, task: QuickTask) -> bool {
        self.may_skip(task) && self.skip_settings.iter().any(|id| id == task.id())
    }

    /// Whether `task` may start without asking, as set up now: extract, reorder and delete need
    /// the pages typed each time.
    pub fn may_skip(&self, task: QuickTask) -> bool {
        let needs_pages = task == QuickTask::Split && self.page_action != PageAction::Split;
        !needs_pages && task.may_skip_settings()
    }

    pub fn set_skip(&mut self, task: QuickTask, skip: bool) {
        self.skip_settings.retain(|id| id != task.id());
        if skip && task.may_skip_settings() {
            self.skip_settings.push(task.id().into());
        }
    }

    /// Values from an older or hand-edited file, brought back into range.
    pub fn sanitized(mut self) -> Self {
        self.split_every = self.split_every.clamp(1, 9_999);
        if !matches!(self.dpi, 72..=600) {
            self.dpi = 150;
        }
        if !pdfcraft_engine::ocr::LANGUAGES.iter().any(|(code, _)| *code == self.ocr_language) {
            self.ocr_language = "th".into();
        }
        self.skip_settings.retain(|id| QuickTask::parse(id).is_some_and(QuickTask::may_skip_settings));
        self
    }
}

/// One run of a job: what it reads, where it writes, and how.
#[derive(Clone, Debug, PartialEq)]
pub struct Job {
    pub task: QuickTask,
    pub files: Vec<PathBuf>,
    /// The folder the result goes in.
    pub folder: PathBuf,
    /// The result's name: a file name (with ".pdf") or, for split and PDF to images, the
    /// name of the new folder.
    pub name: String,
    /// Extract, reorder and delete: the pages listed (0-based, in order).
    pub pages: Vec<usize>,
    /// Extract with "save the other pages": that PDF's name.
    pub rest_name: String,
    pub prefs: QuickPrefs,
}

/// What a finished job left.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// A new PDF; `before` is the source's size (all the sources' for combine).
    Saved { path: PathBuf, before: u64, after: u64 },
    /// A new folder holding `count` files.
    Folder { path: PathBuf, count: usize },
    /// Extract, reorder or delete: a new PDF of `pages` pages (or, when `folder`, a new folder of
    /// `pages` one-page PDFs), and the other pages' PDF when asked for.
    Pages { path: PathBuf, pages: usize, folder: bool, rest: Option<(PathBuf, usize)> },
    /// Reduce file size found nothing to make smaller: nothing was saved.
    AlreadySmall { size: u64 },
    /// OCR found no words to add: nothing was saved.
    NoText,
    /// Every page already has text, so OCR read none of them: nothing was saved.
    AlreadyText,
}

/// Why a job stopped without an [`Outcome`].
#[derive(Clone, Debug, PartialEq)]
pub enum Failure {
    Cancelled,
    Error(String),
}

impl<E: std::fmt::Display> From<E> for Failure {
    fn from(e: E) -> Self {
        Failure::Error(e.to_string())
    }
}

/// Steps done, steps in all, and the result once there is one.
type Shared = Arc<Mutex<(usize, usize, Option<Result<Outcome, Failure>>)>>;

/// A job running on its worker thread.
pub struct Running {
    state: Shared,
    cancel: Arc<AtomicBool>,
}

impl Running {
    /// Start `job` on a thread of its own.
    pub fn start(job: Job) -> Running {
        let state: Shared = Arc::new(Mutex::new((0, 0, None)));
        let cancel = Arc::new(AtomicBool::new(false));
        let (st, stop, work) = (state.clone(), cancel.clone(), job);
        let spawned = std::thread::Builder::new().name("bailancraft-quick-job".into()).spawn(move || {
            let progress = |done: usize, total: usize| {
                if let Ok(mut s) = st.lock() {
                    s.0 = done;
                    s.1 = total;
                }
            };
            let result = run(&work, &progress, &stop);
            if let Ok(mut s) = st.lock() {
                s.2 = Some(result);
            }
        });
        if let Err(e) = spawned
            && let Ok(mut s) = state.lock()
        {
            s.2 = Some(Err(Failure::Error(e.to_string())));
        }
        Running { state, cancel }
    }

    /// Steps done and steps in all (0 of 0 until the job knows).
    pub fn progress(&self) -> (usize, usize) {
        self.state.lock().map(|s| (s.0, s.1)).unwrap_or((0, 0))
    }

    /// The result, once the job has finished.
    pub fn finished(&self) -> Option<Result<Outcome, Failure>> {
        self.state.lock().ok().and_then(|mut s| s.2.take())
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// Run `job` here, reporting progress as (done, total). Checks `cancel` between steps.
pub fn run(job: &Job, progress: &dyn Fn(usize, usize), cancel: &AtomicBool) -> Result<Outcome, Failure> {
    let stopped = || cancel.load(Ordering::Relaxed);
    let first = job.files.first().ok_or_else(|| Failure::Error("no file was given".into()))?;
    match job.task {
        QuickTask::Combine | QuickTask::ImagesToPdf => {
            let session = pdfcraft_engine::Session::new();
            let total = job.files.len() + 1;
            let mut sources: Vec<pdfcraft_engine::CombineSource> = Vec::with_capacity(job.files.len());
            let mut before = 0u64;
            for (i, path) in job.files.iter().enumerate() {
                progress(i, total);
                if stopped() {
                    return Err(Failure::Cancelled);
                }
                let bytes = Arc::new(read_capped(path)?);
                before = before.saturating_add(bytes.len() as u64);
                // Images (and text files) are made into PDFs first, as in the Combine files tab.
                let pdf = session.as_pdf(&file_name(path), &bytes).map_err(|e| named(path, e))?;
                sources.push((file_stem(path), pdf, None));
            }
            progress(job.files.len(), total);
            if stopped() {
                return Err(Failure::Cancelled);
            }
            let combined = session.combine_unlocked_reporting(&sources, &[], pdfcraft_engine::FieldConflicts::Rename)?;
            let path = write_new(&job.folder, &job.name, &combined.bytes)?;
            progress(total, total);
            Ok(Outcome::Saved { path, before, after: combined.bytes.len() as u64 })
        }
        QuickTask::Split if job.prefs.page_action != PageAction::Split => page_job(job, first, progress, &stopped),
        QuickTask::Split => {
            let (session, id) = open(first)?;
            let by = match job.prefs.split {
                SplitMode::EveryPage => pdfcraft_engine::SplitBy::PageCount(1),
                SplitMode::Every => pdfcraft_engine::SplitBy::PageCount(job.prefs.split_every.max(1) as usize),
                SplitMode::Bookmarks => {
                    let marks = session.bookmark_splits(id);
                    if marks.is_empty() {
                        return Err(Failure::Error("the PDF has no top-level bookmarks".into()));
                    }
                    pdfcraft_engine::SplitBy::Before(marks.iter().map(|m| m.0).collect())
                }
            };
            if stopped() {
                return Err(Failure::Cancelled);
            }
            let parts = session.split(id, &by)?;
            let folder = new_folder(&job.folder, &job.name)?;
            let stem = file_stem(first);
            let mut written = 0;
            for (i, (_, _, bytes)) in parts.iter().enumerate() {
                progress(i, parts.len());
                if stopped() {
                    remove_new_folder(&folder);
                    return Err(Failure::Cancelled);
                }
                if let Err(e) = write_new(&folder, &format!("{stem}-part{}.pdf", i + 1), bytes) {
                    remove_new_folder(&folder);
                    return Err(e);
                }
                written += 1;
            }
            progress(parts.len(), parts.len());
            Ok(Outcome::Folder { path: folder, count: written })
        }
        QuickTask::PdfToImages => {
            let (session, id) = open(first)?;
            let source =
                session.get(id).map(pdfcraft_engine::Document::export_source).ok_or_else(|| Failure::Error("the PDF could not be read".into()))?;
            let pages: Vec<usize> = (0..source.pages).collect();
            drop(session);
            let format = match job.prefs.picture {
                Picture::Png => pdfcraft_engine::export::ImageFormat::Png,
                Picture::Jpeg => pdfcraft_engine::export::ImageFormat::Jpeg { quality: 90 },
            };
            let folder = new_folder(&job.folder, &job.name)?;
            let stem = file_stem(first);
            let mut exporter = pdfcraft_engine::export::Exporter::from_source(source);
            let mut written = 0;
            progress(0, pages.len());
            let result = exporter.images(&pages, f64::from(job.prefs.dpi), format, |page, image| {
                if stopped() {
                    return Err(CANCELLED.into());
                }
                write_new(&folder, &format!("{stem}_page_{}.{}", page + 1, format.extension()), &image).map_err(|e| match e {
                    Failure::Error(e) => e,
                    Failure::Cancelled => CANCELLED.into(),
                })?;
                written += 1;
                progress(written, pages.len());
                Ok(())
            });
            match result {
                Ok(()) => Ok(Outcome::Folder { path: folder, count: written }),
                Err(e) => {
                    remove_new_folder(&folder);
                    Err(if e == CANCELLED || stopped() { Failure::Cancelled } else { Failure::Error(e) })
                }
            }
        }
        QuickTask::Ocr => {
            use pdfcraft_engine::ocr;
            let bytes = Arc::new(read_capped(first)?);
            let before = bytes.len() as u64;
            let settings = ocr::OcrSettings { language: job.prefs.ocr_language.clone(), ..Default::default() };
            let recognizers = ocr::recognizers(&settings).map_err(Failure::Error)?;
            let result = ocr::recognize_file(&file_name(first), bytes, None, settings, &recognizers, |done, total| {
                progress(done, total);
                !stopped()
            })
            .map_err(Failure::Error)?;
            if stopped() {
                return Err(Failure::Cancelled);
            }
            if result.words() == 0 {
                let all_had_text = !result.pages.is_empty() && result.pages.iter().all(|p| p.skipped.is_some());
                return Ok(if all_had_text { Outcome::AlreadyText } else { Outcome::NoText });
            }
            let path = write_new(&job.folder, &job.name, &result.bytes)?;
            Ok(Outcome::Saved { path, before, after: result.bytes.len() as u64 })
        }
        QuickTask::Compress => {
            use pdfcraft_engine::optimize::{Compression, ImageSettings, MonoSettings, Settings};
            let (session, id) = open(first)?;
            let before = session.get(id).map_or(0, |d| d.bytes.len() as u64);
            let images = match job.prefs.level {
                Level::Smallest => ImageSettings { downsample: true, target_ppi: 96.0, above_ppi: 144.0, compression: Compression::Jpeg(60) },
                Level::Balanced => ImageSettings::REDUCE,
                Level::Best => ImageSettings { downsample: true, target_ppi: 225.0, above_ppi: 300.0, compression: Compression::Jpeg(80) },
            };
            let settings = Settings { color: images, gray: images, mono: MonoSettings::REDUCE, ..Default::default() };
            progress(0, 1);
            if stopped() {
                return Err(Failure::Cancelled);
            }
            let (bytes, _) = session.optimized_bytes(id, &settings, &[])?;
            if stopped() {
                return Err(Failure::Cancelled);
            }
            // A copy that isn't smaller is not saved, as in Reduce File Size (#490).
            if bytes.len() as u64 >= before {
                return Ok(Outcome::AlreadySmall { size: before });
            }
            let path = write_new(&job.folder, &job.name, &bytes)?;
            progress(1, 1);
            Ok(Outcome::Saved { path, before, after: bytes.len() as u64 })
        }
        other => Err(Failure::Error(format!("{} opens in BailanCraft", other.id()))),
    }
}

const CANCELLED: &str = "\u{0}cancelled";

/// Extract, reorder or delete pages of `first` into new PDFs.
fn page_job(job: &Job, first: &Path, progress: &dyn Fn(usize, usize), stopped: &dyn Fn() -> bool) -> Result<Outcome, Failure> {
    if stopped() {
        return Err(Failure::Cancelled);
    }
    let bytes = Arc::new(read_capped(first)?);
    let mut session = pdfcraft_engine::Session::new();
    let count = session.page_count_of(&file_name(first), &bytes).map_err(|e| named(first, e))?;
    let id = session.open(file_name(first), None, bytes, None).map_err(|e| named(first, e))?;
    if let Some(bad) = job.pages.iter().find(|p| **p >= count) {
        return Err(named(first, format!("there is no page {} (the file has {count})", bad + 1)));
    }
    let take = match job.prefs.page_action {
        PageAction::Delete => other_pages(&job.pages, count),
        _ => job.pages.clone(),
    };
    if take.is_empty() {
        return Err(Failure::Error("no pages are left to save".into()));
    }
    let extract = |pages: &[usize]| {
        if job.prefs.keep_bookmarks { session.extract(id, pages) } else { session.extract_without_bookmarks(id, pages) }
    };
    let extracting = job.prefs.page_action == PageAction::Extract;
    let rest = if extracting && job.prefs.save_rest { other_pages(&job.pages, count) } else { Vec::new() };
    if extracting && job.prefs.one_file_each {
        let total = take.len() + usize::from(!rest.is_empty());
        let folder = new_folder(&job.folder, &job.name)?;
        let stem = file_stem(first);
        for (i, page) in take.iter().enumerate() {
            progress(i, total);
            let written = if stopped() {
                Err(Failure::Cancelled)
            } else {
                extract(&[*page]).map_err(Failure::from).and_then(|b| write_new(&folder, &format!("{stem}_page_{}.pdf", page + 1), &b))
            };
            if let Err(e) = written {
                remove_new_folder(&folder);
                return Err(e);
            }
        }
        let rest = save_rest(job, &rest, extract, stopped).inspect_err(|_| remove_new_folder(&folder))?;
        progress(total, total);
        return Ok(Outcome::Pages { path: folder, pages: take.len(), folder: true, rest });
    }
    progress(0, 2);
    if stopped() {
        return Err(Failure::Cancelled);
    }
    let made = extract(&take)?;
    if stopped() {
        return Err(Failure::Cancelled);
    }
    let path = write_new(&job.folder, &job.name, &made)?;
    progress(1, 2);
    let rest = save_rest(job, &rest, extract, stopped).inspect_err(|_| {
        let _ = std::fs::remove_file(&path);
    })?;
    progress(2, 2);
    Ok(Outcome::Pages { path, pages: take.len(), folder: false, rest })
}

/// The other pages' PDF, when there are any.
fn save_rest(
    job: &Job,
    rest: &[usize],
    extract: impl Fn(&[usize]) -> Result<Arc<Vec<u8>>, pdfcraft_engine::EditError>,
    stopped: &dyn Fn() -> bool,
) -> Result<Option<(PathBuf, usize)>, Failure> {
    if rest.is_empty() {
        return Ok(None);
    }
    if stopped() {
        return Err(Failure::Cancelled);
    }
    let bytes = extract(rest)?;
    Ok(Some((write_new(&job.folder, &job.rest_name, &bytes)?, rest.len())))
}

/// Open `path` in a session of its own.
fn open(path: &Path) -> Result<(pdfcraft_engine::Session, pdfcraft_engine::DocId), Failure> {
    let bytes = Arc::new(read_capped(path)?);
    let mut session = pdfcraft_engine::Session::new();
    let id = session.open(file_name(path), None, bytes, None).map_err(|e| named(path, e))?;
    Ok((session, id))
}

fn named(path: &Path, e: impl std::fmt::Display) -> Failure {
    Failure::Error(format!("{}: {e}", file_name(path)))
}

fn read_capped(path: &Path) -> Result<Vec<u8>, Failure> {
    let mut bytes = Vec::new();
    std::fs::File::open(path).and_then(|f| f.take(MAX_INPUT + 1).read_to_end(&mut bytes)).map_err(|e| named(path, e))?;
    if bytes.len() as u64 > MAX_INPUT {
        return Err(named(path, "the file is larger than 512 MB"));
    }
    Ok(bytes)
}

fn file_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

pub(crate) fn file_stem(path: &Path) -> String {
    path.file_stem().map(|n| n.to_string_lossy().into_owned()).filter(|s| !s.is_empty()).unwrap_or_else(|| "document".into())
}

/// `name`, then "stem (2).ext", "stem (3).ext", … until one is free.
fn candidates(name: &str) -> impl Iterator<Item = String> + '_ {
    let (stem, ext) = match name.rfind('.') {
        Some(at) if at > 0 => (&name[..at], &name[at..]),
        _ => (name, ""),
    };
    std::iter::once(name.to_string()).chain((2..=MAX_NAMES).map(move |n| format!("{stem} ({n}){ext}")))
}

/// Write `bytes` to a new file called `name` (or the next free variant) in `dir`.
fn write_new(dir: &Path, name: &str, bytes: &[u8]) -> Result<PathBuf, Failure> {
    for candidate in candidates(name) {
        let path = dir.join(&candidate);
        // create_new: a file that exists, even one made a moment ago by someone else, is never replaced.
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                if let Err(e) = file.write_all(bytes).and_then(|()| file.sync_all()) {
                    drop(file);
                    let _ = std::fs::remove_file(&path);
                    return Err(Failure::Error(format!("{candidate}: {e}")));
                }
                return Ok(path);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(Failure::Error(format!("{}: {e}", path.display()))),
        }
    }
    Err(Failure::Error(format!("{name}: every name up to ({MAX_NAMES}) is taken")))
}

/// Make a new folder called `name` (or the next free variant) in `dir`.
fn new_folder(dir: &Path, name: &str) -> Result<PathBuf, Failure> {
    for n in 1..=MAX_NAMES {
        let path = dir.join(if n == 1 { name.to_string() } else { format!("{name} ({n})") });
        match std::fs::create_dir(&path) {
            Ok(()) => return Ok(path),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(Failure::Error(format!("{}: {e}", path.display()))),
        }
    }
    Err(Failure::Error(format!("{name}: every name up to ({MAX_NAMES}) is taken")))
}

/// Take back a folder this job made, when it stops part way.
fn remove_new_folder(folder: &Path) {
    let _ = std::fs::remove_dir_all(folder);
}

/// Whether `name` can be a file or folder name: not empty, no path parts, nothing Windows refuses.
pub fn usable_name(name: &str) -> bool {
    let name = name.trim();
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.ends_with('.')
        && name.chars().all(|c| !c.is_control() && !matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
}

#[cfg(test)]
mod tests {
    use super::*;

    const THREE_PAGES: &[u8] = b"%PDF-1.7
1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj
2 0 obj << /Type /Pages /Kids [3 0 R 4 0 R 5 0 R] /Count 3 /MediaBox [0 0 200 300] >> endobj
3 0 obj << /Type /Page /Parent 2 0 R >> endobj
4 0 obj << /Type /Page /Parent 2 0 R >> endobj
5 0 obj << /Type /Page /Parent 2 0 R >> endobj
trailer << /Root 1 0 R >>
%%EOF";

    fn dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("bailancraft-quick-jobs-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn job(task: QuickTask, files: Vec<PathBuf>, folder: &Path, name: &str) -> Job {
        Job {
            task,
            files,
            folder: folder.to_path_buf(),
            name: name.into(),
            pages: Vec::new(),
            rest_name: String::new(),
            prefs: QuickPrefs::default(),
        }
    }

    fn quiet(job: &Job) -> Result<Outcome, Failure> {
        run(job, &|_, _| {}, &AtomicBool::new(false))
    }

    fn pages(path: &Path) -> usize {
        let mut s = pdfcraft_engine::Session::new();
        let id = s.open("x.pdf", None, Arc::new(std::fs::read(path).unwrap()), None).unwrap();
        s.get(id).unwrap().export_source().pages
    }

    #[test]
    fn combine_writes_a_new_file_and_never_replaces_one() {
        let d = dir("combine");
        let (a, b) = (d.join("a.pdf"), d.join("b.pdf"));
        std::fs::write(&a, THREE_PAGES).unwrap();
        std::fs::write(&b, THREE_PAGES).unwrap();
        // The name is taken: the result goes beside it.
        std::fs::write(d.join("a (combined).pdf"), b"keep me").unwrap();
        let Ok(Outcome::Saved { path, before, after }) = quiet(&job(QuickTask::Combine, vec![a.clone(), b], &d, "a (combined).pdf")) else {
            panic!("combine failed")
        };
        assert_eq!(path, d.join("a (combined) (2).pdf"));
        assert_eq!(std::fs::read(d.join("a (combined).pdf")).unwrap(), b"keep me");
        assert_eq!(pages(&path), 6);
        assert_eq!(before, 2 * THREE_PAGES.len() as u64);
        assert!(after > 0);
        assert_eq!(std::fs::read(&a).unwrap(), THREE_PAGES, "the source is left alone");
    }

    #[test]
    fn split_writes_its_parts_into_a_new_folder() {
        let d = dir("split");
        let a = d.join("report.pdf");
        std::fs::write(&a, THREE_PAGES).unwrap();
        std::fs::create_dir(d.join("report (split)")).unwrap();
        let mut j = job(QuickTask::Split, vec![a], &d, "report (split)");
        j.prefs.page_action = PageAction::Split;
        let Ok(Outcome::Folder { path, count }) = quiet(&j) else { panic!("split failed") };
        assert_eq!((path.clone(), count), (d.join("report (split) (2)"), 3));
        assert_eq!(pages(&path.join("report-part3.pdf")), 1);
        j.prefs.split = SplitMode::Every;
        let Ok(Outcome::Folder { count, .. }) = quiet(&j) else { panic!("split failed") };
        assert_eq!(count, 2);
        j.prefs.split = SplitMode::Bookmarks;
        assert!(matches!(quiet(&j), Err(Failure::Error(e)) if e.contains("bookmarks")));
    }

    #[test]
    fn pdf_to_images_draws_every_page() {
        let d = dir("images");
        let a = d.join("scan.pdf");
        std::fs::write(&a, THREE_PAGES).unwrap();
        let mut j = job(QuickTask::PdfToImages, vec![a], &d, "scan (images)");
        j.prefs.dpi = 72;
        let Ok(Outcome::Folder { path, count }) = quiet(&j) else { panic!("export failed") };
        assert_eq!(count, 3);
        assert!(std::fs::read(path.join("scan_page_2.png")).unwrap().starts_with(b"\x89PNG"));
    }

    #[test]
    fn a_cancelled_job_leaves_nothing_behind() {
        let d = dir("cancel");
        let a = d.join("report.pdf");
        std::fs::write(&a, THREE_PAGES).unwrap();
        for task in [QuickTask::Split, QuickTask::PdfToImages, QuickTask::Combine, QuickTask::Compress] {
            let mut j = job(task, vec![a.clone()], &d, "out");
            j.prefs.page_action = PageAction::Split;
            assert_eq!(run(&j, &|_, _| {}, &AtomicBool::new(true)), Err(Failure::Cancelled), "{}", task.id());
        }
        let left: Vec<_> = std::fs::read_dir(&d).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(left, ["report.pdf"]);
    }

    #[test]
    fn reduce_saves_nothing_when_it_cannot_help() {
        let d = dir("reduce");
        let a = d.join("small.pdf");
        std::fs::write(&a, THREE_PAGES).unwrap();
        // A few bytes of page tree: the rewrite isn't smaller.
        let out = quiet(&job(QuickTask::Compress, vec![a], &d, "small (compressed).pdf"));
        assert!(matches!(out, Ok(Outcome::AlreadySmall { .. }) | Ok(Outcome::Saved { .. })), "{out:?}");
        if let Ok(Outcome::AlreadySmall { size }) = out {
            assert_eq!(size, THREE_PAGES.len() as u64);
            assert!(!d.join("small (compressed).pdf").exists());
        }
    }

    #[test]
    fn a_broken_file_is_named_in_the_error() {
        let d = dir("broken");
        let a = d.join("broken.pdf");
        std::fs::write(&a, b"not a pdf").unwrap();
        let out = quiet(&job(QuickTask::Split, vec![a], &d, "x"));
        assert!(matches!(&out, Err(Failure::Error(e)) if e.starts_with("broken.pdf: ")), "{out:?}");
    }

    #[test]
    fn names_and_settings_are_checked() {
        assert!(usable_name("ใบแจ้งหนี้ (รวม).pdf"));
        for bad in ["", "  ", "a/b.pdf", "a\\b", "c:x", "what?.pdf", "..", "trailing."] {
            assert!(!usable_name(bad), "{bad:?}");
        }
        let names: Vec<String> = candidates("a.b.pdf").take(3).collect();
        assert_eq!(names, ["a.b.pdf", "a.b (2).pdf", "a.b (3).pdf"]);
        let prefs = QuickPrefs {
            split_every: 0,
            dpi: 5,
            ocr_language: "xx".into(),
            skip_settings: vec!["combine".into(), "ocr".into(), "nothing".into()],
            ..Default::default()
        }
        .sanitized();
        assert_eq!((prefs.split_every, prefs.dpi, prefs.ocr_language.as_str()), (1, 150, "th"));
        // Combine always shows its order; only jobs that may skip keep the choice.
        assert_eq!(prefs.skip_settings, ["ocr"]);
        assert!(prefs.skips(QuickTask::Ocr) && !prefs.skips(QuickTask::Combine));
    }

    /// Three pages 100, 200 and 300 points wide, so their order can be read back, and a
    /// bookmark to the second that the document opens showing.
    const MARKED: &[u8] = b"%PDF-1.7
1 0 obj << /Type /Catalog /Pages 2 0 R /Outlines 6 0 R /PageMode /UseOutlines >> endobj
2 0 obj << /Type /Pages /Kids [3 0 R 4 0 R 5 0 R] /Count 3 >> endobj
3 0 obj << /Type /Page /Parent 2 0 R /MediaBox [0 0 100 400] >> endobj
4 0 obj << /Type /Page /Parent 2 0 R /MediaBox [0 0 200 400] >> endobj
5 0 obj << /Type /Page /Parent 2 0 R /MediaBox [0 0 300 400] >> endobj
6 0 obj << /Type /Outlines /First 7 0 R /Last 7 0 R /Count 1 >> endobj
7 0 obj << /Title (Second) /Parent 6 0 R /Dest [4 0 R /Fit] >> endobj
trailer << /Root 1 0 R >>
%%EOF";

    /// The pages' widths, in order.
    fn widths(path: &Path) -> Vec<u32> {
        let mut s = pdfcraft_engine::Session::new();
        let id = s.open("x.pdf", None, Arc::new(std::fs::read(path).unwrap()), None).unwrap();
        s.get(id).unwrap().export_source().sizes.iter().map(|(w, _)| w.round() as u32).collect()
    }

    fn has_bookmarks(path: &Path) -> (bool, bool) {
        let doc = pdfcraft_cos::Document::open(Arc::new(std::fs::read(path).unwrap())).unwrap();
        let catalog = doc.get(doc.root().unwrap()).as_dict().cloned().unwrap();
        (catalog.get(b"Outlines").is_some(), catalog.get(b"PageMode").is_some())
    }

    fn pages_job(d: &Path, action: PageAction, pages: &[usize], name: &str) -> Job {
        let a = d.join("doc.pdf");
        std::fs::write(&a, MARKED).unwrap();
        let mut j = job(QuickTask::Split, vec![a], d, name);
        j.prefs.page_action = action;
        j.pages = pages.to_vec();
        j.rest_name = "doc (other pages).pdf".into();
        j
    }

    #[test]
    fn page_lists_read_like_people_write_them() {
        let p = |s: &str| parse_pages(s, 7);
        assert_eq!(p("1-3"), Ok(vec![0, 1, 2]));
        assert_eq!(p(" 1, 3-5 ; 7 "), Ok(vec![0, 2, 3, 4, 6]));
        assert_eq!(p("5-3"), Ok(vec![4, 3, 2]), "a range may go backwards");
        assert_eq!(p("6-"), Ok(vec![5, 6]));
        assert_eq!(p("-2"), Ok(vec![0, 1]));
        assert_eq!(p("5-last"), Ok(vec![4, 5, 6]));
        assert_eq!(p("1 3 5"), Ok(vec![0, 2, 4]));
        assert_eq!(p("odd"), Ok(vec![0, 2, 4, 6]));
        assert_eq!(p("EVEN"), Ok(vec![1, 3, 5]));
        assert_eq!(p("last"), Ok(vec![6]));
        assert_eq!(p("reverse"), Ok(vec![6, 5, 4, 3, 2, 1, 0]));
        assert_eq!(p("1-3, reverse"), Ok(vec![2, 1, 0]));
        assert_eq!(p("7, 1-6"), Ok(vec![6, 0, 1, 2, 3, 4, 5]));
    }

    #[test]
    fn page_lists_take_thai_and_refuse_what_is_not_a_page() {
        let p = |s: &str| parse_pages(s, 7);
        // Thai words and digits, and the dashes a word processor puts in.
        assert_eq!(p("คี่"), Ok(vec![0, 2, 4, 6]));
        assert_eq!(p("หน้าคู่"), Ok(vec![1, 3, 5]));
        assert_eq!(p("สุดท้าย"), Ok(vec![6]));
        assert_eq!(p("กลับด้าน"), Ok(vec![6, 5, 4, 3, 2, 1, 0]));
        assert_eq!(p("ทั้งหมด"), Ok((0..7).collect()));
        assert_eq!(p("๑-๓"), Ok(vec![0, 1, 2]));
        assert_eq!(p("2–4"), Ok(vec![1, 2, 3]));
        assert_eq!(p(""), Err(PagesError::Empty));
        assert_eq!(p(" , ;"), Err(PagesError::Empty));
        assert_eq!(p("0"), Err(PagesError::OutOfRange("0".into())));
        assert_eq!(p("3-9"), Err(PagesError::OutOfRange("3-9".into())));
        assert_eq!(p("abc"), Err(PagesError::Unknown("abc".into())));
        assert_eq!(p("1-x"), Err(PagesError::Unknown("1-x".into())));
        assert_eq!(p("99999999999999999999999"), Err(PagesError::Unknown("99999999999999999999999".into())));
        assert_eq!(parse_pages("even", 1), Err(PagesError::NoPages));
        assert_eq!(parse_pages("1", 0), Err(PagesError::OutOfRange("1".into())));
        assert_eq!(parse_pages("-", 0), Err(PagesError::OutOfRange("-".into())));
        // Repeating every page of a long document can't grow without end.
        let many = vec!["1-"; 40].join(",");
        assert_eq!(parse_pages(&many, 5_000), Err(PagesError::TooMany));
        assert_eq!(other_pages(&[0, 2, 2], 4), vec![1, 3]);
    }

    #[test]
    fn extract_takes_the_pages_listed_and_can_save_the_rest() {
        let d = dir("extract");
        let mut j = pages_job(&d, PageAction::Extract, &[2, 0], "doc (pages 3, 1).pdf");
        j.prefs.save_rest = true;
        let Ok(Outcome::Pages { path, pages, folder: false, rest: Some((rest, left)) }) = quiet(&j) else { panic!("extract failed") };
        assert_eq!((pages, left), (2, 1));
        assert_eq!(widths(&path), [300, 100], "in the order listed");
        assert_eq!(widths(&rest), [200]);
        assert_eq!(rest, d.join("doc (other pages).pdf"));
        assert_eq!(std::fs::read(d.join("doc.pdf")).unwrap(), MARKED, "the source is left alone");
    }

    #[test]
    fn extract_can_save_each_page_as_a_file_of_its_own() {
        let d = dir("extract-each");
        let mut j = pages_job(&d, PageAction::Extract, &[0, 2], "doc (pages)");
        j.prefs.one_file_each = true;
        j.prefs.save_rest = true;
        let Ok(Outcome::Pages { path, pages: 2, folder: true, rest: Some((rest, 1)) }) = quiet(&j) else { panic!("extract failed") };
        assert_eq!(path, d.join("doc (pages)"));
        assert_eq!(widths(&path.join("doc_page_1.pdf")), [100]);
        assert_eq!(widths(&path.join("doc_page_3.pdf")), [300]);
        assert_eq!(widths(&rest), [200]);
        // Cancelled part way: the new folder goes, the source stays.
        assert_eq!(run(&j, &|_, _| {}, &AtomicBool::new(true)), Err(Failure::Cancelled));
        assert!(!d.join("doc (pages) (2)").exists());
    }

    #[test]
    fn reorder_and_delete_make_a_new_pdf() {
        let d = dir("reorder");
        let j = pages_job(&d, PageAction::Reorder, &[2, 1, 0, 0], "doc (reordered).pdf");
        let Ok(Outcome::Pages { path, pages: 4, folder: false, rest: None }) = quiet(&j) else { panic!("reorder failed") };
        assert_eq!(widths(&path), [300, 200, 100, 100], "a page listed twice is there twice");
        let j = pages_job(&d, PageAction::Delete, &[1], "doc (pages deleted).pdf");
        let Ok(Outcome::Pages { path, pages: 2, .. }) = quiet(&j) else { panic!("delete failed") };
        assert_eq!(widths(&path), [100, 300]);
        let j = pages_job(&d, PageAction::Delete, &[0, 1, 2], "none.pdf");
        assert!(matches!(quiet(&j), Err(Failure::Error(e)) if e.contains("no pages")));
        let j = pages_job(&d, PageAction::Extract, &[5], "missing.pdf");
        assert!(matches!(quiet(&j), Err(Failure::Error(e)) if e.contains("no page 6")));
        assert!(!d.join("none.pdf").exists() && !d.join("missing.pdf").exists());
    }

    #[test]
    fn bookmarks_come_along_unless_left_behind() {
        let d = dir("bookmarks");
        let mut j = pages_job(&d, PageAction::Extract, &[1], "kept.pdf");
        let Ok(Outcome::Pages { path, .. }) = quiet(&j) else { panic!("extract failed") };
        assert!(has_bookmarks(&path).0);
        j.prefs.keep_bookmarks = false;
        j.name = "dropped.pdf".into();
        let Ok(Outcome::Pages { path, .. }) = quiet(&j) else { panic!("extract failed") };
        assert_eq!(has_bookmarks(&path), (false, false), "no bookmarks, and no empty bookmarks panel");
    }

    #[test]
    fn page_jobs_ask_for_their_pages_every_time() {
        let mut prefs = QuickPrefs::default();
        prefs.set_skip(QuickTask::Split, true);
        assert!(!prefs.skips(QuickTask::Split), "extract needs pages");
        prefs.page_action = PageAction::Split;
        assert!(prefs.skips(QuickTask::Split));
    }
}
