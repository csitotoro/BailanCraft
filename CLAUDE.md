# BailanCraft: instructions for agents

BailanCraft is a fork of PdfCraft (storytold/pdfcraft, MIT OR Apache-2.0), a Rust-native PDF app
(egui UI, hayro rendering). The fork's goals, in order: correct Thai everywhere (consonants, vowels
and tone marks placed right, copy/search/extract giving the right text, Thai line breaking, Thai
OCR, Thai in forms and Fill & Sign); its own identity (name, palm-leaf ("ใบลาน") look); a Windows
installer. BailanCraft is made by LANNAFORGE (`brand::DEVELOPER`) and public
(github.com/csitotoro/BailanCraft, `brand::REPOSITORY`) so
anyone can use it and send feedback; the owner's company uses the same release. The owner writes in Thai; answer
in Thai.

The upstream agent instructions are kept in `docs/UPSTREAM-CLAUDE.md`. Its engineering rules still
apply here (below); its process rules (PRs into storytold/pdfcraft `main`, `gh` searches of the
upstream tracker, `plan/` files, parity bookkeeping, CI policy) do not.

## Branches and upstream
- Work happens on `bailancraft`. `upstream` is storytold/pdfcraft. Bring upstream in with
  `git fetch upstream && git merge upstream/main` and read every conflicting hunk.
- Keep fork changes small and in few places so merges stay easy:
  - Identity lives in `crates/engine/src/brand.rs` (name, data folders, `UPDATE_CHECK`). Use its
    constants; don't hard-code "BailanCraft" or folder names elsewhere.
  - User-visible "PdfCraft" in translated or English UI text is rewritten at the translation layer
    (`branded` in `crates/ui-egui/src/i18n.rs`). Don't edit catalog keys or `tl!` strings to rename.
  - Keep crate names, command ids, `PDFCRAFT_*` env vars and other internal `pdfcraft` identifiers.
  - Mark fork-only edits with a short `BailanCraft:` comment.
- `craft-print` is pinned ahead of upstream v0.18.1 (rev `7ee35a9`, upstream `3763f120a`): its
  winprint has a multi-threaded Direct2D factory; the older one crashed printing on Intel GPUs
  (heap corruption in `windows.data.pdf.dll`). A guard test in `pdfcraft-print` keeps it there.
- Never ship ArtCraft names or logos (`docs/brand/LICENSE-brand.txt`). Credit PdfCraft in About.

## Build and run (Windows)
- Build inputs beside the repo: `../craft-fonts` (Thai, Arabic, Hebrew, CJK faces; commit pinned in
  `.github/workflows/ci.yml`) and `../craft-i18n` (UI translations incl. `th`; commit in
  `craft-i18n.rev`). Without `CRAFT_FONTS_DIR`, Thai Add Text is refused.
- `CRAFT_FONTS_DIR=C:/Users/thananuphat/craft-fonts CRAFT_I18N_DIR=C:/Users/thananuphat/craft-i18n cargo build --release -p pdfcraft -j 8`
  (about 20 min cold). Same for `-p pdfcraft-cli`. Give both as absolute paths: a relative one is
  read from the build script's crate folder, and the build then only warns ("building without
  craft-fonts", "the interface is English only") and goes on without Thai. The installer script
  sets `CRAFT_*_REQUIRED=1`, so there it is an error instead. Scope builds and tests to touched
  crates (`cargo test -p <crate> -j 4`); a full `--workspace` build is slow on this machine.
- Look at UI changes: `target/release/pdfcraft.exe --control ctl.txt file.pdf`, then
  `pdfcraft-cli ui --control ctl.txt screenshot --out x.png` (also `set key=language value=th`).
- Engine checks without the UI: `pdfcraft-cli run --script steps.json --root DIR`
  (steps are `{"tool": ..., "args": {...}, "out": "x.png"}`; `pdfcraft-cli tools` lists tools).
- Thai test script and outputs live outside the repo in `../BailanCraft-test/`.

## GitHub CI (csitotoro/BailanCraft)
- The CI gate is `cargo xtask ci` on Ubuntu and Windows with the latest stable Rust (1.100 now;
  this machine's default is older, so new clippy lints show up only there). It stops at the first
  failing step: fmt, clippy `-D warnings`, cli-no-default-features, tests, i18n-report, layers,
  wasm, license-check, deny, parity. It failed at fmt/clippy from 2026-11-10 to 0.18.11.
- Before a push: `cargo +1.100.0 fmt --all`, `cargo +1.100.0 clippy --workspace --all-targets --
  -D warnings`, and `cargo +1.100.0 xtask <step>` for license-check, wasm, deny (toolchain
  1.100.0 with the wasm32 target and cargo-deny 0.20.2 are installed here). Test modules go last
  in a file (`items_after_test_module`); desktop-only code is `#[cfg(not(target_arch = "wasm32"))]`;
  a new asset `LICENSE.txt`, or an edit to `NOTICE` or one listed in `LICENSES.toml`, needs its
  sha256 there; new RustSec advisories are fixed with `cargo update -p <crate>` (then run clippy again: an update can
  deprecate a method, as crypto-bigint 0.7.12 did) (or ignored in
  `deny.toml` with a reason, as upstream does).

## Windows installer
- `packaging/windows/bailancraft-package.ps1` builds `dist/bailancraft/*.msi` and a portable zip
  (crt-static build for x86_64-pc-windows-msvc, about 30 min cold). The MSI source is
  `bailancraft.wxs` + `bailancraft-ui.wxs` (per-machine, `Program Files/BailanCraft`, own
  UpgradeCode); upstream `pdfcraft.wxs`/`package.ps1` are left as they are. The exe is renamed
  `BailanCraft.exe` only at staging. Inputs outside the repo: Tesseract in Program Files
  (UB Mannheim, winget), `../BailanCraft-deps/tessdata/{tha,eng}.traineddata` (tessdata_best),
  OCR models (default: an installed PdfCraft's `models`). Signing: `bailancraft-sign.ps1`,
  `docs/bailancraft-code-signing.md`. Bundled DLL licences: `tesseract-THIRD-PARTY.txt`
  (includes LGPL libiconv).

## Engineering rules kept from upstream
- Never panic on input: no `unwrap`/`expect`/indexing on input-derived data in non-test code,
  checked arithmetic, char-boundary slicing, capped allocations, handle lock poisoning, no `unsafe`.
- Every crash fix gets a synthetic regression test; prove a new test fails without the fix.
- Assets: openly licensed or original only, each with an `ATTRIBUTION.toml` entry (`AGENTS.md` §1).
  Fonts come from craft-fonts, not this repo. No GPL/AGPL code.
- Layering: nothing below the UI layer depends on egui/winit/eframe.
- Rust only in the product and the build.

## Known Thai gaps (the fork's backlog)
- Thai line breaking uses the ICU4X dictionary (`icu_segmenter`): Add Text and Edit text
  (`crates/edit/src/linebreak.rs`, `added/layout.rs`) and interface text
  (`crates/ui-egui/src/thai_breaks.rs`). The per-character rule in `text_regions/styled.rs`
  (`linebreak::between`) still can't see Thai words.
- Thai OCR goes through Tesseract (`tha` allow-listed); `engine::ocr::recognizers` sends Thai
  to Tesseract whatever engine is chosen, since the ocrs models are Latin-only. The installer
  bundles Tesseract in `<app dir>/tesseract/` (`ocr::tesseract::bundled`, searched before PATH,
  with its own TESSDATA_PREFIX). A Thai page is read twice at once, with `tha` and `tha+eng`, and
  `tesseract::surer_words` takes Latin words and numbers from the second where it was surer. OCR
  reads in the interface's language until somebody picks one (`OcrDraft::follow_interface`,
  `language_chosen`); that includes the reading Edit starts by itself on a scan.
- Form field values and text box / Fill & Sign text draw Thai through `pdfcraft_fonts::thai_draw`
  (shaped clusters in Type 3 fonts `BCTh0…`; builders record lines under `PCThaiLines`, and
  whoever stores the stream calls `thai_draw::materialize`). Headers/footers (`BCThHF…`),
  text watermarks (`BCThWM…`) and stamp labels/by-lines use it too. Typed signatures draw Thai
  from the bundled Thai face, shaped a run at a time and slanted like the Inter fallback
  (`fonts::script::script_outline`); there is no Thai handwriting face yet. Still WinAnsi-only:
  line captions, measurement labels, redaction overlay text, push-button captions,
  `doc_create` from text. Thai office stamps are `StampGroup::Thai`
  (`ThApproved…`, `/Name` `BCTh…`), listed first in the stamp palette; they are not dynamic.
- Installed fonts (`pdfcraft_fonts::system_faces`, incl. `.ttc` faces, OS/2 `fsType` decides,
  no open-licence requirement): Edit text completes a PDF's subset with the same installed face;
  the Text tool's `AddedText.face` (PostScript name, stored as `/BCFace`) draws the whole box as
  shaped outlines (`ShapedScript::Face`, `installed_face`/`register_face`). Re-editing such a box
  needs the face installed.
  Fill & Sign text (FreeText) takes one too: `Style.face` / `/BCFace`, drawn by `thai_draw::show_line_in`
  (face recorded under `PCThaiFace` for `materialize`), set with `Edit::FontFaceAnnotation`; its
  list is in the Font size popup of the Fill & Sign bar, and in Comment Properties' Font row for
  any text box (`comment_props`; a box without `/BCFace` shows the installed face its `/DS`
  names, and choosing a face rewrites the rich text so that one isn't taken up again).
  Acrobat FreeTexts: their own `/Rotate` (typed in a turned view) turns the lines like
  `/PCTextRotate` (`appearance::text_turn`); editing Thai in one adopts the face its `/DS` names
  when installed (`modify::named_faces` → `/BCFace`); a box refit is kept on the page and then
  draws its lines smaller (`/PCTextShrink`). Acrobat spells `/IT /FreeTextTypewriter`
  (`lookup::typewriter`; the listed intent is normalised), so its text is Fill & Sign text and
  takes the Fill & Sign font list; typewriter text sized to its lines grows along a longer line
  instead of wrapping (`modify::sized_to_its_lines`).
- Point size isn't letter size: TH Sarabun, Angsana New and Cordia New draw letters about two thirds
  as tall as Helvetica or Noto Sans Thai do. When Edit text has to use another face, its size is
  multiplied by `fonts::letter_size` (`LetterSize::fit`, compared letter by letter; differences
  under 6 % are left) unless the user picked a size. The font's own installed face comes first,
  for Latin-only lines too (`rewrite::installed_face_completes`; off in `pdfcraft-edit` tests unless
  `INSTALLED_FACES` is set, since results would depend on the computer). A line with a
  letter its subset lacks is drawn whole in that face (`whole_face`; two resources read back as
  separate boxes), or, without it, the word goes to the stand-in whole (`words_to_replace`). The inline editor shows the same
  sizes while typing: `edit_text_ui/layout.rs` puts the installed face, then the interface's Latin
  and Thai faces scaled by that fit (`fitted_stack`), behind each source font.
- Anything put on top of a page (added images and text, stamps, revealed OCR text) goes through
  `place::place_tagged`. Content with a stray `Q`, or a string/array/dictionary left open at its end,
  is made safe first (`place::settle`, leaving its bytes alone where it can); it popped the q/Q wrapper and the addition was clipped away,
  shrunk or swallowed. An added image lands in the middle of the page, or of the part in view when
  that is off screen (`DocView::middle_in_view`). Try pages with `../BailanCraft-test/img2026/gen.pl`
  and fonts with `../BailanCraft-test/size2026`.
- Word PDFs: `/ToUnicode` maps the NIKHAHIT of ำ to a space (`restore_blank_glyphs`), lines sit in
  one-line clips (`place::clipped_out` draws the rewrite on top), shifted marks use U+F700–F71A
  (`fonts::thai_text`).
- PDFium PDFs (Chrome/ERP invoices): every run is its own `q cm <m/l rectangle> W n BT … ET Q`
  (`clipped_out` reads those traced rectangles too); runs written back to back on one baseline
  join as one label (`grouping::continues_exactly`); a separate run most of an em away is the
  next column, not the same paragraph. Their subsets' `cmap` misreads the text, so the inline
  editor shows the installed face instead (`fonts::pdf::program_reads_as_text`). Shaped Thai is
  split from digits/Latin of the same font (`styled::one_segment`) so those keep the page's
  glyphs. Whitespace-only runs between objects are left in place on a rewrite, so copying an
  edited row can give two spaces where a shaped run starts with one.
- Scans (OCR text, `3 Tr`): a page with Thai is written in `PCOcr…`, a Type 3 font without glyphs,
  and copiers write pages sideways with `/Rotate`. `crates/edit/src/text/upright.rs` prepares both
  for the styled rewrite: the page is turned until the paragraph is upright (`Turn`, also for real
  turned Thai) and glyphless runs become Helvetica/the Thai face, sized to the scanned words
  (`stand_in`). The inline editor shows the same thing (`upright_paragraph`); its scale is the
  page's (`pixels_per_point`), never a paragraph box's. A build in `target/` has no Tesseract or
  OCR models beside it: to try Edit on a scan, copy the installed `Program Files/BailanCraft`
  elsewhere and swap the new exe in.
- Some UI strings have no Thai translation yet (e.g. the update dialog).

## Printing on Windows
- The print-ready PDF is drawn by `Windows.Data.Pdf` through Direct2D into XPS (craft-print, winprint);
  the driver turns that into the printer's language. The FF ApeosPort PCL 6 drivers merge XPS fonts of
  one name under the first one's `maxp`, so letters with more points don't print (Word/Excel embed a
  Thai face twice: WinAnsi and Identity-H). `crates/print/src/font_names.rs` gives same-named embedded
  fonts names of their own just before spooling (`spool::spooled_pdf`), never in a saved PDF.
- To see what a printer gets without paper: `../BailanCraft-test/xps-dump` (`xps-dump in.pdf out.xps`,
  then `xps-to-file "<printer>" in.xps out.prn`, which writes the driver's output to a file); the
  ignored test `write_what_the_spooler_gets` writes the PDF the spooler is given.

## Known test notes (this machine)
- Processes started from the Claude desktop app run in its package context, which redirects
  `%LOCALAPPDATA%` and `%TEMP%`. AF_UNIX sockets there fail (bind works, connect gives
  WSAEINVAL), so three `single_instance` tests of the `pdfcraft` bin fail when cargo runs them
  from Claude, and a second launch started from Claude opens its own window. Started from
  Explorer they pass (83/83, 2026-12-18). Run a built test binary outside the app with
  `../BailanCraft-test/outside-app/tests.cmd`: put `pdfcraft [filter]` or `it [filter]` in its
  `args.txt`, start it with `explorer.exe`, read `tests-out.txt`.
- `pdfcraft-ui-egui --test it` sometimes dies with STATUS_ACCESS_VIOLATION mid-run when cargo
  runs it from Claude (native code, near fill_sign twice, editing once, create once); reruns
  passed. Started from Explorer it passed 1499/1499 twice (2026-12-18). Rerun, or run it outside
  the app, before suspecting a change.
- Six upstream update-flow tests are still `#[ignore]`d (written for the PdfCraft feed and
  wording); `an_unsigned_copy_offers_the_release_installer` covers the fork's flow.

## Quick Tools
- `BailanCraft.exe --quick-tools` (Start menu and desktop shortcut "BailanCraft Quick Tools",
  icon `assets/quick-tools/quick-tools.ico`) shows `ui-egui/src/workflows/quick_tools.rs`: sixteen
  jobs with original colour icons (`assets/quick-tools/*.svg`, no `<text>`: the SVG loader has
  no fonts). A job picks its files, or takes files dropped on it, and starts
  `BailanCraft.exe --new-window --quick-task <job> <files>`, which opens them and runs the job's
  commands once the PDF is showing (`poll_quick_task`). The window reads app.ron
  (`main_settings`) but never writes it, keeps its own place in quick-tools.ron, and takes no
  part in single-instance hand-off. Its Thai strings sit in `i18n::bailancraft_thai` (used only
  where craft-i18n has none). Regenerate the .ico/.png with packaging/bailancraft-icons.ps1.
- Six jobs carry a green lightning badge and finish in the window itself
  (`QuickTask::finishes_here`: combine, split, images to PDF, PDF to images, OCR, reduce file
  size): a short settings page (`workflows/quick_sheet.rs`), then the engine alone on a worker
  thread (`workflows/quick_jobs.rs`, cancellable). Results go beside the first file, named after
  it in the app's language ("{name} (combined).pdf"); a taken name gets " (2)" via `create_new`,
  so nothing is overwritten and the sources are never changed. Split and PDF to images write a new
  folder. "Split or reorder pages" also extracts, reorders or deletes the pages typed
  (`quick_jobs::parse_pages`: "1, 3-5, 6-", odd/even/last/reverse and their Thai words, Thai digits)
  into a new PDF, optionally keeping bookmarks, saving the other pages, one file per page, and
  opening the result; these always ask for their pages. "Use these settings next time" (not for combine/images, whose order must be seen) is kept
  in quick-tools.ron (`QUICK_PREFS_KEY`); "Fine-tune in BailanCraft" falls back to `--quick-task`.
- The Quick Tools cat (`--quick-cat`; Start menu "BailanCraft Quick Tools Cat"; "Show the cat" in
  Quick Tools): `workflows/quick_cat.rs`, a frameless, see-through, always-on-top window without a
  taskbar button. The cat is animated from `assets/quick-cat/poses.png`: 13 poses (`Pose`, one
  row each) of 6 frames played at 6 a second (asleep 2, `SLEEP_FPS`), in 198×117 cells with the cat standing on the same
  spot (`ANCHOR`). `Mood` picks the pose: resting on its back or sitting, now and then a stretch,
  side, front or grumpy pose; waving when pointed at; wondering at dragged files (startled when no
  job takes them); peeking while the menu is open; joy when a job starts; asleep after 90 s alone,
  holding still (no redraws) 10 min later; turning its back for a second when put away. Between
  frames `motion` moves the drawn cell (a textured mesh about the feet): every pose breathes, Joy
  hops, Startled jumps and trembles, Wave rocks, Wonder tilts, Grumpy huffs, Stretch lengthens,
  Back shrinks and fades; pointed at, it perks up a little; a new pose fades the old frame out
  over 0.15 s. Redrawn at 30 a second while awake, 12 asleep. The
  poses were cut from the owner's ChatGPT pose sheet (contributor-original) by
  `../BailanCraft-test/quick-cat-source/cutter` (`cargo run --release -- <sheet.webp>
  <poses.png>`; row cuts and column middles are constants there; prints the cell and anchor).
  There is no button: a click on the cat (pointed at, a one-line hint along the window's top says so, `paint_hint`, not a tooltip, which would cover the cat; its accessible name is "Quick Tools menu") opens a
  menu in a viewport of its own: eight jobs,
  All Quick Tools, Open BailanCraft, "Start the cat with Windows" (`HKCU\…\Run` value
  "BailanCraft Quick Tools Cat"), Put the cat away. Files dropped on it narrow the menu to the jobs
  taking them. Jobs finishing in Quick Tools start `--quick-tools --quick-task <job> <files>`
  (Quick Tools opens on the job), the others `--new-window --quick-task`. One cat per session
  (`single_instance::cat_lock`); its place is kept in quick-cat.ron.

## Updates (unsigned builds)
- craft-update self-installs only when this exe and the new one carry the same Authenticode
  publisher. Until releases are signed, `ui-egui/src/platform/manual_update.rs` takes over for an
  unsigned copy: same prompt, Update downloads the release's `-windows-x64.msi` (checked against
  the SHA-256 GitHub publishes as the asset `digest`), runs `msiexec /i` and closes the app;
  portable copies get Download (the zip in the browser). Try it with
  `BAILANCRAFT_PRETEND_VERSION=0.18.1`. A signed copy keeps craft-update's own flow.
