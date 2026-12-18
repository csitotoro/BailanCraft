//! BailanCraft: the Quick Tools window (`--quick-tools`) and the jobs it starts (`--quick-task`),
//! in the real shell (egui_kittest).

use crate::support;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use pdfcraft_engine::MarkKind;
use pdfcraft_ui_egui::{Dialog, PdfCraftApp, PrintHandling, QuickTask};

const FIXTURE: &[u8] = b"%PDF-1.7
1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj
2 0 obj << /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 /MediaBox [0 0 300 400] >> endobj
3 0 obj << /Type /Page /Parent 2 0 R >> endobj
4 0 obj << /Type /Page /Parent 2 0 R >> endobj
trailer << /Root 1 0 R >>
%%EOF";

fn launcher(language: &str) -> Harness<'static, PdfCraftApp> {
    let language = language.to_string();
    let mut h = Harness::builder().with_size(egui::vec2(780.0, 640.0)).build_eframe(move |_cc| {
        let mut app = PdfCraftApp::new();
        app.set_option("language", &language).unwrap();
        app.set_quick_tools(true);
        app.quick_launches = Some(Vec::new());
        app
    });
    h.run_steps(4);
    h
}

/// A PDF on disk, as a job is given one.
fn fixture_file(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("bailancraft-quick-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{name}.pdf"));
    std::fs::write(&path, FIXTURE).unwrap();
    path
}

#[test]
fn the_window_lists_the_sixteen_jobs_and_no_documents() {
    let h = launcher("en");
    for (n, task) in QuickTask::ALL.iter().enumerate() {
        h.get_by_label(&format!("{}. {}", n + 1, task.label()));
    }
    h.get_by_label("Open BailanCraft");
    assert!(h.state().quick_tools_showing());
    assert!(h.state().views.is_empty());
}

#[test]
fn the_window_speaks_thai() {
    if support::skip_without_catalogs("the_window_speaks_thai") {
        return;
    }
    let h = launcher("th");
    h.get_by_label("1. รวมไฟล์ PDF");
    h.get_by_label("8. ตรายางภาษาไทย");
    h.get_by_label("11. OCR ภาษาไทย");
    h.get_by_label("16. ข้อมูลเอกสาร");
    h.get_by_label("เปิด BailanCraft");
}

#[test]
fn a_job_asks_for_its_file_and_starts_bailancraft_on_it() {
    let mut h = launcher("en");
    let file = fixture_file("job");
    h.state_mut().pick_override = Some(vec![file.to_string_lossy().into_owned()]);
    h.get_by_label("6. Text watermark").click();
    support::wait_until(&mut h, "the job to start", |app| app.quick_launches.as_ref().is_some_and(|l| !l.is_empty()));
    let launched = h.state().quick_launches.clone().unwrap_or_default();
    assert_eq!(launched, [vec!["--new-window".to_string(), "--quick-task".into(), "text-watermark".into(), file.to_string_lossy().into_owned()]]);
    // The window stays for the next job, and opened nothing itself.
    assert!(h.state().quick_tools_showing() && h.state().views.is_empty());
    h.get_by_label("Open BailanCraft").click();
    h.run_steps(2);
    assert_eq!(h.state().quick_launches.as_ref().and_then(|l| l.last()).cloned(), Some(vec!["--new-window".to_string()]));
}

fn job(task: QuickTask) -> Harness<'static, PdfCraftApp> {
    let file = fixture_file(task.id());
    // The tools' own dialogs are PdfCraft's, checked (accessibility included) in their own tests;
    // this checks the way in.
    let mut h = Harness::builder().with_size(egui::vec2(1200.0, 800.0)).with_accessibility_check(false).build_eframe(move |_cc| {
        let mut app = PdfCraftApp::new();
        app.set_option("language", "en").unwrap();
        app.begin_quick_task(task, &[file.to_string_lossy().into_owned()]);
        app
    });
    h.run_steps(2);
    h
}

#[test]
fn a_job_opens_its_pdf_and_goes_to_its_tool() {
    let mut h = job(QuickTask::TextWatermark);
    support::wait_until(&mut h, "the watermark dialog", |app| app.dialog == Some(Dialog::Marks(MarkKind::Watermark)));
    assert_eq!(h.state().views.len(), 1);
    assert!(!h.state().marks_draft.use_file);

    let mut h = job(QuickTask::ImageWatermark);
    support::wait_until(&mut h, "the watermark dialog", |app| app.dialog == Some(Dialog::Marks(MarkKind::Watermark)));
    assert!(h.state().marks_draft.use_file, "an image watermark starts from a file");

    let mut h = job(QuickTask::Nup);
    support::wait_until(&mut h, "the print dialog", |app| app.dialog == Some(Dialog::Print));
    assert_eq!(h.state().print_draft.handling, PrintHandling::Multiple);
    assert_eq!(h.state().print_draft.printer, None, "saved as a PDF");

    let mut h = job(QuickTask::Properties);
    support::wait_until(&mut h, "the properties dialog", |app| matches!(app.dialog, Some(Dialog::Properties(_))));
}

#[test]
fn a_combine_job_lists_its_files() {
    let (a, b) = (fixture_file("first"), fixture_file("second"));
    let mut h = Harness::builder().with_size(egui::vec2(1200.0, 800.0)).build_eframe(move |_cc| {
        let mut app = PdfCraftApp::new();
        app.set_option("language", "en").unwrap();
        app.begin_quick_task(QuickTask::Combine, &[a.to_string_lossy().into_owned(), b.to_string_lossy().into_owned()]);
        app
    });
    h.run_steps(2);
    assert!(h.state().combine_showing());
    support::wait_until(&mut h, "both files in the list", |app| app.combine_draft.len() == 2);
}

/// Pages in the PDF at `path`.
fn pages_in(path: &std::path::Path) -> usize {
    let mut s = pdfcraft_engine::Session::new();
    let id = s.open("x.pdf", None, std::sync::Arc::new(std::fs::read(path).unwrap()), None).unwrap();
    s.get(id).unwrap().export_source().pages
}

fn finished(h: &mut Harness<'static, PdfCraftApp>) {
    support::wait_until(h, "the job to finish", |app| app.quick_job_stage().is_some_and(|s| s != "running" && s != "settings"));
    assert_eq!(h.state().quick_job_stage().as_deref(), Some("done"));
}

#[test]
fn a_job_marked_to_finish_here_asks_its_settings_and_saves_beside_the_file() {
    let mut h = launcher("en");
    let file = fixture_file("split-here");
    h.state_mut().pick_override = Some(vec![file.to_string_lossy().into_owned()]);
    h.get_by_label("2. Split or reorder pages").click();
    support::wait_until(&mut h, "the settings", |app| app.quick_job_stage().as_deref() == Some("settings"));
    h.run_steps(2);
    h.get_by_label("What to do");
    h.get_by_label("Split into several files").click();
    h.run_steps(2);
    h.get_by_label("Split").click();
    finished(&mut h);
    let folder = h.state().quick_job_saved().unwrap();
    assert_eq!(folder, file.with_file_name("split-here (split)"));
    assert_eq!(pages_in(&folder.join("split-here-part2.pdf")), 1);
    // Nothing else was started, and the source is as it was.
    assert_eq!(h.state().quick_launches.as_deref(), Some(&[][..]));
    assert_eq!(std::fs::read(&file).unwrap(), FIXTURE);
    h.run_steps(2);
    h.get_by_label("Do another job").click();
    h.run_steps(2);
    assert_eq!(h.state().quick_job_stage(), None);
    h.get_by_label("1. Combine PDFs");
}

#[test]
fn combine_in_the_window_follows_the_order_shown() {
    let mut h = launcher("en");
    let (a, b) = (fixture_file("order-a"), fixture_file("order-b"));
    h.state_mut().pick_override = Some(vec![a.to_string_lossy().into_owned(), b.to_string_lossy().into_owned()]);
    h.get_by_label("1. Combine PDFs").click();
    support::wait_until(&mut h, "the file list", |app| app.quick_job_files().len() == 2);
    h.run_steps(2);
    // The second file's Move up puts it first.
    h.get_all_by_label("Move up").last().unwrap().click();
    h.run_steps(2);
    assert_eq!(h.state().quick_job_files(), [b.clone(), a.clone()]);
    h.get_by_label("Combine 2 files").click();
    finished(&mut h);
    let saved = h.state().quick_job_saved().unwrap();
    assert_eq!(saved, b.with_file_name("order-b (combined).pdf"), "named after the first file, beside it");
    assert_eq!(pages_in(&saved), 4);
}

#[test]
fn a_remembered_job_starts_without_asking_until_told_otherwise() {
    let mut h = launcher("en");
    let file = fixture_file("remember");
    h.state_mut().pick_override = Some(vec![file.to_string_lossy().into_owned()]);
    h.get_by_label("2. Split or reorder pages").click();
    support::wait_until(&mut h, "the settings", |app| app.quick_job_stage().as_deref() == Some("settings"));
    h.run_steps(2);
    // Extract needs its pages each time: only splitting may start without asking.
    assert!(h.query_by_label("Use these settings next time without asking").is_none());
    h.get_by_label("Split into several files").click();
    h.run_steps(2);
    h.get_by_label("Use these settings next time without asking").click();
    h.run_steps(1);
    h.get_by_label("Split").click();
    finished(&mut h);
    h.run_steps(2);
    h.get_by_label("Do another job").click();
    h.run_steps(2);
    // Kept with the window's own settings.
    let json = h.state().quick_prefs_json();
    assert!(json.contains("\"split\""), "{json}");
    let mut fresh = PdfCraftApp::new();
    fresh.restore_quick_prefs(&json);
    assert_eq!(fresh.quick_prefs_json(), json);

    h.state_mut().pick_override = Some(vec![file.to_string_lossy().into_owned()]);
    h.get_by_label("2. Split or reorder pages").click();
    finished(&mut h);
    assert_eq!(h.state().quick_job_saved(), Some(file.with_file_name("remember (split) (2)")), "a taken name is never reused");
    h.run_steps(2);
    h.get_by_label("Ask for settings next time").click();
    h.run_steps(2);
    h.state_mut().pick_override = Some(vec![file.to_string_lossy().into_owned()]);
    h.get_by_label("2. Split or reorder pages").click();
    support::wait_until(&mut h, "the settings again", |app| app.quick_job_stage().as_deref() == Some("settings"));
}

#[test]
fn a_job_finishing_here_can_still_open_bailancraft() {
    let mut h = launcher("en");
    let file = fixture_file("fine-tune");
    h.state_mut().pick_override = Some(vec![file.to_string_lossy().into_owned()]);
    h.get_by_label("12. Reduce file size").click();
    support::wait_until(&mut h, "the settings", |app| app.quick_job_stage().as_deref() == Some("settings"));
    h.run_steps(2);
    h.get_by_label("Fine-tune in BailanCraft").click();
    h.run_steps(2);
    assert_eq!(h.state().quick_job_stage(), None);
    let launched = h.state().quick_launches.clone().unwrap_or_default();
    assert_eq!(launched, [vec!["--new-window".to_string(), "--quick-task".into(), "compress".into(), file.to_string_lossy().into_owned()]]);
}

#[test]
fn a_bad_name_is_refused_before_the_job_starts() {
    let mut h = launcher("en");
    let file = fixture_file("bad-name");
    h.state_mut().pick_override = Some(vec![file.to_string_lossy().into_owned()]);
    h.get_by_label("10. PDF to images").click();
    support::wait_until(&mut h, "the settings", |app| app.quick_job_stage().as_deref() == Some("settings"));
    h.run_steps(2);
    h.get_by_label("New folder name").click();
    h.run_steps(1);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(1);
    h.get_by_label("New folder name").type_text("a/b");
    h.run_steps(1);
    h.get_by_label("Save the images").click();
    h.run_steps(2);
    assert_eq!(h.state().quick_job_stage().as_deref(), Some("settings"));
    h.get_by_label("Type a name without \\ / : * ? \" < > |");

    // A file named only ".pdf" has no name.
    h.get_by_label("Back").click();
    h.run_steps(2);
    h.state_mut().pick_override = Some(vec![file.to_string_lossy().into_owned()]);
    h.get_by_label("12. Reduce file size").click();
    support::wait_until(&mut h, "the settings", |app| app.quick_job_stage().as_deref() == Some("settings"));
    h.run_steps(2);
    h.get_by_label("Save as").click();
    h.run_steps(1);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(1);
    h.get_by_label("Save as").type_text(" .PDF");
    h.run_steps(1);
    h.get_by_label("Reduce").click();
    h.run_steps(2);
    assert_eq!(h.state().quick_job_stage().as_deref(), Some("settings"));
    h.get_by_label("Type a name without \\ / : * ? \" < > |");
}

#[test]
fn the_settings_speak_thai() {
    if support::skip_without_catalogs("the_settings_speak_thai") {
        return;
    }
    let mut h = launcher("th");
    let file = fixture_file("thai-settings");
    h.state_mut().pick_override = Some(vec![file.to_string_lossy().into_owned()]);
    h.get_by_label("12. ลดขนาดไฟล์").click();
    support::wait_until(&mut h, "the settings", |app| app.quick_job_stage().as_deref() == Some("settings"));
    h.run_steps(2);
    h.get_by_label("ระดับการย่อ");
    h.get_by_label("สมดุล");
    h.get_by_label("ลดขนาด");
    h.get_by_label("ไฟล์ต้นฉบับไม่ถูกแก้ไข");
    h.get_by_label("ทำเสร็จในหน้าต่างนี้");
    assert!(h.state().quick_job_files().len() == 1);
    assert_eq!(h.state().quick_job_saved(), None);
}

/// Select all in the field labelled `label` and type `text` instead.
fn retype(h: &mut Harness<'static, PdfCraftApp>, label: &str, text: &str) {
    h.get_by_label(label).click();
    h.run_steps(1);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(1);
    h.get_by_label(label).type_text(text);
    h.run_steps(2);
}

#[test]
fn extract_saves_the_pages_typed_and_opens_them() {
    let mut h = launcher("en");
    let file = fixture_file("extract");
    h.state_mut().pick_override = Some(vec![file.to_string_lossy().into_owned()]);
    h.get_by_label("2. Split or reorder pages").click();
    support::wait_until(&mut h, "the settings", |app| app.quick_job_stage().as_deref() == Some("settings"));
    h.run_steps(2);
    // Extract is first, with the pages to type and what they give.
    retype(&mut h, "Pages", "2");
    h.get_by_label("Keep bookmarks");
    h.get_by_label("Extract pages").click();
    finished(&mut h);
    let saved = h.state().quick_job_saved().unwrap();
    assert_eq!(saved, file.with_file_name("extract (pages 2).pdf"));
    assert_eq!(pages_in(&saved), 1);
    // "Open the new PDF in BailanCraft" is on: the copy opens in a window of its own.
    let launched = h.state().quick_launches.clone().unwrap_or_default();
    assert_eq!(launched, [vec!["--new-window".to_string(), saved.to_string_lossy().into_owned()]]);
    assert_eq!(std::fs::read(&file).unwrap(), FIXTURE, "the source is left alone");
}

#[test]
fn pages_that_cannot_be_used_are_refused_before_the_job_starts() {
    let mut h = launcher("en");
    let file = fixture_file("refused-pages");
    h.state_mut().pick_override = Some(vec![file.to_string_lossy().into_owned()]);
    h.get_by_label("2. Split or reorder pages").click();
    support::wait_until(&mut h, "the settings", |app| app.quick_job_stage().as_deref() == Some("settings"));
    h.run_steps(2);
    retype(&mut h, "Pages", "5");
    h.get_by_label("Extract pages").click();
    h.run_steps(2);
    assert_eq!(h.state().quick_job_stage().as_deref(), Some("settings"));
    assert!(!h.query_all_by_label("This file has 2 pages: 5").collect::<Vec<_>>().is_empty());

    h.get_by_label("Delete pages").click();
    h.run_steps(2);
    retype(&mut h, "Pages", "1-2");
    h.get_all_by_label("Delete pages").last().unwrap().click();
    h.run_steps(2);
    assert_eq!(h.state().quick_job_stage().as_deref(), Some("settings"));
    assert!(!h.query_all_by_label("Keep at least one page").collect::<Vec<_>>().is_empty());
    assert!(std::fs::read_dir(file.parent().unwrap()).unwrap().count() == 1, "nothing was written");
}

#[test]
fn reorder_puts_the_pages_in_the_order_typed() {
    let mut h = launcher("en");
    let file = fixture_file("reorder");
    h.state_mut().pick_override = Some(vec![file.to_string_lossy().into_owned()]);
    h.get_by_label("2. Split or reorder pages").click();
    support::wait_until(&mut h, "the settings", |app| app.quick_job_stage().as_deref() == Some("settings"));
    h.run_steps(2);
    h.get_by_label("Put the pages in a new order").click();
    h.run_steps(2);
    retype(&mut h, "Order", "reverse");
    h.get_by_label("Open the new PDF in BailanCraft").click();
    h.run_steps(1);
    h.get_by_label("Reorder").click();
    finished(&mut h);
    let saved = h.state().quick_job_saved().unwrap();
    assert_eq!(saved, file.with_file_name("reorder (reordered).pdf"));
    assert_eq!(pages_in(&saved), 2);
    assert_eq!(h.state().quick_launches.as_deref(), Some(&[][..]), "not opened when turned off");
}

#[test]
fn the_page_settings_speak_thai() {
    if support::skip_without_catalogs("the_page_settings_speak_thai") {
        return;
    }
    let mut h = launcher("th");
    let file = fixture_file("thai-pages");
    h.state_mut().pick_override = Some(vec![file.to_string_lossy().into_owned()]);
    h.get_by_label("2. แยก/จัดเรียงหน้า").click();
    support::wait_until(&mut h, "the settings", |app| app.quick_job_stage().as_deref() == Some("settings"));
    h.run_steps(2);
    h.get_by_label("ต้องการทำอะไร");
    h.get_by_label("จัดเรียงหน้าใหม่");
    h.get_by_label("แยกเป็นหลายไฟล์");
    h.get_by_label("เก็บบุ๊กมาร์ก");
    retype(&mut h, "หน้า", "คู่");
    h.get_by_label("แยกหน้าออกมา").click();
    finished(&mut h);
    let saved = h.state().quick_job_saved().unwrap();
    assert_eq!(saved, file.with_file_name("thai-pages (หน้า คู่).pdf"));
    assert_eq!(pages_in(&saved), 1);
}

/// BailanCraft: the Quick Tools cat (`--quick-cat`). The harness is larger than the cat's own
/// window so its menu, a window of its own in the app, shows inside it here.
fn cat() -> Harness<'static, PdfCraftApp> {
    let mut h = Harness::builder().with_size(egui::vec2(700.0, 700.0)).build_eframe(|_cc| {
        let mut app = PdfCraftApp::new();
        app.set_option("language", "en").unwrap();
        app.set_quick_cat(true);
        app.quick_launches = Some(Vec::new());
        app
    });
    h.run_steps(4);
    h
}

/// A file dropped on the cat, as the windowing layer hands it over.
#[derive(Debug)]
struct Dropped(std::path::PathBuf);

impl egui::DroppedFile for Dropped {
    fn path(&self) -> &std::path::Path {
        &self.0
    }
    fn bytes(&self) -> Result<Vec<u8>, String> {
        Ok(Vec::new())
    }
}

fn launched(h: &Harness<'static, PdfCraftApp>) -> Vec<Vec<String>> {
    h.state().quick_launches.clone().unwrap_or_default()
}

#[test]
fn clicking_the_cat_opens_its_menu_and_a_job_asks_for_its_files() {
    let mut h = cat();
    assert!(h.state().quick_cat_showing() && h.state().quick_tools_showing());
    assert!(h.state().views.is_empty());
    assert_eq!(h.state().quick_cat_menu(), None);
    assert_eq!(h.state().quick_cat_pose(), Some(pdfcraft_ui_egui::QuickCatPose::Belly), "it starts on its back");
    h.get_by_label("Quick Tools menu").click();
    h.run_steps(3);
    assert_eq!(h.state().quick_cat_menu(), Some(&[][..]));
    assert_eq!(h.state().quick_cat_pose(), Some(pdfcraft_ui_egui::QuickCatPose::Peek), "it peeks while its menu is open");
    for task in pdfcraft_ui_egui::QUICK_CAT_JOBS {
        h.get_by_label(task.label());
    }
    h.get_by_label("All Quick Tools…");
    h.get_by_label("Put the cat away");
    // A job that finishes in Quick Tools opens that window on it, with the files chosen.
    let file = fixture_file("cat-compress");
    h.state_mut().pick_override = Some(vec![file.to_string_lossy().into_owned()]);
    h.get_by_label("Reduce file size").click();
    support::wait_until(&mut h, "the job to start", |app| app.quick_launches.as_ref().is_some_and(|l| !l.is_empty()));
    assert_eq!(launched(&h), [vec!["--quick-tools".to_string(), "--quick-task".into(), "compress".into(), file.to_string_lossy().into_owned()]]);
    assert_eq!(h.state().quick_cat_menu(), None, "the menu closes");
    h.run_steps(2);
    assert_eq!(h.state().quick_cat_pose(), Some(pdfcraft_ui_egui::QuickCatPose::Joy), "it jumps for joy");
    // The cat itself opens nothing and stays.
    assert!(h.state().views.is_empty() && h.state().quick_cat_showing());
}

#[test]
fn files_dropped_on_the_cat_offer_the_jobs_that_take_them() {
    let mut h = cat();
    let image = std::env::temp_dir().join(format!("bailancraft-cat-{}-scan.png", std::process::id()));
    h.input_mut().dropped_files.push(std::sync::Arc::new(Dropped(image.clone())));
    h.run_steps(3);
    assert_eq!(h.state().quick_cat_menu(), Some(&[image.clone()][..]));
    assert!(h.query_by_label("Combine PDFs").is_none(), "an image can't be combined as a PDF");
    h.get_by_label("Images to PDF").click();
    h.run_steps(3);
    assert_eq!(
        launched(&h),
        [vec!["--quick-tools".to_string(), "--quick-task".into(), "images-to-pdf".into(), image.to_string_lossy().into_owned()]]
    );

    // A job done in BailanCraft opens it on the PDF.
    let pdf = fixture_file("cat-sign");
    h.input_mut().dropped_files.push(std::sync::Arc::new(Dropped(pdf.clone())));
    h.run_steps(3);
    assert!(h.query_by_label("Images to PDF").is_none());
    h.get_by_label("Fill & Sign").click();
    h.run_steps(3);
    assert_eq!(
        launched(&h).last().cloned(),
        Some(vec!["--new-window".to_string(), "--quick-task".into(), "fill-sign".into(), pdf.to_string_lossy().into_owned()])
    );
}

#[test]
fn the_cats_menu_opens_quick_tools_and_bailancraft() {
    let mut h = cat();
    h.get_by_label("Quick Tools menu").click();
    h.run_steps(3);
    h.get_by_label("All Quick Tools…").click();
    h.run_steps(3);
    h.get_by_label("Quick Tools menu").click();
    h.run_steps(3);
    h.get_by_label("Open BailanCraft").click();
    h.run_steps(3);
    assert_eq!(launched(&h), [vec!["--quick-tools".to_string()], vec!["--new-window".to_string()]]);
    // The + closes the menu it opened.
    h.get_by_label("Quick Tools menu").click();
    h.run_steps(3);
    assert!(h.state().quick_cat_menu().is_some());
    h.get_by_label("Quick Tools menu").click();
    h.run_steps(3);
    assert_eq!(h.state().quick_cat_menu(), None);
}

#[test]
fn quick_tools_shows_the_cat_and_opens_on_the_cats_job() {
    let mut h = launcher("en");
    h.get_by_label("Show the cat").click();
    h.run_steps(2);
    assert_eq!(h.state().quick_launches.as_ref().and_then(|l| l.last()).cloned(), Some(vec!["--quick-cat".to_string()]));
    // `--quick-tools --quick-task compress a.pdf`, as the cat starts it: the job's settings.
    let file = fixture_file("from-cat");
    h.state_mut().begin_quick_tools_job(QuickTask::Compress, &[file.to_string_lossy().into_owned()]);
    support::wait_until(&mut h, "the settings", |app| app.quick_job_stage().as_deref() == Some("settings"));
}
