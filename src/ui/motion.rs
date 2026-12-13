use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use gpui::Context;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Curve {
    pub x1: f32,
    pub y1: f32,
    pub x2: f32,
    pub y2: f32,
    pub duration_ms: u64,
}

impl Curve {
    pub const fn bezier(x1: f32, y1: f32, x2: f32, y2: f32, duration_ms: u64) -> Self {
        Self { x1, y1, x2, y2, duration_ms }
    }

    pub const LINEAR: Self = Self::bezier(0.0, 0.0, 1.0, 1.0, 200);
    pub const EASE: Self = Self::bezier(0.25, 0.1, 0.25, 1.0, 200);
    pub const EASE_IN: Self = Self::bezier(0.42, 0.0, 1.0, 1.0, 200);
    pub const EASE_OUT: Self = Self::bezier(0.0, 0.0, 0.58, 1.0, 200);
    pub const EASE_IN_OUT: Self = Self::bezier(0.42, 0.0, 0.58, 1.0, 200);

    /// Snappy hover reveal with subtle overshoot.
    pub const SNAPPY: Self = Self::bezier(0.22, 1.18, 0.36, 1.0, 220);
    /// Crisp exponential ease-out, zero overshoot (good for folder notch & layout).
    pub const OUT_EXPO: Self = Self::bezier(0.16, 1.0, 0.3, 1.0, 240);
    /// Balanced material-style ease for nav pills.
    pub const STANDARD: Self = Self::bezier(0.2, 0.0, 0.0, 1.0, 200);

    pub fn sample(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        if t == 0.0 || t == 1.0 {
            return t;
        }
        let u = solve_x(t, self.x1.clamp(0.0, 1.0), self.x2.clamp(0.0, 1.0));
        eval_bezier(u, self.y1, self.y2)
    }

    pub const fn with_duration(self, duration_ms: u64) -> Self {
        Self { duration_ms, ..self }
    }
}

#[inline]
fn eval_bezier(u: f32, p1: f32, p2: f32) -> f32 {
    let inv = 1.0 - u;
    3.0 * inv * inv * u * p1 + 3.0 * inv * u * u * p2 + u * u * u
}

#[inline]
fn eval_bezier_deriv(u: f32, p1: f32, p2: f32) -> f32 {
    let inv = 1.0 - u;
    3.0 * inv * inv * p1 + 6.0 * inv * u * (p2 - p1) + 3.0 * u * u * (1.0 - p2)
}

fn solve_x(target_x: f32, x1: f32, x2: f32) -> f32 {
    let mut u = target_x;
    for _ in 0..5 {
        let err = eval_bezier(u, x1, x2) - target_x;
        if err.abs() < 1e-5 {
            return u;
        }
        let dx = eval_bezier_deriv(u, x1, x2);
        if dx.abs() < 1e-5 {
            break;
        }
        u = (u - err / dx).clamp(0.0, 1.0);
    }

    // Bisection fallback for steep curves
    let (mut lo, mut hi) = (0.0_f32, 1.0_f32);
    u = target_x;
    for _ in 0..14 {
        let x = eval_bezier(u, x1, x2);
        if (x - target_x).abs() < 1e-5 {
            return u;
        }
        if x < target_x {
            lo = u;
        } else {
            hi = u;
        }
        u = 0.5 * (lo + hi);
    }
    u
}

struct Track {
    from: f32,
    target: f32,
    start: Instant,
    curve: Curve,
}

impl Track {
    fn value_at(&self, now: Instant) -> (f32, bool) {
        if self.curve.duration_ms == 0 {
            return (self.target, false);
        }

        let raw =
            now.duration_since(self.start).as_secs_f32() / (self.curve.duration_ms as f32 / 1000.0);
        if raw >= 1.0 {
            return (self.target, false);
        }

        let eased = self.curve.sample(raw);
        (self.from + (self.target - self.from) * eased, true)
    }
}

#[derive(Default)]
pub struct Motion {
    tracks: HashMap<u64, Track>,
    pumping: bool,
}

impl Motion {
    pub fn set<T: 'static>(&mut self, id: u64, target: f32, cx: &mut Context<T>) {
        self.set_with(id, target, Curve::SNAPPY, cx);
    }

    pub fn set_with<T: 'static>(
        &mut self,
        id: u64,
        target: f32,
        curve: Curve,
        cx: &mut Context<T>,
    ) {
        let now = Instant::now();
        match self.tracks.get_mut(&id) {
            Some(tr) if (tr.target - target).abs() <= 1e-4 => return,
            Some(tr) => {
                let (cur, _) = tr.value_at(now);
                tr.from = cur;
                tr.target = target;
                tr.start = now;
                tr.curve = curve;
            }
            None => {
                self.tracks.insert(id, Track { from: target, target, start: now, curve });
                return;
            }
        }

        self.ensure_pump(cx);
        cx.notify();
    }

    /// Seeds a resting value once so the very first `set` / `set_with` animates from `initial`.
    pub fn seed(&mut self, id: u64, initial: f32) {
        self.tracks.entry(id).or_insert(Track {
            from: initial,
            target: initial,
            start: Instant::now(),
            curve: Curve::bezier(0.0, 0.0, 1.0, 1.0, 0),
        });
    }

    pub fn get(&self, id: u64, fallback: f32) -> f32 {
        self.tracks.get(&id).map(|tr| tr.value_at(Instant::now()).0).unwrap_or(fallback)
    }

    pub fn is_active(&self) -> bool {
        let now = Instant::now();
        self.tracks.values().any(|tr| tr.value_at(now).1)
    }

    fn ensure_pump<T: 'static>(&mut self, cx: &mut Context<T>) {
        if self.pumping {
            return;
        }

        self.pumping = true;

        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(8)).await;
                let keep_going = this
                    .update(cx, |_, cx| {
                        cx.notify();
                    })
                    .is_ok();

                if !keep_going {
                    break;
                }
            }
        })
        .detach();
    }
}

pub const fn key(tag: &str, index: u64) -> u64 {
    let bytes = tag.as_bytes();
    let mut h: u64 = 0xcbf29ce484222325;
    let mut i = 0;
    while i < bytes.len() {
        h ^= bytes[i] as u64;
        h = h.wrapping_mul(0x100000001b3);
        i += 1;
    }
    h ^ index.wrapping_mul(0x9e3779b97f4a7c15)
}
