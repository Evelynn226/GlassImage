#![windows_subsystem = "windows"]
mod animation;
mod destination;
mod draw;
mod edit;
mod fonts;
mod metadata;
mod save;
mod system;
mod ui;
mod update;
mod windowing;
mod zoom;
use anyhow::{Context, Result};
use draw::{Bitmap, Canvas, Rect};
use glass_codec::{EXT, Photo};
use serde::{Deserialize, Serialize};
use std::{
    env, fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
use tao::{
    dpi::{LogicalSize, PhysicalPosition},
    event::{ElementState, Event, MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy},
    keyboard::KeyCode,
    platform::windows::{IconExtWindows, WindowBuilderExtWindows, WindowExtWindows},
    window::{CursorIcon, Fullscreen, Icon, ResizeDirection, Window, WindowBuilder},
};
use ui::{Act, Hit};
use windows::Win32::{Foundation::HWND, Graphics::Dwm::*};

use windowing::Startup;
use zoom::{Spring, View};
const DEFAULT_FONT: &str = "Microsoft YaHei UI";

#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Options {
    dark: bool,
    glass: bool,
    params: [f32; 5],
    hdr: bool,
    info: bool,
    info_opacity: f32,
    centered: bool,
    ctrl_zoom: bool,
    zoom_percent: u8,
    scroll_tenths: u8,
    maximized_refraction: bool,
    auto_update: bool,
    startup: Startup,
    remember: bool,
    font: String,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            dark: true,
            glass: true,
            params: [65., 64., 60., 34., 93.],
            hdr: true,
            info: true,
            info_opacity: 74.,
            centered: false,
            ctrl_zoom: false,
            zoom_percent: 10,
            scroll_tenths: 10,
            maximized_refraction: true,
            auto_update: true,
            startup: Startup::Normal,
            remember: true,
            font: DEFAULT_FONT.into(),
        }
    }
}

impl Options {
    fn zoom_factor(&self) -> f32 {
        1.0 + f32::from(self.zoom_percent.clamp(1, 50)) / 100.
    }
    fn scroll_factor(&self) -> f32 {
        f32::from(self.scroll_tenths.clamp(1, 30)) / 10.
    }
}

struct Job {
    seq: usize,
    path: PathBuf,
    peak: f32,
    white: f32,
}
struct Picture {
    photo: Photo,
    details: metadata::Details,
    animation: Option<Vec<u8>>,
}
struct Loaded {
    seq: usize,
    files: Vec<PathBuf>,
    result: Result<Picture>,
}
fn extension(p: &Path) -> String {
    p.extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase()
}
fn read_source(path: &Path) -> Result<(Vec<u8>, fs::Metadata)> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = fs::File::open(path)?;
    let file_info = file.metadata()?;
    let size = file_info.len();
    let data = glass_codec::read_input(size, glass_codec::MAX_BYTES, |off, buf| {
        file.seek(SeekFrom::Start(off))?;
        file.read_exact(buf)
    })?;
    Ok((data, file_info))
}
fn read_photo(path: &Path, peak: f32, white: f32) -> Result<Picture> {
    let (data, file_info) = read_source(path)?;
    Ok(Picture {
        photo: glass_codec::load_with_white(&data, &extension(path), peak, white)?,
        details: metadata::read(&data, &file_info),
        animation: glass_codec::animation::candidate(&data).then_some(data),
    })
}
fn worker(proxy: EventLoopProxy<Loaded>, seq: Arc<AtomicUsize>) -> mpsc::Sender<Job> {
    let (tx, rx) = mpsc::channel::<Job>();
    std::thread::spawn(move || {
        while let Ok(mut job) = rx.recv() {
            while let Ok(j) = rx.try_recv() {
                job = j
            }
            let result = std::panic::catch_unwind(|| read_photo(&job.path, job.peak, job.white))
                .unwrap_or_else(|_| Err(anyhow::anyhow!("解码器未能读取这个文件")));
            if seq.load(Ordering::Relaxed) != job.seq {
                continue;
            }
            let mut files = job
                .path
                .parent()
                .and_then(|p| fs::read_dir(p).ok())
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
                .filter(|p| EXT.contains(&extension(p).as_str()) && p.is_file())
                .collect::<Vec<_>>();
            files.sort_by_cached_key(|p| {
                p.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_lowercase()
            });
            if proxy
                .send_event(Loaded {
                    seq: job.seq,
                    files,
                    result,
                })
                .is_err()
            {
                break;
            }
        }
    });
    tx
}
struct App {
    canvas: Canvas,
    win: Window,
    art: Option<Bitmap>,
    logo: Bitmap,
    pic: Option<Bitmap>,
    playback: Option<animation::Playback>,
    opt: Options,
    tx: mpsc::Sender<Job>,
    seq: Arc<AtomicUsize>,
    path: Option<PathBuf>,
    files: Vec<PathBuf>,
    idx: usize,
    details: metadata::Details,
    space: String,
    dims: (f32, f32),
    peak: f32,
    turn: i32,
    editor: Option<edit::Editor>,
    saving: Option<save::Pending>,
    destination: Option<destination::Destination>,
    hdr_image: bool,
    view: View,
    target: View,
    spring: Spring,
    fit: bool,
    auto_size: bool,
    moving: bool,
    last: Instant,
    settings: bool,
    tab: ui::PageTab,
    update: update::Check,
    picker: Option<fonts::Picker>,
    expanded: bool,
    page: usize,
    ctrl: bool,
    full: bool,
    running: bool,
    glass_check: Instant,
    loading: bool,
    previous: Option<Bitmap>,
    loaded_once: bool,
    file_drag: Option<(View, bool)>,
    err: Option<String>,
    exit: bool,
    mouse: (f32, f32),
    drag: bool,
    slide: Option<(ui::Track, Rect)>,
    hits: Vec<Hit>,
    hovered: Instant,
    click: Option<(Instant, (f32, f32))>,
}
impl App {
    fn area(&self) -> Rect {
        let (w, h) = self.dims;
        if self.full {
            Rect(0., 0., w, h)
        } else {
            Rect(
                0.,
                54.,
                w,
                h - if self.editor.is_some() {
                    184.
                } else if self.pic.is_some() || self.previous.is_some() {
                    132.
                } else {
                    54.
                },
            )
        }
    }
    fn ext(&self) -> String {
        self.path
            .as_ref()
            .map(|p| extension(p).to_ascii_uppercase())
            .unwrap_or_default()
    }
    fn size(&self) -> String {
        if self.details.bytes >= 1048576 {
            format!("{:.1} MB", self.details.bytes as f32 / 1048576.)
        } else {
            format!("{:.0} KB", self.details.bytes as f32 / 1024.)
        }
    }
    fn look(&mut self) {
        self.glass_check = Instant::now();
        if !self.opt.glass {
            self.running = false;
        }
        apply_look(self.win.hwnd(), &self.opt);
    }
    fn save(&self) {
        if fs::create_dir_all(system::home()).is_ok()
            && let Ok(v) = serde_json::to_vec(&self.opt)
        {
            let _ = fs::write(system::prefs(), v);
        }
    }
    fn output(&self) -> f32 {
        if self.opt.hdr { self.peak } else { 80. }
    }
    fn load(&mut self, path: PathBuf) {
        let path = std::path::absolute(&path).unwrap_or(path);
        self.path = Some(path.clone());
        self.loading = true;
        if let Some(b) = self.pic.take() {
            self.previous = self
                .playback
                .as_mut()
                .and_then(|p| p.current.take())
                .or(Some(b));
        }
        self.file_drag = None;
        self.playback = None;
        self.editor = None;
        self.err = None;
        self.page = 0;
        self.drag = false;
        self.moving = false;
        self.win.set_title(&format!(
            "{}  ·  GlassImage",
            path.file_name().unwrap_or_default().to_string_lossy()
        ));
        let seq = self.seq.fetch_add(1, Ordering::Relaxed) + 1;
        let _ = self.tx.send(Job {
            seq,
            path,
            peak: self.output(),
            white: self.canvas.white,
        });
    }
    fn loaded(&mut self, l: Loaded) {
        if self.seq.load(Ordering::Relaxed) != l.seq {
            return;
        }
        self.files = l.files;
        self.loading = false;
        self.previous = None;
        self.loaded_once = true;
        self.idx = self
            .files
            .iter()
            .position(|p| Some(p) == self.path.as_ref())
            .unwrap_or(0);
        match l.result.and_then(
            |Picture {
                 photo,
                 details,
                 animation,
             }| {
                self.details = details;
                self.hdr_image = photo.hdr;
                self.space = if photo.hdr {
                    format!(
                        "{} · HDR{}",
                        photo.label,
                        if self.output() > 80. { "" } else { " → SDR" }
                    )
                } else {
                    match &photo.icc_name {
                        Some(name) => format!("{} · {name}", photo.label),
                        None => photo.label.clone(),
                    }
                };
                let bitmap = self.canvas.upload(&photo)?;
                self.playback = animation.and_then(|data| {
                    animation::Playback::start(data, self.output(), self.canvas.white)
                });
                Ok(bitmap)
            },
        ) {
            Ok(b) => {
                if self.opt.startup == Startup::Image && !self.full {
                    windowing::follow(&self.win, (b.w, b.h));
                }
                self.pic = Some(b);
                self.turn = 0;
                self.auto_size = true;
                self.center(true, false)
            }
            Err(e) => self.err = Some(e.to_string()),
        }
    }
    fn center(&mut self, fit: bool, animate: bool) {
        let Some(pic) = &self.pic else { return };
        let (w, h) = if self.turn % 2 == 0 {
            (pic.w, pic.h)
        } else {
            (pic.h, pic.w)
        };
        let r = self.area().inset(if self.full { 0. } else { 14. });
        let z = if fit {
            zoom::fit_scale(
                (w, h),
                (r.2, r.3),
                self.canvas.dpi,
                self.auto_size && self.editor.is_none(),
            )
        } else {
            1. / self.canvas.dpi
        };
        self.target = View { x: 0., y: 0., z };
        self.fit = fit;
        self.spring.reset();
        self.moving = animate;
        if !animate {
            self.view = self.target
        } else {
            self.last = Instant::now()
        }
    }
    fn frame(&self) -> Rect {
        let Some(pic) = &self.pic else {
            return Rect::default();
        };
        let (x, y) = self.area().mid();
        let (w, h) = if self.turn % 2 == 0 {
            (pic.w, pic.h)
        } else {
            (pic.h, pic.w)
        };
        let (w, h) = (w * self.view.z, h * self.view.z);
        Rect(x + self.view.x - w / 2., y + self.view.y - h / 2., w, h)
    }
    fn begin_edit(&mut self) {
        if self.editor.is_some() {
            return;
        }
        let Some(pic) = &self.pic else { return };
        self.editor = Some(edit::Editor::new(pic.w as u32, pic.h as u32, self.turn));
        self.settings = false;
        self.picker = None;
        self.drag = false;
        if self.full {
            self.full = false;
            self.win.set_fullscreen(None);
        }
        self.center(true, false);
    }
    fn export(&mut self, overwrite: bool) -> Result<()> {
        let (Some(editor), Some(path)) = (&self.editor, &self.path) else {
            return Ok(());
        };
        let target = if overwrite {
            anyhow::ensure!(
                save::replaceable(path, self.hdr_image),
                "该格式请另存为新文件，保留原始数据。"
            );
            path.clone()
        } else {
            let target = self
                .destination
                .as_ref()
                .context("未选择保存位置")?
                .path()?;
            if target.exists() && target.canonicalize()? == path.canonicalize()? {
                anyhow::ensure!(
                    save::replaceable(path, self.hdr_image),
                    "该格式请另存为新文件。"
                );
            }
            target
        };
        self.saving = save::Export {
            source: path.clone(),
            original: self.details.stamp.context("无法检查源文件修改时间")?,
            target,
            turn: self.turn,
            crop: editor.selection,
        }
        .start()?;
        if self.saving.is_some() {
            self.destination = None;
        }
        Ok(())
    }
    fn zoom(&mut self, steps: f32) {
        let Some(pic) = &self.pic else { return };
        if !steps.is_finite() || steps == 0. || self.drag {
            return;
        }
        let lo = (8. / pic.w.max(pic.h)).min(0.025);
        let hi =
            (64. / self.canvas.dpi).max(self.area().2.max(self.area().3) / pic.w.min(pic.h) * 2.);
        self.target.zoom(steps, self.opt.zoom_factor(), lo, hi);
        self.fit = false;
        if !self.moving {
            self.last = Instant::now()
        }
        self.moving = true;
    }
    fn wheel(&mut self, steps: f32) {
        if self.editor.is_some() || !steps.is_finite() || steps == 0. {
            return;
        }
        if let Some(p) = &mut self.picker {
            p.scroll(-(steps * 3.).round() as isize);
            return;
        }
        if self.hit().is_some() {
            return;
        }
        if self.ctrl == self.opt.ctrl_zoom {
            self.zoom(steps);
            return;
        }
        let Some(pic) = &self.pic else { return };
        if self.drag {
            return;
        }
        let height = if self.turn % 2 == 0 { pic.h } else { pic.w };
        self.target
            .scroll(steps * self.opt.scroll_factor(), height, self.area().3);
        self.fit = false;
        if !self.moving {
            self.last = Instant::now();
        }
        self.moving = true;
    }
    fn set_font(&mut self, name: String) {
        self.canvas.set_font(&name);
        self.opt.font = name;
        self.picker = None;
        self.save();
    }
    fn invoke(&mut self, action: Act) -> Result<()> {
        use Act::*;
        if self.saving.is_some() {
            return Ok(());
        }
        if let Some(d) = &mut self.destination {
            match action {
                ChooseFormat(i) => d.format = i,
                ChooseFolder(i) => d.folder(i)?,
                Field(i) => {
                    d.focus = i;
                    d.selected = true;
                }
                Dismiss => self.destination = None,
                Confirm => self.export(false)?,
                Close => self.exit = true,
                _ => (),
            }
            return Ok(());
        }
        if self.editor.is_some()
            && !matches!(
                action,
                CancelEdit
                    | Ratio(_)
                    | ResetCrop
                    | Rotate
                    | TurnLeft
                    | SaveAs
                    | Replace
                    | Min
                    | Max
                    | Close
                    | Dark
                    | Panel
            )
        {
            return Ok(());
        }
        let before = self.output();
        match action {
            Open => {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("图片", EXT)
                    .add_filter("相机 RAW", glass_codec::RAW_EXT)
                    .pick_file()
                {
                    self.settings = false;
                    self.picker = None;
                    self.load(path)
                }
            }
            Dark | Glass | Reset | Hdr | MaximizedRefraction => {
                match action {
                    Dark => self.opt.dark = !self.opt.dark,
                    Glass => self.opt.glass = !self.opt.glass,
                    MaximizedRefraction => {
                        self.opt.maximized_refraction = !self.opt.maximized_refraction
                    }
                    Hdr => self.opt.hdr = !self.opt.hdr,
                    _ => {
                        self.opt = Options::default();
                        self.update.schedule(true);
                        self.canvas.set_font(&self.opt.font);
                        self.expanded = true;
                        self.page = 0;
                    }
                }
                self.look();
                self.save();
                if before != self.output()
                    && let Some(p) = self.path.clone()
                {
                    self.load(p)
                }
            }
            Settings => {
                self.settings = !self.settings;
                self.picker = None;
            }
            Info => {
                self.opt.info = !self.opt.info;
                self.expanded = true;
                self.page = 0;
                self.save();
            }
            Expand => {
                self.expanded = !self.expanded;
                self.page = 0;
            }
            Page(n) => self.page = n,
            Tab(tab) => self.tab = tab,
            Homepage => update::browse(update::HOME)?,
            Download => update::browse(update::RELEASES)?,
            RawStore => update::browse(update::RAW_STORE)?,
            CheckUpdate => self.update.start(false)?,
            AutoUpdate => {
                self.opt.auto_update = !self.opt.auto_update;
                self.update.schedule(self.opt.auto_update);
                self.save();
            }
            ShowUpdate => {
                self.settings = true;
                self.picker = None;
                self.tab = ui::PageTab::About;
            }
            Start(mode) => {
                self.opt.startup = mode;
                if mode == Startup::Normal && self.opt.remember && self.win.is_maximized() {
                    self.win.set_maximized(false);
                }

                self.save();
            }
            Remember => {
                self.opt.remember = !self.opt.remember;
                self.save();
                if self.opt.remember {
                    windowing::save(&self.win);
                }
            }
            WheelMode => {
                self.opt.ctrl_zoom = !self.opt.ctrl_zoom;
                self.save();
            }
            CenterLock => {
                self.opt.centered = !self.opt.centered;
                if self.opt.centered {
                    self.view.x = 0.;
                    self.target.x = 0.;
                }
                self.save();
            }
            ChooseFont => {
                self.picker = Some(fonts::Picker::new(self.canvas.families()?, &self.opt.font))
            }
            FontBack => self.picker = None,
            Font(index) => {
                if let Some(name) = self.picker.as_ref().and_then(|p| p.name(index)) {
                    self.set_font(name.into())
                }
            }
            DefaultFont => self.set_font(DEFAULT_FONT.into()),
            FontScroll(delta) => {
                if let Some(p) = &mut self.picker {
                    p.scroll(delta)
                }
            }
            Full => {
                self.full = !self.full;
                self.settings = false;
                self.picker = None;
                self.win
                    .set_fullscreen(self.full.then_some(Fullscreen::Borderless(None)));
                self.center(true, false)
            }
            Min => self.win.set_minimized(true),
            Max => self.win.set_maximized(!self.win.is_maximized()),
            Close => self.exit = true,
            Prev | Next => {
                if !self.files.is_empty() {
                    let n = self.files.len();
                    self.idx = (self.idx + if action == Next { 1 } else { n - 1 }) % n;
                    self.load(self.files[self.idx].clone());
                }
            }
            Less => self.zoom(-1.),
            More => self.zoom(1.),
            Fit | Actual => {
                self.auto_size = false;
                self.center(action == Fit, true)
            }
            Edit => self.begin_edit(),
            CancelEdit => {
                if let Some(e) = self.editor.take() {
                    self.turn = e.original_turn;
                    self.center(true, false);
                }
            }
            Ratio(i) => {
                if let Some(e) = &mut self.editor {
                    e.preset(i);
                }
            }
            ResetCrop => {
                if let Some(e) = &mut self.editor {
                    e.reset()
                }
            }
            SaveAs | Replace => {
                self.begin_edit();
                if action == Replace {
                    self.export(true)?;
                } else if let Some(src) = &self.path
                    && self.editor.is_some()
                {
                    self.destination = Some(destination::Destination::new(src));
                }
            }
            Rotate | TurnLeft => {
                let step = if action == Rotate { 1 } else { -1 };
                if let Some(editor) = &mut self.editor {
                    editor.rotate(step);
                }
                self.turn = (self.turn + step).rem_euclid(4);
                self.center(true, false)
            }
            Assoc => system::associate()?,
            Reveal => {
                if let Some(p) = &self.path {
                    system::reveal(p)?;
                }
            }
            _ => (),
        }
        Ok(())
    }
    fn act(&mut self, action: Act) {
        if let Err(e) = self.invoke(action) {
            error(&format!("{e:#}"))
        }
    }
    fn hit(&self) -> Option<&Hit> {
        self.hits.iter().rev().find(|h| h.0.contains(self.mouse))
    }
    fn edge(&self) -> Option<(ResizeDirection, CursorIcon)> {
        use CursorIcon::*;
        use ResizeDirection::*;
        if self.full || self.win.is_maximized() {
            return None;
        }
        let (x, y) = self.mouse;
        let (w, h) = self.dims;
        match (x < 5., x > w - 5., y < 5., y > h - 5.) {
            (true, _, true, _) => Some((NorthWest, NwseResize)),
            (true, _, _, true) => Some((SouthWest, NeswResize)),
            (_, true, true, _) => Some((NorthEast, NeswResize)),
            (_, true, _, true) => Some((SouthEast, NwseResize)),
            (true, _, _, _) => Some((West, EwResize)),
            (_, true, _, _) => Some((East, EwResize)),
            (_, _, true, _) => Some((North, NsResize)),
            (_, _, _, true) => Some((South, NsResize)),
            _ => None,
        }
    }
    fn slide(&mut self) {
        if let Some((track, r)) = self.slide {
            let fraction = ((self.mouse.0 - r.0) / r.2).clamp(0., 1.);
            match track {
                ui::Track::Zoom => self.opt.zoom_percent = 1 + (fraction * 49.).round() as u8,
                ui::Track::Scroll => self.opt.scroll_tenths = 1 + (fraction * 29.).round() as u8,
                ui::Track::Info => self.opt.info_opacity = (fraction * 100.).round(),
                ui::Track::Glass(i) => {
                    self.opt.params[i] = (fraction * 100.).round();
                    self.look();
                }
            }
        }
    }
    fn press(&mut self) {
        if let Some((dir, _)) = self.edge() {
            let _ = self.win.drag_resize_window(dir);
            return;
        }
        if let Some(&Hit(r, action, _)) = self.hit() {
            if let Act::Slider(i) = action {
                self.slide = Some((i, r));
                self.slide()
            } else {
                self.act(action)
            }
            return;
        }
        if self.settings {
            self.picker = None;
            self.settings = false;
            return;
        }
        let (x, y) = self.mouse;
        if self.editor.is_some() && y >= 54. {
            let frame = self.frame();
            if let Some(e) = &mut self.editor {
                e.press(frame, self.view.z, self.mouse);
            }
            return;
        }
        let double = self.click.take().is_some_and(|(when, (a, b))| {
            when.elapsed().as_millis() < 380 && (x - a).abs() + (y - b).abs() < 6.
        });
        if !double {
            self.click = Some((Instant::now(), self.mouse))
        }
        if y < 54. && !self.full {
            if double {
                self.act(Act::Max)
            } else {
                let _ = self.win.drag_window();
            }
        } else if double {
            self.auto_size = false;
            self.center(!self.fit, true)
        } else if self.pic.is_some() {
            self.file_drag = self
                .frame()
                .contains(self.mouse)
                .then_some((self.view, self.fit));
            self.drag = true;
            self.moving = false;
            self.spring.reset();
            self.target = self.view
        }
    }
    fn cursor(&mut self, x: f32, y: f32) {
        let old = self.mouse;
        self.mouse = (x, y);
        self.hovered = Instant::now();
        if self.drag {
            if let Some((view, fit)) = self.file_drag
                && let Some(path) = &self.path
                && (!Rect(0., 0., self.dims.0, self.dims.1).contains((x, y))
                    || (system::shift_down()
                        && self
                            .click
                            .is_some_and(|(_, p)| (x - p.0).hypot(y - p.1) > 5.)))
            {
                self.view = view;
                self.fit = fit;
                self.target = view;
                self.drag = false;
                self.click = None;
                self.file_drag = None;
                self.win.set_cursor_icon(CursorIcon::Default);
                if let Err(e) = system::drag_file(self.win.hwnd(), path) {
                    error(&format!("无法拖出图片 {e}"));
                }
                self.ctrl = false;
                return;
            }
            self.fit = false;
            self.view.drag(x - old.0, y - old.1, self.opt.centered);
            self.target = self.view;
        }
        let frame = self.frame();
        if let Some(e) = &mut self.editor {
            e.update(frame, self.view.z, self.mouse);
        }
        self.slide();
        let icon = if self.saving.is_some() {
            CursorIcon::Wait
        } else if self.drag {
            CursorIcon::Grabbing
        } else if let Some((_, c)) = self.edge() {
            c
        } else if let Some(hit) = self.hit() {
            if hit.1 == Act::Panel {
                CursorIcon::Default
            } else {
                CursorIcon::Hand
            }
        } else if let Some(editor) = &self.editor {
            editor.cursor(frame, self.view.z, self.mouse)
        } else if self.pic.is_some() && self.area().contains((x, y)) {
            CursorIcon::Grab
        } else {
            CursorIcon::Default
        };
        self.win.set_cursor_icon(icon);
    }
    fn key(&mut self, key: KeyCode, text: Option<&str>) {
        use Act::*;
        use KeyCode::*;
        if let Some(d) = &mut self.destination {
            match key {
                Enter | NumpadEnter => self.act(Confirm),
                Escape => self.act(Dismiss),
                _ => d.key(key, self.ctrl, text),
            }
            return;
        }
        if let Some(p) = &mut self.picker {
            match key {
                Escape => self.picker = None,
                Enter | NumpadEnter => {
                    let i = p.selected;
                    self.act(Font(i))
                }
                ArrowUp => p.navigate(-1),
                ArrowDown => p.navigate(1),
                PageUp => p.navigate(-(fonts::VISIBLE as isize)),
                PageDown => p.navigate(fonts::VISIBLE as isize),
                Backspace => {
                    p.query.pop();
                    p.filter()
                }
                _ => {
                    if let Some(s) = text
                        && !s.chars().any(char::is_control)
                        && p.query.len() < 64
                    {
                        p.query.push_str(s);
                        p.filter()
                    }
                }
            }
            return;
        }
        let action = match key {
            KeyO => Act::Open,
            KeyS if self.ctrl => SaveAs,
            KeyE | KeyC => Edit,
            Escape if self.editor.is_some() => CancelEdit,
            Enter if self.editor.is_some() => SaveAs,
            KeyS => Settings,
            KeyD => Dark,
            KeyI => Info,
            KeyR => Rotate,
            Digit0 | Space => Fit,
            Digit1 => Actual,
            Equal | NumpadAdd => More,
            Minus | NumpadSubtract => Less,
            ArrowLeft | PageUp => Prev,
            ArrowRight | PageDown => Next,
            F11 => Full,
            Escape if self.settings => Settings,
            Escape if self.full => Full,
            Escape => Act::Close,
            _ => return,
        };
        self.act(action);
    }
    fn draw(&mut self, snap: Option<&Path>) -> Result<()> {
        let size = self.win.inner_size();
        if size.width == 0 || size.height == 0 {
            return Ok(());
        }
        let dpi = self.win.scale_factor() as f32;
        self.canvas.begin(size.width, size.height, dpi)?;
        let dims = (size.width as f32 / dpi, size.height as f32 / dpi);
        if self.dims != dims {
            self.dims = dims;
            if self.fit {
                self.center(true, false)
            }
        }
        if self.moving {
            let dt = self.last.elapsed().as_secs_f32().clamp(0.0001, 0.1);
            self.last = Instant::now();
            self.moving = self.spring.step(&mut self.view, self.target, dt)
        }
        if self.opt.centered {
            self.view.x = 0.;
            self.target.x = 0.;
        }
        self.hits = ui::paint(self);
        self.canvas.end(snap)
    }
}
fn apply_look(hwnd: isize, opt: &Options) {
    let dark = opt.dark;
    unsafe {
        let _ = DwmSetWindowAttribute(
            HWND(hwnd as _),
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&i32::from(dark) as *const i32).cast(),
            4,
        );
        let _ = DwmSetWindowAttribute(
            HWND(hwnd as _),
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&DWMWCP_ROUND as *const DWM_WINDOW_CORNER_PREFERENCE).cast(),
            4,
        );
    }
    if !opt.glass {
        rf_glass::detach(hwnd);
        return;
    }
    rf_glass::set_flat_maximized(!opt.maximized_refraction);
    let [frost, tint, refraction, saturation, _] = opt.params;
    rf_glass::set_look(
        rf_glass::LookParams {
            frost,
            tint,
            refraction,
            saturation,
        }
        .clamped(),
    );
    match rf_glass::state(hwnd) {
        rf_glass::GlassState::Running | rf_glass::GlassState::Starting => {
            rf_glass::set_dark(hwnd, dark)
        }
        _ => {
            rf_glass::attach(hwnd, dark);
        }
    }
}

fn error(msg: &str) {
    rfd::MessageDialog::new()
        .set_title("GlassImage")
        .set_level(rfd::MessageLevel::Error)
        .set_description(msg)
        .show();
}
fn main() {
    let arg = env::args_os().nth(1);
    let mode = arg.as_deref().and_then(|a| a.to_str());
    let result = match mode {
        Some("--register") => system::enable(true),
        Some("--unregister") => system::disable(),
        Some("--uninstall") => system::uninstall(),
        Some("--diagnose") => run(env::args_os().nth(2).map(PathBuf::from), None),
        Some("--snapshot") => run(None, env::args_os().nth(2).map(PathBuf::from)),
        _ => run(arg.clone().map(PathBuf::from), None),
    };
    if let Err(e) = result {
        let msg = format!("{e:#}");
        if mode == Some("--snapshot") {
            let _ = fs::write("snapshot-error.log", msg);
        } else {
            error(&msg)
        }
        std::process::exit(1)
    }
}
fn run(path: Option<PathBuf>, snap: Option<PathBuf>) -> Result<()> {
    let start = Instant::now();
    let events = EventLoopBuilder::<Loaded>::with_user_event().build();
    let diagnostic = env::args_os().nth(1).is_some_and(|s| s == "--diagnose");
    let automated = diagnostic || snap.is_some();
    let mut opt: Options = if automated {
        Options::default()
    } else {
        fs::read(system::prefs())
            .ok()
            .and_then(|s| serde_json::from_slice(&s).ok())
            .unwrap_or_default()
    };
    if diagnostic && env::args_os().nth(3).is_some_and(|a| a == "--maximized") {
        opt.startup = Startup::Maximized;
    }
    let mut builder = WindowBuilder::new()
        .with_title("GlassImage")
        .with_decorations(false)
        .with_transparent(true)
        .with_no_redirection_bitmap(true)
        .with_drag_and_drop(true)
        .with_visible(false)
        .with_always_on_top(env::args_os().nth(1).is_some_and(|s| s == "--diagnose"))
        .with_window_icon(Icon::from_resource(1, None).ok())
        .with_min_inner_size(LogicalSize::new(640., 490.));
    let (mut w, mut h) = (1120f64, 740f64);
    let mut maximize = opt.startup == Startup::Maximized;
    let bounds = events.primary_monitor().and_then(|m| {
        windowing::restore(m, events.available_monitors(), opt.remember && !automated)
    });
    if let Some((x, y, width, height, was_maximized)) = bounds {
        (w, h) = (width, height);
        maximize |= opt.startup == Startup::Normal && was_maximized;
        builder = builder.with_position(PhysicalPosition::new(x, y));
    }
    let win = builder
        .with_inner_size(LogicalSize::new(w, h))
        .build(&events)?;
    if !automated && let Some((x, y, width, height, _)) = bounds {
        windowing::set_bounds(&win, x, y, width, height)?;
    }
    let hwnd = win.hwnd();
    // Tao applies SW_MAXIMIZE on first show. Keep that transition and the
    // first swapchain resize hidden, including when glass is disabled.
    let mut opening = snap.is_none() && windowing::cloak(hwnd, true);
    if opening && opt.glass {
        rf_glass::set_opening(hwnd, true);
    }
    if snap.is_none() {
        if maximize && !opening {
            win.set_maximized(true);
        }
        win.set_visible(true);
        // Maximizing a hidden Tao window resets rcNormalPosition to its
        // initial client size plus the resize frame. Maximize under the cloak.
        if maximize && opening {
            win.set_maximized(true);
        }
        apply_look(hwnd, &opt);
        if opt.glass {
            rf_glass::shown(hwnd);
        }
    }
    let mut canvas = Canvas::new(hwnd).context("无法创建 DirectComposition 浮点渲染层")?;
    let (peak, white) = draw::display(hwnd);
    canvas.white = white;
    let logo = canvas.upload(&glass_codec::load_with_white(
        include_bytes!("../assets/icon.png"),
        "png",
        80.,
        white,
    )?)?;
    let art = if path.is_none() {
        Some(canvas.upload(&glass_codec::load_with_white(
            include_bytes!("../assets/welcome.png"),
            "png",
            80.,
            white,
        )?)?)
    } else {
        None
    };
    let view = View {
        x: 0.,
        y: 0.,
        z: 1.,
    };
    let seq = Arc::new(AtomicUsize::new(0));
    canvas.set_font(&opt.font);
    let mut app = App {
        win,
        canvas,
        logo,
        art,
        opt,
        seq: seq.clone(),
        tx: worker(events.create_proxy(), seq),
        pic: None,
        playback: None,
        loading: false,
        previous: None,
        loaded_once: false,
        file_drag: None,
        path: None,
        files: vec![],
        idx: 0,
        details: Default::default(),
        space: String::new(),
        dims: (w as f32, h as f32),
        peak,
        turn: 0,
        editor: None,
        saving: None,
        destination: None,
        hdr_image: false,
        view,
        target: view,
        spring: Spring::default(),
        fit: true,
        auto_size: true,
        moving: false,
        last: Instant::now(),
        settings: false,
        expanded: true,
        page: 0,
        tab: ui::PageTab::View,
        update: Default::default(),
        picker: None,
        ctrl: false,
        full: false,
        running: false,
        glass_check: Instant::now(),
        err: None,
        exit: false,
        mouse: (-1., -1.),
        drag: false,
        slide: None,
        hits: vec![],
        hovered: Instant::now(),
        click: None,
    };
    if let Some(out) = snap {
        app.opt = Options::default();
        app.opt.glass = false;
        let flags = env::args().skip(3).collect::<Vec<_>>();
        if let Some(f) = flags.iter().find_map(|s| s.strip_prefix("--font=")) {
            app.canvas.set_font(f);
            app.opt.font = f.into();
        }
        if flags.iter().any(|f| f == "--appearance") {
            app.tab = ui::PageTab::Look;
        }
        if flags.iter().any(|f| f == "--about") {
            app.tab = ui::PageTab::About;
        }
        app.settings = app.tab != ui::PageTab::View
            || flags.iter().any(|f| f == "--settings" || f == "--fonts");
        if flags.iter().any(|f| f == "--fonts") {
            app.invoke(Act::ChooseFont)?;
        }
        app.opt.info = !flags.iter().any(|f| f == "--hide-info");
        app.opt.dark = !flags.iter().any(|f| f == "--light");
        if let Some(p) = flags.iter().find(|f| !f.starts_with("--")) {
            let path = PathBuf::from(p);
            app.path = Some(path.clone());
            app.loaded(Loaded {
                seq: 0,
                files: vec![path.clone()],
                result: read_photo(&path, app.output(), white),
            });
            app.expanded = !flags.iter().any(|f| f == "--collapsed");
            app.draw(None)?;
            app.center(true, false);
        }
        if flags.iter().any(|s| s == "--edit") {
            app.begin_edit();
            if flags.iter().any(|s| s == "--crop") {
                let f = app.frame();
                if let Some(e) = &mut app.editor {
                    e.press(f, app.view.z, (f.0 + f.2 * 0.14, f.1 + f.3 * 0.15));
                    e.update(f, app.view.z, (f.0 + f.2 * 0.82, f.1 + f.3 * 0.9));
                    e.release();
                }
            }
        }
        if flags.iter().any(|s| s == "--save-as") {
            app.invoke(Act::SaveAs)?;
        }
        app.draw(Some(&out))?;
        return Ok(());
    }
    if diagnostic {
        app.settings = path.is_none();
    }
    if let Some(path) = path {
        app.load(path)
    }
    if diagnostic {
        app.win.set_focus();
    }
    app.update.schedule(!automated && app.opt.auto_update);
    let shown = Instant::now();
    let prepared_ms = start.elapsed().as_millis();
    let mut reveal_ms = None;
    let mut first_glass_ms = None;
    let mut reveal_size = None;
    let mut frames = 0;
    let mut times = Vec::<f64>::new();
    let mut stamp = start;
    app.win.request_redraw();
    let mut poll = shown + Duration::from_millis(2200);
    let mut placement_due = None;
    let mut tooltip = false;
    let handler = move |event: Event<'_, Loaded>,
                        _: &tao::event_loop::EventLoopWindowTarget<Loaded>,
                        flow: &mut ControlFlow| {
        match event {
            Event::WindowEvent { event, .. } => {
                match event {
                    WindowEvent::CloseRequested => app.exit = app.saving.is_none(),
                    WindowEvent::DroppedFile(ref p)
                        if app.editor.is_some()
                            || app.path.as_ref() == Some(p) && app.pic.is_some() =>
                    {
                        return;
                    }
                    WindowEvent::KeyboardInput { .. } | WindowEvent::MouseInput { .. }
                        if app.saving.is_some() =>
                    {
                        return;
                    }
                    WindowEvent::DroppedFile(p) => {
                        app.settings = false;
                        app.picker = None;
                        app.load(p)
                    }
                    WindowEvent::CursorMoved { position, .. } => {
                        let p = position.to_logical::<f32>(app.win.scale_factor());
                        app.cursor(p.x, p.y);
                        tooltip = false
                    }
                    WindowEvent::CursorLeft { .. } if !app.drag && app.slide.is_none() => {
                        app.mouse = (-1., -1.)
                    }
                    WindowEvent::MouseInput {
                        state: ElementState::Pressed,
                        button: MouseButton::Left,
                        ..
                    } => app.press(),
                    WindowEvent::MouseInput {
                        state: ElementState::Released,
                        button: MouseButton::Left,
                        ..
                    }
                    | WindowEvent::Focused(false) => {
                        if matches!(event, WindowEvent::Focused(false)) {
                            app.ctrl = false;
                        }
                        app.drag = false;
                        app.file_drag = None;
                        if let Some(e) = &mut app.editor {
                            e.release();
                        }
                        if app.slide.take().is_some() {
                            app.save()
                        }
                    }
                    WindowEvent::ModifiersChanged(state) => app.ctrl = state.control_key(),
                    WindowEvent::MouseWheel { delta, .. } => app.wheel(match delta {
                        MouseScrollDelta::LineDelta(_, n) => zoom::wheel_steps(n),
                        MouseScrollDelta::PixelDelta(p) => p.y as f32 / 100.,
                        _ => 0.,
                    }),
                    WindowEvent::KeyboardInput { event, .. }
                        if event.state == ElementState::Pressed =>
                    {
                        app.key(event.physical_key, event.text)
                    }
                    WindowEvent::Resized(_)
                    | WindowEvent::Moved(_)
                    | WindowEvent::ScaleFactorChanged { .. } => {
                        if !automated && !app.full && app.opt.remember {
                            placement_due = Some(Instant::now() + Duration::from_millis(160));
                        }
                    }
                    _ => return,
                }
                app.win.request_redraw();
            }
            Event::UserEvent(l) => {
                app.loaded(l);
                app.win.request_redraw()
            }
            Event::RedrawRequested(_) => {
                if let Err(e) = app.draw(None) {
                    app.exit = true;
                    error(&e.to_string())
                }
                if opening
                    && (app.running
                        || !app.opt.glass
                        || matches!(rf_glass::state(hwnd), rf_glass::GlassState::Failed(_))
                        || shown.elapsed() >= Duration::from_millis(300))
                    && (!app.loading || shown.elapsed() >= Duration::from_millis(100))
                {
                    rf_glass::set_opening(hwnd, false);
                    windowing::cloak(hwnd, false);
                    opening = false;
                    reveal_ms = Some(start.elapsed().as_millis());
                    reveal_size = Some(app.dims);
                }
                if diagnostic
                    && start.elapsed().as_secs_f32() > 1.0
                    && (app.running || start.elapsed().as_secs() > 5)
                    && !app.loading
                {
                    if frames > 0 {
                        times.push(stamp.elapsed().as_secs_f64() * 1000.);
                    }
                    stamp = Instant::now();
                    if frames % 25 == 0 {
                        app.zoom(if frames % 50 == 0 { 2. } else { -2. })
                    }
                    frames += 1;
                    if frames == 151 {
                        times.sort_by(f64::total_cmp);
                        app.center(true, false);
                        // Exercise Ctrl+wheel through the same dispatch as interactive viewing.
                        let vertical_pan = app.pic.is_some().then(|| {
                            let z = app.view.z;
                            app.mouse = (-1., -1.);
                            app.opt.centered = true;
                            app.ctrl = true;
                            app.wheel(-1.);
                            for _ in 0..60 {
                                app.spring.step(&mut app.view, app.target, 1. / 60.);
                            }
                            let moved = app.view.y < 0. && app.view.z == z && app.view.x == 0.;
                            app.ctrl = false;
                            app.center(true, false);
                            moved
                        });
                        let alternate = app.pic.is_some().then(|| {
                            app.opt.ctrl_zoom = true;
                            let z = app.view.z;
                            app.wheel(-1.);
                            let pan = app.target.y < 0. && app.target.z == z;
                            app.center(true, false);
                            app.ctrl = true;
                            app.wheel(1.);
                            let zoom = app.target.z > z && app.target.y == 0.;
                            app.ctrl = false;
                            app.opt.ctrl_zoom = false;
                            app.center(true, false);
                            pan && zoom
                        });
                        let _ = app.draw(Some(Path::new("diagnostic.png")));
                        let mut cloaked = 0u32;
                        unsafe {
                            let _ = DwmGetWindowAttribute(
                                HWND(hwnd as _),
                                DWMWA_CLOAKED,
                                (&raw mut cloaked).cast(),
                                4,
                            );
                        }
                        let _=fs::write("diagnostic.json",serde_json::json!({
                            "visible":app.win.is_visible(),"minimized":app.win.is_minimized(),"glass_presents":rf_glass::present_seq(hwnd),
                            "cloaked":cloaked, "prepared_ms":prepared_ms,"reveal_ms":reveal_ms, "glass_ms":first_glass_ms,
                            "reveal_size":reveal_size,"maximized":app.win.is_maximized(), "animation_frames":app.playback.as_ref().map_or(0,|p|p.frames),
                            "alternate_wheel":alternate,"ctrl_wheel_vertical":vertical_pan,"initial_scale":app.view.z*app.canvas.dpi,
                            "rf_glass":format!("{:?}",rf_glass::state(hwnd)),"mode":format!("{:?}",rf_glass::capture_mode()),
                            "peak_nits":app.peak,"sdr_white_nits":app.canvas.white*80.,
                            "red_max_scrgb":app.canvas.max_readback.get(),"image":app.pic.as_ref().map(|b|(b.w,b.h)),
                            "color":app.space,"error":app.err,"fps":150000./times.iter().sum::<f64>(),"p95_ms":times[142],"window":app.dims,"dpi":app.canvas.dpi
                        }).to_string());
                        app.exit = true;
                    }
                }
            }
            Event::MainEventsCleared => {
                let now = Instant::now();
                if let Some(rx) = &app.saving {
                    match rx.try_recv() {
                        Err(mpsc::TryRecvError::Empty) => {
                            *flow = ControlFlow::WaitUntil(now + Duration::from_millis(25));
                            return;
                        }
                        result => {
                            app.saving = None;
                            app.win.set_cursor_icon(CursorIcon::Default);
                            match result {
                                Ok(Ok(path)) => app.load(path),
                                Ok(Err(e)) => error(&format!("保存失败，未替换图片。\n{e:#}")),
                                Err(_) => error("保存线程已停止"),
                            }
                            app.win.request_redraw();
                        }
                    }
                }
                if app.update.poll(now) {
                    app.win.request_redraw();
                }
                if placement_due.is_some_and(|due| now >= due) {
                    if app.opt.remember && !app.full {
                        windowing::save(&app.win);
                    }
                    placement_due = None;
                }
                let running = app.opt.glass
                    && matches!(rf_glass::state(hwnd), rf_glass::GlassState::Running)
                    && rf_glass::present_seq(hwnd) > 0;
                if app.running != running {
                    app.running = running;
                    if running {
                        first_glass_ms.get_or_insert(start.elapsed().as_millis());
                    }
                    app.win.request_redraw();
                }
                if opening {
                    app.win.request_redraw();
                }
                if now >= poll {
                    let (peak, white) = draw::display(hwnd);
                    if app.editor.is_none() && (peak != app.peak || white != app.canvas.white) {
                        app.peak = peak;
                        app.canvas.white = white;
                        if let Some(path) = app.path.clone() {
                            app.load(path)
                        }
                        app.win.request_redraw()
                    }
                    poll = now + Duration::from_millis(2200);
                }
                let animation_due = if app.editor.is_none() && !app.win.is_minimized() {
                    app.playback
                        .as_mut()
                        .and_then(|p| p.tick(now, &app.canvas, &app.win))
                } else {
                    None
                };
                let tip = app.hovered + Duration::from_millis(460);
                if !tooltip && now >= tip {
                    tooltip = true;
                    app.win.request_redraw()
                }
                if diagnostic || app.moving {
                    app.win.request_redraw();
                    *flow = ControlFlow::Poll
                } else {
                    let mut wake = if tooltip { poll } else { poll.min(tip) };
                    if let Some(due) = app.update.wake(now) {
                        wake = wake.min(due);
                    }
                    if let Some(due) = placement_due {
                        wake = wake.min(due);
                    }
                    if opening
                        || (app.opt.glass
                            && !running
                            && app.glass_check.elapsed() < Duration::from_secs(3))
                    {
                        wake = wake.min(now + Duration::from_millis(8));
                    }
                    *flow = ControlFlow::WaitUntil(animation_due.map_or(wake, |due| wake.min(due)))
                }
            }
            Event::LoopDestroyed => rf_glass::detach(hwnd),
            _ => (),
        }
        if app.exit {
            if !automated && app.opt.remember && !app.full {
                windowing::save(&app.win);
            }
            rf_glass::set_opening(hwnd, false);
            *flow = ControlFlow::Exit
        }
    };
    events.run(handler)
}

#[test]
fn preferences_upgrade_and_roundtrip() {
    let mut opt: Options = serde_json::from_str(
        r#"{"dark":false,"glass":true,"params":[60,61,62,63,64],"hdr":false}"#,
    )
    .unwrap();
    assert!(!opt.dark && opt.glass && !opt.hdr && opt.info && !opt.centered && opt.remember);
    assert_eq!(opt.params[1], 61.);
    assert_eq!(opt.font, DEFAULT_FONT);
    assert!(!opt.ctrl_zoom);
    assert!(opt.auto_update && opt.maximized_refraction);
    assert_eq!((opt.zoom_factor(), opt.scroll_factor()), (1.1, 1.0));
    opt.auto_update = false;
    opt.maximized_refraction = false;
    opt.zoom_percent = 25;
    opt.scroll_tenths = 17;
    opt.ctrl_zoom = true;
    opt.info = false;
    opt.centered = true;
    opt.startup = Startup::Maximized;
    opt.font = "宋体".into();
    let saved: Options = serde_json::from_slice(&serde_json::to_vec(&opt).unwrap()).unwrap();
    assert!(saved.centered && !saved.info && saved.ctrl_zoom);
    assert!(!saved.auto_update && !saved.maximized_refraction);
    assert_eq!((saved.zoom_factor(), saved.scroll_factor()), (1.25, 1.7));
    assert_eq!(saved.font, "宋体");
    assert_eq!(saved.startup, Startup::Maximized);
}
