use super::*;
use std::sync::mpsc::TryRecvError;

// The initial still stays available for the editor. Bound the decoded queue
// independently of file duration. Dropping the receiver cancels the producer.
pub struct Playback {
    rx: mpsc::Receiver<(Photo, Duration)>,
    due: Instant,
    pub current: Option<Bitmap>,
    pub frames: usize,
    finished: bool,
}
impl Playback {
    pub fn start(data: Vec<u8>, peak: f32, white: f32) -> Option<Self> {
        let (tx, rx) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("animation".into())
            .spawn(move || {
                let _ = glass_codec::animation::play(&data, peak, white, |photo, delay| {
                    tx.send((photo, delay)).is_ok()
                });
            })
            .ok()?;
        Some(Self {
            rx,
            due: Instant::now(),
            current: None,
            frames: 0,
            finished: false,
        })
    }
    pub fn tick(&mut self, now: Instant, canvas: &Canvas, win: &Window) -> Option<Instant> {
        if self.finished {
            return None;
        }
        if now >= self.due {
            match self.rx.try_recv() {
                Ok((photo, delay)) => {
                    let result = match &mut self.current {
                        Some(bitmap) => bitmap.update(&photo),
                        None => canvas
                            .upload(&photo)
                            .map(|bitmap| self.current = Some(bitmap)),
                    };
                    if result.is_err() {
                        self.finished = true;
                        return None;
                    }
                    self.due = if self.frames == 0 || now > self.due + delay {
                        now
                    } else {
                        self.due
                    } + delay;
                    self.frames += 1;
                    win.request_redraw();
                }
                Err(TryRecvError::Empty) => return Some(now + Duration::from_millis(6)),
                Err(TryRecvError::Disconnected) => {
                    self.finished = true;
                    return None;
                }
            }
        }
        Some(self.due)
    }
}
