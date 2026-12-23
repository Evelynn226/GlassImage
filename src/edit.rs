//! Selection edges are integer pixel boundaries in the rotated source image.
use super::{CursorIcon, Rect};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crop {
    pub left: u32,
    pub top: u32,
    pub right: u32,
    pub bottom: u32,
}
impl Crop {
    pub fn whole(w: u32, h: u32) -> Self {
        Self {
            left: 0,
            top: 0,
            right: w,
            bottom: h,
        }
    }
    pub fn size(self) -> (u32, u32) {
        (self.right - self.left, self.bottom - self.top)
    }
    pub fn rect(self, frame: Rect, scale: f32) -> Rect {
        let (w, h) = self.size();
        Rect(
            frame.0 + self.left as f32 * scale,
            frame.1 + self.top as f32 * scale,
            w as f32 * scale,
            h as f32 * scale,
        )
    }
    fn clockwise(self, height: u32) -> Self {
        Self {
            left: height - self.bottom,
            top: self.left,
            right: height - self.top,
            bottom: self.right,
        }
    }
}
#[derive(Clone, Copy)]
enum Gesture {
    Move,
    New,
    Resize(i32, i32),
}
#[derive(Clone, Copy)]
struct Drag {
    mode: Gesture,
    start: (i32, i32),
    initial: Crop,
}
pub const RATIOS: [(&str, u32, u32); 10] = [
    ("自由", 0, 0),
    ("1:1", 1, 1),
    ("4:3", 4, 3),
    ("3:4", 3, 4),
    ("3:2", 3, 2),
    ("2:3", 2, 3),
    ("16:9", 16, 9),
    ("9:16", 9, 16),
    ("4:5", 4, 5),
    ("5:4", 5, 4),
];
pub struct Editor {
    pub ratio: usize,
    pub selection: Crop,
    pub original_turn: i32,
    pub width: u32,
    pub height: u32,
    drag: Option<Drag>,
}
impl Editor {
    pub fn new(w: u32, h: u32, turn: i32) -> Self {
        let (w, h) = if turn % 2 == 0 { (w, h) } else { (h, w) };
        Self {
            width: w,
            height: h,
            ratio: 0,
            original_turn: turn,
            selection: Crop::whole(w, h),
            drag: None,
        }
    }
    pub fn rotate(&mut self, steps: i32) {
        self.drag = None;
        for _ in 0..steps.rem_euclid(4) {
            self.selection = self.selection.clockwise(self.height);
            let (_, a, b) = RATIOS[self.ratio];
            self.ratio = RATIOS
                .iter()
                .position(|&(_, x, y)| (x, y) == (b, a))
                .unwrap_or(0);
            std::mem::swap(&mut self.width, &mut self.height);
        }
    }
    pub fn reset(&mut self) {
        self.drag = None;
        self.ratio = 0;
        self.selection = Crop::whole(self.width, self.height);
    }
    pub fn preset(&mut self, index: usize) {
        self.drag = None;
        let (_, a, b) = RATIOS[index];
        if a > self.width || b > self.height {
            return;
        }
        self.ratio = index;
        if index == 0 {
            return;
        }
        let k = (self.width / a).min(self.height / b);
        let left = (self.width - k * a) / 2;
        let top = (self.height - k * b) / 2;
        self.selection = Crop {
            left,
            top,
            right: left + k * a,
            bottom: top + k * b,
        };
    }
    // Corners anchor the opposite corner. A side handle grows about the
    // perpendicular midpoint. Quantize to whole multiples of the preset.
    fn constrained(&self, c: Crop, dx: i32, dy: i32, x: i32, y: i32) -> Option<Crop> {
        let (_, a, b) = RATIOS[self.ratio];
        let edge = |lo: u32, hi: u32, max: u32, d: i32, p: i32| {
            if d < 0 {
                (hi as i32 - p, hi)
            } else if d > 0 {
                (p - lo as i32, max - lo)
            } else {
                (0, max)
            }
        };
        let (w, mw) = edge(c.left, c.right, self.width, dx, x);
        let (h, mh) = edge(c.top, c.bottom, self.height, dy, y);
        let max = (mw / a).min(mh / b);
        if max == 0 {
            return None;
        }
        let k = if dx == 0 {
            h as f32 / b as f32
        } else if dy == 0 {
            w as f32 / a as f32
        } else {
            (w as f32 * a as f32 + h as f32 * b as f32) / (a * a + b * b) as f32
        };
        let n = (k.round() as u32).clamp(1, max);
        let place = |lo: u32, hi: u32, max: u32, d: i32, span: u32| {
            if d < 0 {
                hi - span
            } else if d > 0 {
                lo
            } else {
                ((lo + hi).saturating_sub(span) / 2).min(max - span)
            }
        };
        let left = place(c.left, c.right, self.width, dx, n * a);
        let top = place(c.top, c.bottom, self.height, dy, n * b);
        Some(Crop {
            left,
            top,
            right: left + n * a,
            bottom: top + n * b,
        })
    }
    fn hit(&self, frame: Rect, z: f32, mouse: (f32, f32)) -> Gesture {
        let r = self.selection.rect(frame, z);
        if !r.inset(-8.).contains(mouse) {
            return Gesture::New;
        }
        let edge = |x: f32, len: f32| {
            if x.abs() <= 8. && x < len / 2. {
                -1
            } else if (x - len).abs() <= 8. {
                1
            } else {
                0
            }
        };
        let dx = edge(mouse.0 - r.0, r.2);
        let dy = edge(mouse.1 - r.1, r.3);
        if dx != 0 || dy != 0 {
            Gesture::Resize(dx, dy)
        } else if self.selection.size() == (self.width, self.height) {
            Gesture::New
        } else {
            Gesture::Move
        }
    }
    pub fn cursor(&self, frame: Rect, z: f32, mouse: (f32, f32)) -> CursorIcon {
        match self
            .drag
            .map(|d| d.mode)
            .unwrap_or_else(|| self.hit(frame, z, mouse))
        {
            Gesture::Move => CursorIcon::Move,
            Gesture::New => CursorIcon::Crosshair,
            Gesture::Resize(0, _) => CursorIcon::NsResize,
            Gesture::Resize(_, 0) => CursorIcon::EwResize,
            Gesture::Resize(x, y) if x == y => CursorIcon::NwseResize,
            _ => CursorIcon::NeswResize,
        }
    }
    fn pixel(&self, frame: Rect, z: f32, p: (f32, f32)) -> (i32, i32) {
        (
            (((p.0 - frame.0) / z).round() as i32).clamp(0, self.width as i32),
            (((p.1 - frame.1) / z).round() as i32).clamp(0, self.height as i32),
        )
    }
    pub fn press(&mut self, frame: Rect, z: f32, mouse: (f32, f32)) {
        if frame.inset(-8.).contains(mouse) {
            self.drag = Some(Drag {
                mode: self.hit(frame, z, mouse),
                start: self.pixel(frame, z, mouse),
                initial: self.selection,
            });
        }
    }
    pub fn release(&mut self) {
        self.drag = None;
    }
    pub fn update(&mut self, frame: Rect, z: f32, mouse: (f32, f32)) {
        let Some(Drag {
            mode,
            start: (sx, sy),
            initial: c,
        }) = self.drag
        else {
            return;
        };
        let (x, y) = self.pixel(frame, z, mouse);
        if self.ratio != 0 && !matches!(mode, Gesture::Move) {
            let next = match mode {
                Gesture::Resize(dx, dy) => self.constrained(c, dx, dy, x, y),
                Gesture::New if (x, y) != (sx, sy) => {
                    let point = Crop {
                        left: sx as u32,
                        top: sy as u32,
                        right: sx as u32,
                        bottom: sy as u32,
                    };
                    self.constrained(
                        point,
                        if x < sx { -1 } else { 1 },
                        if y < sy { -1 } else { 1 },
                        x,
                        y,
                    )
                }
                _ => None,
            };
            if let Some(v) = next {
                self.selection = v;
            }
            return;
        }
        let axis = |lo: u32, hi: u32, p: i32, start: i32, max: u32, idx: i32| -> (u32, u32) {
            let span = hi - lo;
            match mode {
                Gesture::Move => {
                    let a = (lo as i32 + p - start).clamp(0, (max - span) as i32) as u32;
                    (a, a + span)
                }
                Gesture::New => (p.min(start) as u32, p.max(start) as u32),
                Gesture::Resize(_, _) if idx < 0 => ((p as u32).min(hi - 1), hi),
                Gesture::Resize(_, _) if idx > 0 => (lo, (p as u32).max(lo + 1)),
                _ => (lo, hi),
            }
        };
        let (dx, dy) = if let Gesture::Resize(dx, dy) = mode {
            (dx, dy)
        } else {
            (0, 0)
        };
        let (left, right) = axis(c.left, c.right, x, sx, self.width, dx);
        let (top, bottom) = axis(c.top, c.bottom, y, sy, self.height, dy);
        if right > left && bottom > top {
            self.selection = Crop {
                left,
                top,
                right,
                bottom,
            };
        }
    }
}

#[test]
fn drag_crop_rotate_and_clamp() {
    let mut e = Editor::new(400, 300, 0);
    let frame = Rect(10., 20., 200., 150.);
    e.press(frame, 0.5, (130., 100.));
    e.update(frame, 0.5, (40., 40.));
    e.release();
    let crop = Crop {
        left: 60,
        top: 40,
        right: 240,
        bottom: 160,
    };
    assert_eq!(e.selection, crop);
    e.rotate(1);
    assert_eq!(
        e.selection,
        Crop {
            left: 140,
            top: 60,
            right: 260,
            bottom: 240
        }
    );
    e.rotate(-1);
    assert_eq!(e.selection, crop);
    e.press(frame, 0.5, (90., 75.));
    e.update(frame, 0.5, (500., 600.));
    e.release();
    assert_eq!(
        e.selection,
        Crop {
            left: 220,
            top: 180,
            right: 400,
            bottom: 300
        }
    );
    e.press(frame, 0.5, (120., 110.));
    e.update(frame, 0.5, (300., 300.));
    assert_eq!(e.selection.size(), (1, 1));
}

#[test]
fn preset_bounds_and_rotation() {
    for i in 1..RATIOS.len() {
        let mut e = Editor::new(401, 301, 0);
        e.preset(i);
        let validate = |e: &Editor| {
            let (_, a, b) = RATIOS[e.ratio];
            let (w, h) = e.selection.size();
            assert!(
                w > 0
                    && h > 0
                    && w * b == h * a
                    && e.selection.right <= e.width
                    && e.selection.bottom <= e.height
            );
        };
        validate(&e);
        let f = Rect(0., 0., 401., 301.);
        for p in [(0., 0.), (200., 150.), (400., 300.), (150., 52.)] {
            e.press(f, 1., p);
            for q in [(100., 265.), (560., 500.), (-28., 0.)] {
                e.update(f, 1., q);
                validate(&e);
            }
            e.release();
        }
        e.rotate(1);
        validate(&e);
        e.rotate(-1);
        assert_eq!(e.ratio, i);
        e.reset();
        assert_eq!(e.selection, Crop::whole(401, 301));
    }
}
