//! BailanCraft: the Quick Tools cat (`--quick-cat`, the "BailanCraft Quick Tools Cat" shortcut).
//! A calico cat in a small window of its own, without a frame, above the other windows. A click
//! on it opens a menu of the everyday jobs (pointed at, it says so);
//! files dropped on it open the menu for those files. Dragging moves it, and it keeps its place.
//!
//! A job asks for its files here, then starts the job like the Quick Tools window does: one that
//! finishes in that window opens it on the job (`--quick-tools --quick-task <job> <files…>`), the
//! others open BailanCraft on the files (`--new-window --quick-task …`). The cat does no work of
//! its own, so it stays light while it waits.
//!
//! The cat moves: thirteen poses of six frames each ([`Pose`]), chosen by what is going on
//! ([`Mood`]): it rests sitting or on its back, stretches or rolls over now and then, waves when
//! pointed at, wonders at files dragged over it (or is startled when no job takes them), peeks
//! while its menu is open, jumps for joy when a job starts, falls asleep when left alone, and
//! turns its back to leave when put away.
//!
//! The pictures are contributor-original (assets/quick-cat, see its LICENSE.txt).

use std::path::PathBuf;

use egui::{Color32, CornerRadius, Rect, Sense, Stroke, Vec2, pos2, vec2};

use super::quick_tools::QuickTask;
use crate::PdfCraftApp;
use crate::theme::{self, Tokens};

/// The cat's poses: [`FRAMES`] frames of each [`Pose`] in a row, one row per pose, in cells of
/// [`CELL`] pixels with a transparent background. Cut from the owner's pose sheet so the cat
/// stands on the same spot ([`ANCHOR`]) in every cell.
pub const POSES_PNG: &[u8] = include_bytes!("../../../../assets/quick-cat/poses.png");

/// One frame's cell in [`POSES_PNG`], in pixels.
const CELL: [f32; 2] = [198.0, 117.0];

/// Where the cat stands in its cell (the bottom middle of its body), in pixels.
const ANCHOR: [f32; 2] = [100.0, 110.0];

/// Frames of each pose, and how many it shows a second.
const FRAMES: usize = 6;
const FPS: f64 = 6.0;
/// Asleep, its frames go round slowly: two a second, three seconds a round.
const SLEEP_FPS: f64 = 2.0;

/// One run through a pose's frames, in seconds.
const ROUND: f64 = FRAMES as f64 / FPS;

/// Kept in the cat's settings file (quick-cat.ron) once its window has a place of its own.
pub const QUICK_CAT_PLACED_KEY: &str = "quick-cat-placed";

/// The cat's window, in points: a cell at a little under its own size, with a little room above
/// it for the cat to hop and stretch.
pub const WINDOW: [f32; 2] = [190.0, 120.0];

/// The room above the cat, in points.
const TOP: f32 = 10.0;

/// A pose: its row in [`POSES_PNG`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pose {
    /// On its back, showing its belly (resting).
    Belly,
    /// Sitting, smiling (resting; also while pointed at, after waving).
    Sit,
    /// Peeking over the bottom edge (its menu is open).
    Peek,
    /// A stretch, ending up standing.
    Stretch,
    /// Asleep (left alone).
    Sleep,
    /// Waving hello (pointed at).
    Wave,
    /// Wondering (files dragged over it that a job takes).
    Wonder,
    /// Grumpy, now and then.
    Grumpy,
    /// Startled (files dragged over it that no job takes).
    Startled,
    /// Jumping for joy (a job started).
    Joy,
    /// Lying on its side, now and then.
    Side,
    /// Lying on its front, now and then.
    Prone,
    /// Its back turned, walking away (put away).
    Back,
}

impl Pose {
    pub const ALL: [Pose; 13] = [
        Pose::Belly,
        Pose::Sit,
        Pose::Peek,
        Pose::Stretch,
        Pose::Sleep,
        Pose::Wave,
        Pose::Wonder,
        Pose::Grumpy,
        Pose::Startled,
        Pose::Joy,
        Pose::Side,
        Pose::Prone,
        Pose::Back,
    ];

    fn row(self) -> usize {
        self as usize
    }

    /// Frames a second.
    fn fps(self) -> f64 {
        if self == Pose::Sleep { SLEEP_FPS } else { FPS }
    }
}

/// Resting poses last this long, in seconds, before the cat does something else.
const REST: (f64, f64) = (8.0, 16.0);
/// Left alone (not pointed at, no menu, no files) this long, it falls asleep.
const SLEEP_AFTER: f64 = 90.0;
/// Asleep this much longer, it holds still: the window stops redrawing until something happens.
const STILL_AFTER: f64 = 600.0;
/// It waves this long when first pointed at, then sits.
const WAVE_FOR: f64 = 2.0;
/// It jumps for joy this long when a job starts.
const JOY_FOR: f64 = 2.0;

/// While the cat moves between frames it is redrawn this often (seconds); asleep, less often.
const MOTION_STEP: f64 = 1.0 / 30.0;
const SLEEP_STEP: f64 = 1.0 / 12.0;
/// A change of pose fades the old frame out behind the new one over this long.
const FADE: f64 = 0.15;

/// How a frame is moved as it is drawn, about the spot the cat stands on: shifted (cell pixels,
/// up is negative), stretched, turned (radians) and faded.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Motion {
    pub offset: Vec2,
    pub scale: Vec2,
    pub angle: f32,
    pub alpha: f32,
}

impl Motion {
    pub const STILL: Motion = Motion { offset: Vec2::ZERO, scale: Vec2::splat(1.0), angle: 0.0, alpha: 1.0 };
}

/// The movement drawn over a pose's frames, so the cat moves smoothly between them: `age`
/// seconds into the pose, `now` the clock (for movement that goes on across poses), `perk` how
/// much it is pointed at (0 to 1). Every pose breathes; some hop, sway, shake or walk off.
pub fn motion(pose: Pose, age: f64, now: f64, perk: f32) -> Motion {
    use std::f64::consts::{PI, TAU};
    let cycle = |period: f64| (now * TAU / period).sin() as f32;
    let breathe = |depth: f32, period: f64| {
        let b = depth * cycle(period);
        vec2(1.0 - b * 0.5, 1.0 + b)
    };
    let mut m = Motion::STILL;
    match pose {
        Pose::Belly | Pose::Sit | Pose::Side | Pose::Prone => m.scale = breathe(0.016, 2.6),
        Pose::Sleep => m.scale = breathe(0.028, 4.5),
        Pose::Peek => {
            m.scale = breathe(0.01, 2.0);
            m.offset.y = 1.5 * cycle(1.4);
        }
        // Rocks with the paw.
        Pose::Wave => {
            m.scale = breathe(0.01, 2.0);
            m.angle = 0.045 * cycle(0.9);
        }
        // Tilts, wondering.
        Pose::Wonder => m.angle = 0.06 * cycle(1.8),
        // Hops twice a second, squashing as it lands.
        Pose::Joy => {
            let hop = (age * PI / 0.5).sin().abs() as f32;
            m.offset.y = -9.0 * hop;
            let land = ((0.25 - hop) / 0.25).max(0.0);
            m.scale = vec2(1.0 + 0.05 * land, 1.0 - 0.06 * land);
        }
        // Jumps once, then trembles a moment.
        Pose::Startled => {
            m.offset.y = -10.0 * (PI * (age / 0.3).min(1.0)).sin() as f32;
            m.offset.x = 1.5 * (age * 55.0).sin() as f32 * (-age / 0.4).exp() as f32;
        }
        // A huff every second.
        Pose::Grumpy => {
            let k = age % 1.0;
            if k < 0.16 {
                m.offset.x = 1.3 * (k * 80.0).sin() as f32;
            }
            m.scale = breathe(0.02, 1.0);
        }
        // Lengthens as it stretches.
        Pose::Stretch => {
            let k = (age / ROUND).min(1.0) as f32;
            let k = k * k * (3.0 - 2.0 * k);
            m.scale = vec2(1.0 + 0.04 * k, 1.0 - 0.02 * k);
        }
        // Walks off: smaller, a little higher, fading out.
        Pose::Back => {
            let k = (age / ROUND).min(1.0) as f32;
            m.scale = Vec2::splat(1.0 - 0.18 * k);
            m.offset.y = -5.0 * k;
            m.alpha = 1.0 - k * k;
        }
    }
    // Pointed at, it perks up a little.
    m.scale *= 1.0 + 0.035 * perk.clamp(0.0, 1.0);
    m
}

/// What the cat can see this frame.
#[derive(Clone, Copy, Debug, Default)]
pub struct Signals {
    /// The pointer is on it.
    pub hovered: bool,
    /// Files are being dragged over it: whether one of its jobs takes them.
    pub files: Option<bool>,
    /// Its menu is open.
    pub menu: bool,
}

/// Which pose the cat is in, and since when.
#[derive(Clone, Debug)]
pub struct Mood {
    pose: Pose,
    since: f64,
    /// The resting pose, until when, and a pose played once in between (until when).
    rest: Pose,
    rest_until: f64,
    extra: Option<(Pose, f64)>,
    /// When something last happened (pointed at, files, menu, a job).
    active_at: f64,
    hover_since: Option<f64>,
    joy_until: f64,
    leaving: Option<f64>,
    rng: u64,
    /// The frame shown last, and the pose and frame shown before the latest change (fading out).
    shown: usize,
    before: Option<(Pose, usize)>,
    /// How much it perks up at being pointed at, eased from 0 to 1, as of `last`.
    perk: f32,
    last: f64,
}

impl Mood {
    pub fn new(now: f64, seed: u64) -> Self {
        Self {
            pose: Pose::Belly,
            since: now,
            rest: Pose::Belly,
            rest_until: now + REST.0,
            extra: None,
            active_at: now,
            hover_since: None,
            joy_until: f64::NEG_INFINITY,
            leaving: None,
            rng: seed | 1,
            shown: 0,
            before: None,
            perk: 0.0,
            last: now,
        }
    }

    /// Seconds since the pose began.
    pub fn age(&self, now: f64) -> f64 {
        (now - self.since).max(0.0)
    }

    /// How much it perks up at being pointed at (0 to 1).
    pub fn perk(&self) -> f32 {
        self.perk
    }

    /// The frame it changed from, fading out behind the new pose: its pose, frame and opacity.
    pub fn fading(&self, now: f64) -> Option<(Pose, usize, f32)> {
        let k = self.age(now) / FADE;
        self.before.filter(|_| k < 1.0).map(|(pose, frame)| (pose, frame, (1.0 - k) as f32))
    }

    /// A job started: jump for joy.
    pub fn cheer(&mut self, now: f64) {
        self.joy_until = now + JOY_FOR;
        self.active_at = now;
    }

    /// Put away: turn and walk off, then [`Mood::gone`].
    pub fn leave(&mut self, now: f64) {
        self.leaving.get_or_insert(now);
    }

    /// The walk away has played through.
    pub fn gone(&self, now: f64) -> bool {
        self.leaving.is_some_and(|t| now - t >= ROUND)
    }

    /// The pose and frame to show at `now`, and how long until the next frame (none while it
    /// holds still).
    pub fn update(&mut self, now: f64, seen: Signals) -> (Pose, usize, Option<f64>) {
        if seen.hovered || seen.files.is_some() || seen.menu {
            self.active_at = now;
        }
        self.hover_since = if seen.hovered { Some(self.hover_since.unwrap_or(now)) } else { None };
        // Perking up eases in and out over about a fifth of a second.
        let target = if seen.hovered { 1.0 } else { 0.0 };
        let ease = ((now - self.last).clamp(0.0, 0.05) * 12.0) as f32;
        self.perk += (target - self.perk) * ease;
        self.last = now;
        let want = if self.leaving.is_some() {
            Pose::Back
        } else if now < self.joy_until {
            Pose::Joy
        } else if let Some(takes) = seen.files {
            if takes { Pose::Wonder } else { Pose::Startled }
        } else if seen.menu {
            Pose::Peek
        } else if let Some(since) = self.hover_since {
            if now - since < WAVE_FOR { Pose::Wave } else { Pose::Sit }
        } else if now - self.active_at >= SLEEP_AFTER {
            Pose::Sleep
        } else {
            self.resting(now)
        };
        if want != self.pose {
            self.before = Some((self.pose, self.shown));
            self.pose = want;
            // The walk away is timed from being put away, so it ends when [`Mood::gone`] says.
            self.since = if want == Pose::Back { self.leaving.unwrap_or(now) } else { now };
        }
        if self.pose == Pose::Sleep && now - self.active_at >= SLEEP_AFTER + STILL_AFTER {
            self.shown = 0;
            return (Pose::Sleep, 0, None);
        }
        let fps = self.pose.fps();
        let step = (self.age(now) * fps).floor();
        // Walking away plays once and stays on its last frame; the rest go round.
        let frame = if self.pose == Pose::Back { (step as usize).min(FRAMES - 1) } else { step as usize % FRAMES };
        self.shown = frame;
        // Between frames the cat keeps moving (`motion`): redrawn smoothly, more slowly asleep.
        let smooth = if self.pose == Pose::Sleep { SLEEP_STEP } else { MOTION_STEP };
        let wait = ((step + 1.0) / fps - self.age(now)).clamp(0.01, smooth);
        (self.pose, frame, Some(wait))
    }

    /// The resting pose now, with now and then something else played in between.
    fn resting(&mut self, now: f64) -> Pose {
        if let Some((pose, until)) = self.extra {
            if now < until {
                return pose;
            }
            self.extra = None;
            self.rest = if self.random().is_multiple_of(2) { Pose::Sit } else { Pose::Belly };
            self.rest_until = now + self.between(REST);
        }
        if now >= self.rest_until {
            let extra = match self.random() % 20 {
                0..=9 => Some((Pose::Stretch, ROUND)),
                10..=12 => Some((Pose::Side, 3.0 * ROUND)),
                13..=15 => Some((Pose::Prone, 3.0 * ROUND)),
                16 | 17 => Some((Pose::Grumpy, 2.0 * ROUND)),
                _ => None,
            };
            match extra {
                Some((pose, length)) => {
                    self.extra = Some((pose, now + length));
                    return pose;
                }
                None => {
                    self.rest = if self.rest == Pose::Sit { Pose::Belly } else { Pose::Sit };
                    self.rest_until = now + self.between(REST);
                }
            }
        }
        self.rest
    }

    /// xorshift64: enough to vary the cat, no dependency.
    fn random(&mut self) -> u64 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng = x;
        x
    }

    fn between(&mut self, (low, high): (f64, f64)) -> f64 {
        low + (high - low) * (self.random() % 1000) as f64 / 1000.0
    }
}

/// The jobs its menu offers, the ones finishing in Quick Tools first.
pub const JOBS: [QuickTask; 8] = [
    QuickTask::Combine,
    QuickTask::Split,
    QuickTask::Compress,
    QuickTask::Ocr,
    QuickTask::ImagesToPdf,
    QuickTask::PdfToImages,
    QuickTask::FillSign,
    QuickTask::Stamp,
];

/// The menu's width, in points.
const MENU_WIDTH: f32 = 270.0;

/// The cat's state.
#[derive(Default)]
pub struct Cat {
    /// Whether its menu is showing.
    pub menu: bool,
    /// Files dropped on the cat, for the job picked next.
    pub files: Vec<PathBuf>,
    /// Whether the window has been put in the screen's corner (or was found where it was left).
    pub placed: bool,
    texture: Option<egui::TextureHandle>,
    /// Its pose; made on the first frame, when the time is known.
    mood: Option<Mood>,
    /// The time of the frame last drawn (egui's clock, in seconds).
    now: f64,
    /// The menu has had the keyboard: losing it afterwards closes the menu.
    menu_focused: bool,
    /// When the menu last closed by losing the keyboard, so the click on the cat that took it
    /// doesn't open it again at once.
    closed_at: Option<f64>,
    /// Whether BailanCraft starts the cat when Windows starts, read when the menu opens.
    starts_with_windows: Option<bool>,
    /// When the window's frame was last looked at (`without_frame`).
    frame_checked_at: Option<f64>,
}

/// What the menu asked for.
enum Pick {
    Job(QuickTask),
    QuickTools,
    OpenApp,
    StartWithWindows(bool),
    Close,
}

impl PdfCraftApp {
    /// Show the Quick Tools cat instead of documents (`--quick-cat`).
    pub fn set_quick_cat(&mut self, placed: bool) {
        self.quick_tools = true;
        self.quick_cat = Some(Cat { placed, ..Cat::default() });
    }

    pub fn quick_cat_showing(&self) -> bool {
        self.quick_cat.is_some()
    }

    /// Whether the cat's menu is showing, and the files dropped on it.
    pub fn quick_cat_menu(&self) -> Option<&[PathBuf]> {
        self.quick_cat.as_ref().filter(|c| c.menu).map(|c| c.files.as_slice())
    }

    /// The cat's pose, once it has been drawn.
    pub fn quick_cat_pose(&self) -> Option<Pose> {
        self.quick_cat.as_ref().and_then(|c| c.mood.as_ref()).map(|m| m.pose)
    }

    /// The cat starts a job on `paths`: in the Quick Tools window when it finishes there, else in
    /// BailanCraft.
    pub(crate) fn cat_files_chosen(&mut self, task: QuickTask, paths: &[PathBuf]) {
        self.cat_cheers();
        if !task.finishes_here() {
            self.launch_quick_task(task, paths);
            return;
        }
        let mut args = vec!["--quick-tools".to_string(), "--quick-task".to_string(), task.id().to_string()];
        args.extend(task.arguments(paths).into_iter().skip(3));
        if args.len() > 3 {
            self.launch_bailancraft(args);
        }
    }

    /// Something was started from the cat: it jumps for joy.
    fn cat_cheers(&mut self) {
        if let Some(cat) = self.quick_cat.as_mut() {
            let now = cat.now;
            if let Some(mood) = cat.mood.as_mut() {
                mood.cheer(now);
            }
        }
    }
}

/// The jobs for `files`: all of them with none, else those taking one of them.
pub fn jobs_for(files: &[PathBuf]) -> Vec<QuickTask> {
    JOBS.into_iter().filter(|t| files.is_empty() || files.iter().any(|p| t.takes(p))).collect()
}

/// The cat, which fills its window.
pub(crate) fn show(app: &mut PdfCraftApp, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let now = ctx.input(|i| i.time);
    let dropped: Vec<PathBuf> =
        ui.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect());
    let dragged: Option<Vec<PathBuf>> =
        ui.input(|i| (!i.raw.hovered_files.is_empty()).then(|| i.raw.hovered_files.iter().filter_map(|f| f.path.clone()).collect()));
    // Files whose names the system doesn't give while they're dragged are taken to suit a job.
    let files_suit = dragged.map(|paths| paths.is_empty() || !jobs_for(&paths).is_empty());
    let Some(cat) = app.quick_cat.as_mut() else { return };
    cat.now = now;
    if !cat.placed {
        cat.placed = put_in_corner(&ctx);
    }
    // Windows keeps a caption style on a window without decorations, and draws a faint frame
    // around it; looked at again now and then in case the window is restyled.
    if cat.frame_checked_at.is_none_or(|at| now - at > 2.0) {
        cat.frame_checked_at = Some(now);
        without_frame();
        // A size kept from an older cat (quick-cat.ron keeps the window's) gives way to this one's,
        // the window's bottom right corner staying where it was (on the screen it was on: the
        // old window was narrower, so the new one grows to the left).
        if let Some(inner) = ctx.input(|i| i.viewport().inner_rect)
            && (inner.size() - Vec2::from(WINDOW)).abs().max_elem() > 1.0
        {
            let size = Vec2::from(WINDOW);
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(inner.max - size));
        }
    }
    let texture = cat.texture.get_or_insert_with(|| load(&ctx)).clone();
    let area = ui.max_rect();
    // A cell keeps its shape, the cat standing a little above the window's bottom edge. The cat
    // itself is the button: a click or files dropped on it open the menu.
    let scale = ((area.width() - 4.0) / CELL[0]).min((area.height() - TOP) / CELL[1]).max(0.1);
    let feet = pos2(area.center().x, area.bottom() - 3.0);
    let cell = Rect::from_min_size(feet - vec2(ANCHOR[0], ANCHOR[1]) * scale, vec2(CELL[0], CELL[1]) * scale);
    let body = ui.interact(cell, ui.scope_id().with("quick-cat"), Sense::click_and_drag());
    let label = tl!("Quick Tools menu");
    body.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    let body = theme::hand(body);
    let seen = Signals { hovered: body.hovered(), files: files_suit, menu: cat.menu };
    let mood = cat.mood.get_or_insert_with(|| Mood::new(now, u64::from(std::process::id()).rotate_left(32) ^ now.to_bits()));
    let (pose, frame, wait) = mood.update(now, seen);
    // Holding still asleep, it doesn't breathe either: nothing is redrawn.
    let moving = |m: Motion| if wait.is_some() { m } else { Motion::STILL };
    if let Some((before, before_frame, alpha)) = mood.fading(now) {
        let m = moving(motion(before, 10.0, now, mood.perk()));
        paint_frame(ui.painter(), texture.id(), feet, scale, before, before_frame, Motion { alpha: m.alpha * alpha, ..m });
    }
    paint_frame(ui.painter(), texture.id(), feet, scale, pose, frame, moving(motion(pose, mood.age(now), now, mood.perk())));
    // Pointed at, it says what a click does, in a line along the window's top (a tooltip would
    // sit under the pointer, over the cat).
    if body.hovered() && !cat.menu {
        paint_hint(ui, area, tl!("Click for the menu, or drop files on the cat"));
    }
    if mood.gone(now) {
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }
    if let Some(Ok(wait)) = wait.map(std::time::Duration::try_from_secs_f64) {
        ctx.request_repaint_after(wait);
    }
    if body.drag_started() {
        ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
    }
    let recently_closed = cat.closed_at.is_some_and(|t| now - t < 0.4);
    if (body.clicked() || body.secondary_clicked()) && !recently_closed {
        if cat.menu {
            cat.menu = false;
        } else {
            open_menu(cat, Vec::new());
        }
    }
    if !dropped.is_empty() {
        open_menu(cat, dropped);
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    }
    if !cat.menu {
        return;
    }
    let Some(pick) = menu(&ctx, cat, now) else { return };
    let files = std::mem::take(&mut cat.files);
    cat.menu = false;
    match pick {
        Pick::Job(task) if files.is_empty() => {
            #[cfg(not(target_arch = "wasm32"))]
            app.pick_for_quick_task(task);
        }
        Pick::Job(task) => app.cat_files_chosen(task, &files),
        Pick::QuickTools => {
            app.cat_cheers();
            app.launch_bailancraft(vec!["--quick-tools".to_string()]);
        }
        Pick::OpenApp => {
            app.cat_cheers();
            app.launch_bailancraft(vec!["--new-window".to_string()]);
        }
        Pick::StartWithWindows(on) => {
            if let Err(e) = start_with_windows(on) {
                log::warn!("quick cat: couldn't change starting with Windows: {e}");
            }
        }
        // It turns and walks off first; the window closes once that has played (above).
        Pick::Close => {
            if let Some(mood) = app.quick_cat.as_mut().and_then(|c| c.mood.as_mut()) {
                mood.leave(now);
            }
            ctx.request_repaint();
        }
    }
}

fn open_menu(cat: &mut Cat, files: Vec<PathBuf>) {
    cat.menu = true;
    cat.files = files;
    cat.menu_focused = false;
    cat.starts_with_windows = starts_with_windows();
}

/// One frame of `pose`, its cat standing on `feet`, `scale` points to a pixel, moved by `m`.
fn paint_frame(painter: &egui::Painter, texture: egui::TextureId, feet: egui::Pos2, scale: f32, pose: Pose, frame: usize, m: Motion) {
    let alpha = m.alpha.clamp(0.0, 1.0);
    if alpha <= 0.0 {
        return;
    }
    let (rows, frames) = (Pose::ALL.len() as f32, FRAMES as f32);
    let uv = Rect::from_min_size(pos2(frame as f32 / frames, pose.row() as f32 / rows), vec2(1.0 / frames, 1.0 / rows));
    let (sin, cos) = m.angle.sin_cos();
    // The cell's corners about the spot the cat stands on, in pixels, then moved and placed.
    let place = |x: f32, y: f32| {
        let p = vec2((x - ANCHOR[0]) * m.scale.x, (y - ANCHOR[1]) * m.scale.y);
        feet + (vec2(p.x * cos - p.y * sin, p.x * sin + p.y * cos) + m.offset) * scale
    };
    let mut mesh = egui::Mesh::with_texture(texture);
    let colour = Color32::WHITE.gamma_multiply(alpha);
    for (x, y, u, v) in [
        (0.0, 0.0, uv.left(), uv.top()),
        (CELL[0], 0.0, uv.right(), uv.top()),
        (CELL[0], CELL[1], uv.right(), uv.bottom()),
        (0.0, CELL[1], uv.left(), uv.bottom()),
    ] {
        mesh.vertices.push(egui::epaint::Vertex { pos: place(x, y), uv: pos2(u, v), color: colour });
    }
    mesh.indices.extend([0, 1, 2, 0, 2, 3]);
    painter.add(egui::Shape::mesh(mesh));
}

/// Quick Tools' "Show the cat" button: a pill like `widgets::pill_button`, with the cat sitting
/// at its start.
pub(crate) fn show_cat_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    const ICON: f32 = 22.0;
    let t = Tokens::get(ui.ctx());
    let galley = crate::bidi::layout_ui(ui, label.to_owned(), theme::medium(12.5), t.text);
    let icon = icon_texture(ui.ctx());
    let icon_size = icon.as_ref().map_or(Vec2::ZERO, |tex| {
        let [w, h] = tex.size();
        vec2(w as f32 * ICON / h.max(1) as f32, ICON)
    });
    let gap = if icon.is_some() { 5.0 } else { 0.0 };
    let content = icon_size.x + gap + galley.size().x;
    let (rect, resp) = ui.allocate_exact_size(vec2(content + 26.0, 28.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
    let press = theme::Press::track(ui, &resp);
    let painter = ui.painter();
    painter.rect(rect, CornerRadius::same(14), press.fill(t.card, t.hover, t.pressed), Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
    let body = rect.translate(press.offset());
    let left = body.center().x - content / 2.0;
    if let Some(tex) = &icon {
        let at = Rect::from_min_size(pos2(left, body.center().y - ICON / 2.0 - 0.5), icon_size);
        painter.image(tex.id(), at, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    }
    painter.galley(pos2(left + icon_size.x + gap, body.center().y - galley.size().y / 2.0), galley, t.text);
    theme::hand(resp)
}

/// The sitting cat for [`show_cat_button`], made once per window; none if the poses can't be read.
fn icon_texture(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let id = egui::Id::unique("bailancraft-quick-cat-icon");
    if let Some(made) = ctx.data(|d| d.get_temp::<Option<egui::TextureHandle>>(id)) {
        return made;
    }
    // Mipmapped: the picture is drawn at a fraction of its size.
    let options = egui::TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..egui::TextureOptions::LINEAR };
    let made = sitting_cat().map(|image| ctx.load_texture("bailancraft-quick-cat-icon", image, options));
    ctx.data_mut(|d| d.insert_temp(id, made.clone()));
    made
}

/// The first frame of [`Pose::Sit`], cut to the cat.
fn sitting_cat() -> Option<egui::ColorImage> {
    let poses = decode(POSES_PNG)?;
    let [cw, ch] = CELL.map(|v| v as usize);
    let (x0, y0, stride) = (0, Pose::Sit.row().checked_mul(ch)?, poses.size[0]);
    let at = |x: usize, y: usize| poses.pixels.get((y0 + y).checked_mul(stride)?.checked_add(x0 + x)?).copied();
    let (mut left, mut top, mut right, mut bottom) = (usize::MAX, usize::MAX, 0, 0);
    for y in 0..ch {
        for x in 0..cw {
            if at(x, y)?.a() > 0 {
                (left, top, right, bottom) = (left.min(x), top.min(y), right.max(x), bottom.max(y));
            }
        }
    }
    if left > right || top > bottom {
        return None;
    }
    let pixels = (top..=bottom).flat_map(|y| (left..=right).map(move |x| (x, y))).map(|(x, y)| at(x, y)).collect::<Option<Vec<_>>>()?;
    Some(egui::ColorImage::new([right - left + 1, bottom - top + 1], pixels))
}

/// The hint above the cat: small text on a card along the window's top, wrapped if it is wider.
fn paint_hint(ui: &egui::Ui, area: Rect, text: &str) {
    let t = Tokens::get(ui.ctx());
    let (pad_x, pad_y) = (6.0, 3.0);
    let galley = ui.painter().layout(text.to_owned(), theme::regular(11.0), t.text, (area.width() - 4.0 - 2.0 * pad_x).max(10.0));
    let size = galley.size() + vec2(2.0 * pad_x, 2.0 * pad_y);
    let card = Rect::from_min_size(pos2(area.center().x - size.x / 2.0, area.top() + 2.0), size);
    let painter = ui.painter();
    painter.rect(card, CornerRadius::same(5), t.card.gamma_multiply(0.96), Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
    painter.galley(card.min + vec2(pad_x, pad_y), galley, t.text);
}

/// The menu, in a window of its own beside the cat. `None` until something is picked.
fn menu(ctx: &egui::Context, cat: &mut Cat, now: f64) -> Option<Pick> {
    let jobs = jobs_for(&cat.files);
    let rows = jobs.len().max(1) as f32;
    let height = 58.0 + rows * 34.0 + 3.0 * 30.0 + if cat.starts_with_windows.is_some() { 30.0 } else { 0.0 } + 16.0;
    let size = vec2(MENU_WIDTH, height);
    let builder = egui::ViewportBuilder::default()
        .with_title(tl!("BailanCraft Quick Tools"))
        .with_decorations(false)
        .with_always_on_top()
        .with_taskbar(false)
        .with_resizable(false)
        .with_inner_size(size);
    let builder = match menu_place(ctx, size) {
        Some(at) => builder.with_position(at),
        None => builder,
    };
    let files = cat.files.clone();
    let starts = cat.starts_with_windows;
    let (pick, focused, escape) = ctx.show_viewport_immediate(egui::ViewportId::from_hash_of("bailancraft-quick-cat-menu"), builder, |ui, class| {
        let t = Tokens::get(ui.ctx());
        let mut pick = None;
        let frame = egui::Frame::new().fill(t.panel).stroke(Stroke::new(1.0, t.border)).inner_margin(egui::Margin::same(8));
        let mut body = |ui: &mut egui::Ui| menu_body(ui, &files, &jobs, starts, &mut pick);
        if class == egui::ViewportClass::EmbeddedWindow {
            body(ui);
        } else {
            egui::CentralPanel::default().frame(frame).show(ui, |ui| body(ui));
        }
        let focused = ui.input(|i| i.viewport().focused);
        let escape = ui.input(|i| i.key_pressed(egui::Key::Escape) || i.viewport().close_requested());
        (pick, focused, escape)
    });
    // Clicking anywhere else closes it, like a menu.
    if focused == Some(true) {
        cat.menu_focused = true;
    } else if focused == Some(false) && cat.menu_focused {
        cat.menu = false;
        cat.closed_at = Some(now);
    }
    if escape {
        cat.menu = false;
    }
    pick
}

/// Where the menu goes on the screen: beside the cat on the side with room, its bottom level with
/// the cat's, kept on the screen.
fn menu_place(ctx: &egui::Context, size: Vec2) -> Option<egui::Pos2> {
    let (outer, monitor) = ctx.input(|i| (i.viewport().outer_rect, i.viewport().monitor_size));
    let outer = outer?;
    let left = outer.left() - size.x - 6.0;
    let x = if left >= 0.0 { left } else { outer.right() + 6.0 };
    let mut y = outer.bottom() - size.y;
    if let Some(m) = monitor {
        y = y.min(m.y - size.y);
    }
    Some(pos2(x, y.max(0.0)))
}

fn menu_body(ui: &mut egui::Ui, files: &[PathBuf], jobs: &[QuickTask], starts: Option<bool>, pick: &mut Option<Pick>) {
    let t = Tokens::get(ui.ctx());
    ui.spacing_mut().item_spacing.y = 2.0;
    let title = match files {
        [] => tl!("BailanCraft Quick Tools").to_string(),
        [one] => one.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
        many => tl!("{n} files").replace("{n}", &many.len().to_string()),
    };
    ui.label(egui::RichText::new(title).font(theme::semibold(13.0)).color(t.text));
    let hint = if files.is_empty() {
        tl!("Pick a job, then choose its files")
    } else if jobs.is_empty() {
        tl!("No job here takes these files")
    } else {
        tl!("Pick a job for these files")
    };
    ui.label(egui::RichText::new(hint).font(theme::regular(11.5)).color(t.text_muted));
    ui.add_space(6.0);
    for &task in jobs {
        if row(ui, Some(task), tl!(task.label())).clicked() {
            *pick = Some(Pick::Job(task));
        }
    }
    ui.add_space(4.0);
    ui.separator();
    if row(ui, None, tl!("All Quick Tools…")).clicked() {
        *pick = Some(Pick::QuickTools);
    }
    if row(ui, None, tl!("Open BailanCraft")).clicked() {
        *pick = Some(Pick::OpenApp);
    }
    if let Some(on) = starts {
        let mut checked = on;
        if ui.add(crate::widgets::checkbox(&mut checked, tl!("Start the cat with Windows"))).changed() {
            *pick = Some(Pick::StartWithWindows(checked));
        }
    }
    if row(ui, None, tl!("Put the cat away")).clicked() {
        *pick = Some(Pick::Close);
    }
}

/// One line of the menu, with the job's icon when it has one.
fn row(ui: &mut egui::Ui, task: Option<QuickTask>, label: &str) -> egui::Response {
    let t = Tokens::get(ui.ctx());
    let height = if task.is_some() { 32.0 } else { 28.0 };
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(6), t.hover);
    }
    let mut x = rect.left() + 8.0;
    if let Some(task) = task {
        let icon = Rect::from_center_size(pos2(x + 11.0, rect.center().y), Vec2::splat(22.0));
        egui::Image::new(task.image()).fit_to_exact_size(Vec2::splat(22.0)).paint_at(ui, icon);
        x += 30.0;
        if task.finishes_here() {
            super::quick_sheet::paint_badge(ui.painter(), pos2(rect.right() - 16.0, rect.center().y));
        }
    }
    let galley = ui.painter().layout_no_wrap(label.to_string(), theme::regular(13.0), t.text);
    ui.painter().galley(pos2(x, rect.center().y - galley.size().y / 2.0), galley, t.text);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    theme::hand(resp)
}

/// Put the window in the screen's bottom right corner, above the taskbar. False until the screen's
/// size is known.
fn put_in_corner(ctx: &egui::Context) -> bool {
    let Some(monitor) = ctx.input(|i| i.viewport().monitor_size) else { return false };
    let at = pos2((monitor.x - WINDOW[0] - 24.0).max(0.0), (monitor.y - WINDOW[1] - 64.0).max(0.0));
    ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(at));
    true
}

/// Take the frame Windows 11 draws around the cat's window away: its caption style (which gives
/// it a border) and the top row of pixels kept for a frame that isn't there (shown as a white
/// line). The window is this process's one titled with the app's name; the menu has its own title.
#[cfg(target_os = "windows")]
fn without_frame() {
    use winsafe::{HRGN, HWND, HwndPlace, POINT, RECT, SIZE, co};
    let pid = std::process::id();
    let mut cats = Vec::new();
    let found = winsafe::EnumWindows(|hwnd: HWND| {
        if hwnd.GetWindowThreadProcessId().1 == pid && hwnd.GetWindowText().is_ok_and(|t| t == pdfcraft_engine::brand::NAME) {
            cats.push(hwnd);
        }
        cats.len() < 8
    });
    if found.is_err() {
        return;
    }
    for hwnd in cats {
        let style = hwnd.style();
        if !style.has(co::WS::CAPTION) && !style.has(co::WS::THICKFRAME) {
            continue;
        }
        hwnd.set_style((style & !(co::WS::CAPTION | co::WS::THICKFRAME | co::WS::SYSMENU)) | co::WS::POPUP);
        let flags = co::SWP::NOMOVE | co::SWP::NOSIZE | co::SWP::NOZORDER | co::SWP::NOACTIVATE | co::SWP::FRAMECHANGED;
        let _ = hwnd.SetWindowPos(HwndPlace::None, POINT::default(), SIZE::default(), flags);
        let Ok(outer) = hwnd.GetWindowRect() else { continue };
        let (width, height) = (outer.right.saturating_sub(outer.left), outer.bottom.saturating_sub(outer.top));
        if width <= 0 || height <= 1 {
            continue;
        }
        if let Ok(mut region) = HRGN::CreateRectRgn(RECT { left: 0, top: 1, right: width, bottom: height }) {
            // Once set, the region belongs to the window, which deletes it.
            if hwnd.SetWindowRgn(&region, true).is_ok() {
                let _ = region.leak();
            }
        }
    }
}

#[cfg(not(target_os = "windows"))]
fn without_frame() {}

/// The cat's poses as a texture; an empty one if they can't be read (they always can).
fn load(ctx: &egui::Context) -> egui::TextureHandle {
    let image = decode(POSES_PNG).unwrap_or_else(|| egui::ColorImage::filled([1, 1], Color32::TRANSPARENT));
    ctx.load_texture("bailancraft-quick-cat", image, egui::TextureOptions::LINEAR)
}

/// An 8-bit RGB or RGBA PNG as an image.
fn decode(png_bytes: &[u8]) -> Option<egui::ColorImage> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
    decoder.set_transformations(png::Transformations::EXPAND);
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let (w, h) = (usize::try_from(info.width).ok()?, usize::try_from(info.height).ok()?);
    let pixels = w.checked_mul(h)?;
    let bytes = buf.get(..info.buffer_size())?;
    match (info.color_type, info.bit_depth) {
        (png::ColorType::Rgba, png::BitDepth::Eight) if bytes.len() == pixels.checked_mul(4)? => {
            Some(egui::ColorImage::from_rgba_unmultiplied([w, h], bytes))
        }
        (png::ColorType::Rgb, png::BitDepth::Eight) if bytes.len() == pixels.checked_mul(3)? => Some(egui::ColorImage::from_rgb([w, h], bytes)),
        _ => None,
    }
}

/// The value BailanCraft keeps under `HKCU\…\Run` to start the cat with Windows.
#[cfg(target_os = "windows")]
const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
#[cfg(target_os = "windows")]
const RUN_VALUE: &str = "BailanCraft Quick Tools Cat";

/// Whether the cat starts with Windows; `None` where that can't be chosen.
#[cfg(target_os = "windows")]
fn starts_with_windows() -> Option<bool> {
    use winsafe::{HKEY, co::RRF};
    Some(HKEY::CURRENT_USER.RegGetValue(Some(RUN_KEY), Some(RUN_VALUE), RRF::RT_REG_SZ).is_ok())
}

#[cfg(not(target_os = "windows"))]
fn starts_with_windows() -> Option<bool> {
    None
}

/// Start the cat with Windows (this copy of BailanCraft), or stop doing so.
#[cfg(target_os = "windows")]
fn start_with_windows(on: bool) -> Result<(), String> {
    use winsafe::{HKEY, RegistryValue, co};
    if on {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let command = format!("\"{}\" --quick-cat", exe.display());
        HKEY::CURRENT_USER.RegSetKeyValue(Some(RUN_KEY), Some(RUN_VALUE), RegistryValue::Sz(command)).map_err(|e| e.to_string())
    } else {
        let key = HKEY::CURRENT_USER.RegOpenKeyEx(Some(RUN_KEY), co::REG_OPTION::NoValue, co::KEY::SET_VALUE).map_err(|e| e.to_string())?;
        key.RegDeleteValue(Some(RUN_VALUE)).map_err(|e| e.to_string())
    }
}

#[cfg(not(target_os = "windows"))]
fn start_with_windows(_on: bool) -> Result<(), String> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every cell holds a cat standing on the anchor, with a clear edge so a frame never shows a
    /// sliver of its neighbour.
    #[test]
    fn every_pose_has_six_frames_of_a_cat_on_its_spot() {
        let image = decode(POSES_PNG).expect("the poses decode");
        let [cw, ch] = CELL.map(|v| v as usize);
        assert_eq!(image.size, [cw * FRAMES, ch * Pose::ALL.len()]);
        let alpha = |x: usize, y: usize| image.pixels[y * image.size[0] + x].a();
        for (row, pose) in Pose::ALL.iter().enumerate() {
            assert_eq!(pose.row(), row);
            for frame in 0..FRAMES {
                let (x0, y0) = (frame * cw, row * ch);
                let solid = (0..ch).flat_map(|y| (0..cw).map(move |x| (x, y))).filter(|&(x, y)| alpha(x0 + x, y0 + y) > 200).count();
                assert!(solid > 2000, "{pose:?} frame {frame}: {solid} solid pixels");
                for i in 0..cw {
                    assert_eq!((alpha(x0 + i, y0), alpha(x0 + i, y0 + ch - 1)), (0, 0), "{pose:?} frame {frame}: top or bottom edge");
                }
                for i in 0..ch {
                    assert_eq!((alpha(x0, y0 + i), alpha(x0 + cw - 1, y0 + i)), (0, 0), "{pose:?} frame {frame}: side edge");
                }
                // The cat stands on its spot: solid just above it, clear just below.
                let (ax, ay) = (x0 + ANCHOR[0] as usize, y0 + ANCHOR[1] as usize);
                let above = (ax - 20..=ax + 20).flat_map(|x| (ay - 12..=ay).map(move |y| (x, y))).filter(|&(x, y)| alpha(x, y) > 200).count();
                assert!(above > 0, "{pose:?} frame {frame}: nothing on the spot");
                assert!((ax - 12..=ax + 12).all(|x| alpha(x, ay + 5) < 40), "{pose:?} frame {frame}: something below the spot");
            }
        }
        assert_eq!(decode(b"not a png"), None);
    }

    /// The window leaves room above the tallest pose for it to grow when it breathes or perks up.
    #[test]
    fn the_window_fits_the_tallest_pose() {
        let image = decode(POSES_PNG).expect("the poses decode");
        let [cw, ch] = CELL.map(|v| v as usize);
        let scale = ((WINDOW[0] - 4.0) / CELL[0]).min((WINDOW[1] - TOP) / CELL[1]);
        let top = (0..ch)
            .find(|&y| Pose::ALL.iter().any(|p| (0..cw * FRAMES).any(|x| image.pixels[(p.row() * ch + y) * image.size[0] + x].a() > 100)))
            .expect("a cat");
        let feet = WINDOW[1] - 3.0;
        let grown = 1.016 * 1.035;
        let highest = feet - (ANCHOR[1] - top as f32) * scale * grown;
        assert!(highest >= 1.0, "the cat's top at {highest}");
    }

    /// The "Show the cat" button's picture: the sitting cat, cut close.
    #[test]
    fn the_button_shows_the_sitting_cat_cut_to_size() {
        let cat = sitting_cat().expect("the sitting cat");
        let [w, h] = cat.size;
        assert!((80..=CELL[0] as usize).contains(&w) && (80..=CELL[1] as usize).contains(&h), "{w}x{h}");
        // Cut close: every edge touches the cat.
        let alpha = |x: usize, y: usize| cat.pixels[y * w + x].a();
        assert!((0..w).any(|x| alpha(x, 0) > 0) && (0..w).any(|x| alpha(x, h - 1) > 0));
        assert!((0..h).any(|y| alpha(0, y) > 0) && (0..h).any(|y| alpha(w - 1, y) > 0));
    }

    fn quiet() -> Signals {
        Signals::default()
    }

    #[test]
    fn the_cat_rests_then_now_and_then_does_something_else() {
        let mut mood = Mood::new(0.0, 7);
        assert_eq!(mood.update(0.0, quiet()).0, Pose::Belly);
        // Frames go round at six a second.
        let frames: Vec<usize> = (0..8).map(|i| mood.update(f64::from(i) / FPS + 0.01, quiet()).1).collect();
        assert_eq!(frames, [0, 1, 2, 3, 4, 5, 0, 1]);
        let (_, _, wait) = mood.update(0.5, quiet());
        assert!(wait.is_some_and(|w| w > 0.0 && w <= 1.0 / FPS + 1e-9), "{wait:?}");
        // Over a minute it changes pose, and only to resting or now-and-then poses.
        let seen: std::collections::BTreeSet<_> = (0..600).map(|i| format!("{:?}", mood.update(f64::from(i) / 10.0, quiet()).0)).collect();
        assert!(seen.len() > 1, "{seen:?}");
        assert!(seen.iter().all(|p| ["Belly", "Sit", "Stretch", "Side", "Prone", "Grumpy"].contains(&p.as_str())), "{seen:?}");
    }

    #[test]
    fn the_cat_answers_what_happens_around_it() {
        let mut mood = Mood::new(0.0, 3);
        let hovered = Signals { hovered: true, ..quiet() };
        assert_eq!(mood.update(1.0, hovered).0, Pose::Wave);
        assert_eq!(mood.update(1.0 + WAVE_FOR + 0.1, hovered).0, Pose::Sit, "waves, then sits while pointed at");
        assert_eq!(mood.update(4.0, Signals { files: Some(true), ..quiet() }).0, Pose::Wonder);
        assert_eq!(mood.update(4.1, Signals { files: Some(false), ..quiet() }).0, Pose::Startled);
        assert_eq!(mood.update(5.0, Signals { menu: true, ..quiet() }).0, Pose::Peek);
        mood.cheer(6.0);
        assert_eq!(mood.update(6.1, Signals { menu: true, ..quiet() }).0, Pose::Joy, "joy comes first");
        assert_ne!(mood.update(6.0 + JOY_FOR + 0.1, quiet()).0, Pose::Joy);
        // Left alone it falls asleep, then holds still and stops redrawing.
        let asleep = 6.0 + SLEEP_AFTER + 1.0;
        assert_eq!(mood.update(asleep, quiet()).0, Pose::Sleep);
        // Asleep, the frames go round slowly: two a second.
        let frames: Vec<usize> = (0..8).map(|i| mood.update(asleep + f64::from(i) / 4.0 + 0.01, quiet()).1).collect();
        assert_eq!(frames, [0, 0, 1, 1, 2, 2, 3, 3]);
        assert!(mood.update(asleep + 0.5, quiet()).2.is_some());
        assert_eq!(mood.update(asleep + STILL_AFTER, quiet()), (Pose::Sleep, 0, None));
        // Pointing at it wakes it.
        assert_eq!(mood.update(asleep + STILL_AFTER + 1.0, hovered).0, Pose::Wave);
    }

    /// The movement between frames stays small and finite for every pose at any moment, so the
    /// cat never leaves its window or draws nothing by mistake.
    #[test]
    fn the_cat_moves_gently_between_frames() {
        for pose in Pose::ALL {
            for i in 0..400 {
                let age = f64::from(i) * 0.013;
                for perk in [0.0, 0.5, 1.0] {
                    let m = motion(pose, age, 1000.0 + age, perk);
                    assert!(m.offset.is_finite() && m.scale.is_finite() && m.angle.is_finite() && m.alpha.is_finite(), "{pose:?} at {age}: {m:?}");
                    assert!(m.offset.x.abs() <= 3.0 && (-11.0..=3.0).contains(&m.offset.y), "{pose:?} at {age}: {m:?}");
                    assert!((0.8..=1.1).contains(&m.scale.x) && (0.8..=1.1).contains(&m.scale.y), "{pose:?} at {age}: {m:?}");
                    assert!(m.angle.abs() <= 0.07, "{pose:?} at {age}: {m:?}");
                    if pose != Pose::Back {
                        assert_eq!(m.alpha, 1.0, "{pose:?} at {age}");
                    }
                }
            }
        }
        // Resting, it breathes; jumping for joy, it leaves the ground and comes back down.
        let breaths: Vec<f32> = (0..30).map(|i| motion(Pose::Sit, 0.0, f64::from(i) * 0.1, 0.0).scale.y).collect();
        assert!(breaths.iter().any(|&s| s > 1.01) && breaths.iter().any(|&s| s < 0.99), "{breaths:?}");
        let hops: Vec<f32> = (0..20).map(|i| motion(Pose::Joy, f64::from(i) * 0.05, 0.0, 0.0).offset.y).collect();
        assert!(hops.iter().any(|&y| y < -8.0) && hops.iter().any(|&y| y > -0.5), "{hops:?}");
        // Walking off, it fades out by the end; pointed at, it is a little bigger.
        assert_eq!(motion(Pose::Back, ROUND, 0.0, 0.0).alpha, 0.0);
        assert!(motion(Pose::Sit, 0.0, 0.0, 1.0).scale.x > motion(Pose::Sit, 0.0, 0.0, 0.0).scale.x);
    }

    #[test]
    fn a_new_pose_fades_in_over_the_old_one_and_moves_smoothly() {
        let mut mood = Mood::new(0.0, 9);
        mood.update(0.0, quiet());
        mood.update(0.4, quiet());
        assert_eq!(mood.fading(0.4), None, "nothing to fade before a change");
        let hovered = Signals { hovered: true, ..quiet() };
        assert_eq!(mood.update(1.0, hovered).0, Pose::Wave);
        let (from, frame, alpha) = mood.fading(1.0).expect("the old frame fades");
        assert_eq!((from, frame), (Pose::Belly, 2), "the frame shown at 0.4 s");
        assert!((alpha - 1.0).abs() < 1e-6);
        let (_, _, later) = mood.fading(1.0 + FADE / 2.0).expect("still fading");
        assert!(later < alpha && later > 0.0);
        assert_eq!(mood.fading(1.0 + FADE + 1e-6), None);
        // Perking up eases in while pointed at, and out after.
        let mut perks = vec![mood.perk()];
        for i in 1..=10 {
            mood.update(1.0 + f64::from(i) * 0.03, hovered);
            perks.push(mood.perk());
        }
        assert!(perks.windows(2).all(|w| w[1] >= w[0]) && perks[0] < 0.7 && perks[10] > 0.9, "{perks:?}");
        for i in 0..10 {
            mood.update(2.0 + f64::from(i) * 0.03, quiet());
        }
        assert!(mood.perk() < 0.1, "{}", mood.perk());
        // Awake it is redrawn smoothly; asleep, more slowly.
        let (_, _, wait) = mood.update(2.3, quiet());
        assert!(wait.is_some_and(|w| w <= MOTION_STEP + 1e-9), "{wait:?}");
        let (pose, _, wait) = mood.update(2.0 + SLEEP_AFTER, quiet());
        assert_eq!(pose, Pose::Sleep);
        assert!(wait.is_some_and(|w| w <= SLEEP_STEP + 1e-9 && w > MOTION_STEP), "{wait:?}");
    }

    #[test]
    fn put_away_it_walks_off_once_then_is_gone() {
        let mut mood = Mood::new(0.0, 5);
        mood.update(0.0, quiet());
        mood.leave(10.0);
        assert!(!mood.gone(10.0));
        let frames: Vec<usize> = (0..9)
            .map(|i| {
                let (pose, frame, _) = mood.update(10.0 + f64::from(i) / FPS + 0.01, Signals { hovered: true, menu: true, ..quiet() });
                assert_eq!(pose, Pose::Back);
                frame
            })
            .collect();
        assert_eq!(frames, [0, 1, 2, 3, 4, 5, 5, 5, 5], "plays once and stays turned away");
        assert!(mood.gone(10.0 + ROUND));
    }

    #[test]
    fn dropped_files_narrow_the_menu_to_the_jobs_taking_them() {
        let files = |names: &[&str]| names.iter().map(PathBuf::from).collect::<Vec<_>>();
        assert_eq!(jobs_for(&[]), JOBS);
        assert_eq!(jobs_for(&files(&["scan.JPG", "b.png"])), [QuickTask::ImagesToPdf]);
        assert_eq!(jobs_for(&files(&["a.pdf"])).len(), 7);
        assert!(jobs_for(&files(&["notes.txt"])).is_empty());
    }
}
