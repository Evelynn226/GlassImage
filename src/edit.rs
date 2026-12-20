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
pub struct Editor {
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
            original_turn: turn,
            selection: Crop::whole(w, h),
            drag: None,
        }
    }
    pub fn rotate(&mut self, steps: i32) {
        self.drag = None;
        for _ in 0..steps.rem_euclid(4) {
            self.selection = self.selection.clockwise(self.height);
            std::mem::swap(&mut self.width, &mut self.height);
        }
    }
    pub fn reset(&mut self) {
        self.drag = None;
        self.selection = Crop::whole(self.width, self.height);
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
