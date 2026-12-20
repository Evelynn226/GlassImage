//! Pan is in logical pixels relative to the viewport center. Scale is in
//! logical pixels per source pixel. The spring runs in log scale so increasing
//! and decreasing magnification feel symmetric, even for a high-resolution wheel.
#[derive(Clone, Copy, Debug)]
pub(crate) struct View {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}
const STEP: f32 = 1.10;
impl View {
    pub fn drag(&mut self, dx: f32, dy: f32, centered: bool) {
        self.x = if centered { 0. } else { self.x + dx };
        self.y += dy;
    }
    pub fn scroll(&mut self, steps: f32, source_height: f32, viewport: f32) {
        // Positive wheel delta reveals the top. Leave a little travel on a fitted image.
        let h = source_height * self.z;
        let limit = ((h - viewport) * 0.5).max(viewport * 0.22);
        let delta = steps * (viewport * 0.105).clamp(32., 112.);
        // A previous free drag may already be past the edge. Do not jump on the next tick.
        self.y = (self.y + delta).clamp((-limit).min(self.y), limit.max(self.y));
    }
    pub fn zoom(&mut self, steps: f32, lo: f32, hi: f32) {
        let z = (self.z * STEP.powf(steps)).clamp(lo, hi);
        let ratio = z / self.z;
        // The source pixel under the center stays fixed after a manual pan.
        self.x *= ratio;
        self.y *= ratio;
        self.z = z;
    }
}

#[derive(Default)]
pub(crate) struct Spring {
    velocity: f32,
}
impl Spring {
    pub fn reset(&mut self) {
        self.velocity = 0.;
    }
    pub fn step(&mut self, view: &mut View, to: View, dt: f32) -> bool {
        // Exact damped oscillator solution. First overshoot at ~210 ms,
        // 2.3% of the step. Keep velocity when more wheel ticks arrive.
        let decay = 18.;
        let freq = 15.;
        let (sin, cos) = (freq * dt).sin_cos();
        let damping = (-decay * dt).exp();
        let error = (view.z / to.z).ln();
        let v = self.velocity;
        let next = damping * (error * cos + (v + decay * error) * sin / freq);
        self.velocity =
            damping * (v * cos - (decay * v + (decay * decay + freq * freq) * error) * sin / freq);
        // Animate explicit recentering for Fit / Actual in source coordinates.
        // For wheel input the normalized offsets already agree.
        let x = to.x / to.z;
        let y = to.y / to.z;
        let z = to.z * next.exp();
        view.x = (x + (view.x / view.z - x) * damping) * z;
        view.y = (y + (view.y / view.z - y) * damping) * z;
        view.z = z;
        if next.abs() < 0.00008
            && self.velocity.abs() < 0.003
            && (view.x - to.x).abs() + (view.y - to.y).abs() < 0.05
        {
            *view = to;
            self.reset();
            false
        } else {
            true
        }
    }
}

pub fn fit_scale((w, h): (f32, f32), (width, height): (f32, f32), dpi: f32, initial: bool) -> f32 {
    let fit = (width / w).min(height / h);
    if initial { fit.min(1. / dpi) } else { fit }
}

#[test]
fn initial_zoom_caps_at_native_pixels() {
    for dpi in [1., 1.25, 1.75, 2.] {
        let area = (900., 600.);
        assert!((fit_scale((120., 80.), area, dpi, true) * dpi - 1.).abs() < 1e-6);
        assert_eq!(fit_scale((4000., 2000.), area, dpi, true), 0.225);
        assert_eq!(fit_scale((1000., 4000.), area, dpi, true), 0.15);
        assert_eq!(fit_scale((120., 80.), area, dpi, false), 7.5);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const START: View = View {
        x: 0.,
        y: 0.,
        z: 1.,
    };
    #[test]
    fn vertical_scroll_and_lock() {
        let mut v = START;
        v.drag(60., -50., false);
        v.scroll(-1., 1600., 600.);
        assert_eq!((v.x, v.y, v.z), (60., -113., 1.));
        v.drag(123., 5., true);
        assert_eq!(v.x, 0.);
        v.scroll(80., 1600., 600.);
        assert_eq!(v.y, 500.);
        v.zoom(1., 0.01, 64.);
        assert_eq!((v.x, v.y), (0., 550.));
        v.scroll(-80., 1600., 600.);
        assert_eq!(v.y, -580.);
    }
    #[test]
    fn centered_spring_at_multiple_refresh_rates() {
        for fps in [30, 60, 120, 160, 240] {
            let mut view = START;
            let mut target = view;
            target.zoom(1., 0.01, 64.);
            assert_eq!(target.z, 1.1);
            let mut spring = Spring::default();
            let mut high = 1f32;
            let mut moving = true;
            for _ in 0..fps {
                moving = spring.step(&mut view, target, 1. / fps as f32);
                assert_eq!((view.x, view.y), (0., 0.));
                high = high.max(view.z);
                if !moving {
                    break;
                }
            }
            assert!(!moving);
            assert_eq!(view.z, target.z);
            assert!((1.101..1.104).contains(&high));
        }
    }
    #[test]
    fn center_pixel_survives_pan_and_reversal() {
        let mut view = View {
            x: 110.,
            y: -35.,
            z: 2.,
        };
        let mut to = view;
        let mut spring = Spring::default();
        for n in [1., 2., 0.5, -3.5] {
            to.zoom(n, 0.01, 64.);
            for _ in 0..7 {
                spring.step(&mut view, to, 1. / 120.);
                assert!((view.x / view.z - 55.).abs() < 0.0001);
                assert!((view.y / view.z + 17.5).abs() < 0.0001);
            }
        }
        for _ in 0..100 {
            spring.step(&mut view, to, 1. / 120.);
        }
        assert!((view.z - 2.).abs() < 0.00001);
    }
    #[test]
    fn fit_and_actual_settle() {
        let mut view = View {
            x: 500.,
            y: -200.,
            z: 30.,
        };
        let mut spring = Spring::default();
        for _ in 0..100 {
            spring.step(&mut view, START, 1. / 60.);
            assert!(view.z > 0.)
        }
        assert_eq!((view.x, view.y, view.z), (0., 0., 1.));
    }
}
