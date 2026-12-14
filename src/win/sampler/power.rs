use std::collections::{HashMap, HashSet};

use crate::win::sampler::process::ProcKey;

pub const TREND_BUCKETS: usize = 24; // 24 * 5s = 120s
const BUCKET_SECS: f32 = 5.0;
const TREND_TAU_SECS: f32 = 120.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum PowerLevel {
    VeryLow,
    Low,
    Moderate,
    High,
    VeryHigh,
}

pub type PowerUsage = PowerLevel;
pub type PowerTrend = PowerLevel;

impl PowerLevel {
    pub fn label(self) -> &'static str {
        match self {
            Self::VeryLow => "Very low",
            Self::Low => "Low",
            Self::Moderate => "Moderate",
            Self::High => "High",
            Self::VeryHigh => "Very high",
        }
    }

    fn from_score(score: f32) -> Self {
        if score < 2.0 {
            Self::VeryLow
        } else if score < 10.0 {
            Self::Low
        } else if score < 25.0 {
            Self::Moderate
        } else if score < 50.0 {
            Self::High
        } else {
            Self::VeryHigh
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct PowerHistory {
    samples: [u8; TREND_BUCKETS],
    baseline: [u8; TREND_BUCKETS],
    head: u8,
    accum_score: f32,
    accum_secs: f32,
    ema: f32,
    seeded: bool,
}

impl Default for PowerHistory {
    fn default() -> Self {
        Self {
            samples: [0; TREND_BUCKETS],
            baseline: [0; TREND_BUCKETS],
            head: 0,
            accum_score: 0.0,
            accum_secs: 0.0,
            ema: 0.0,
            seeded: false,
        }
    }
}

impl PowerHistory {
    fn push(&mut self, score: f32, dt_secs: f32) {
        let clamped = if score.is_finite() { score.clamp(0.0, 100.0) } else { 0.0 };
        if !self.seeded {
            let q = quantize(clamped);
            self.samples = [q; TREND_BUCKETS];
            self.baseline = [q; TREND_BUCKETS];
            self.ema = clamped;
            self.seeded = true;
            return;
        }

        let dt = dt_secs.max(0.0);
        let alpha = 1.0 - (-dt / TREND_TAU_SECS).exp();
        self.ema += alpha * (clamped - self.ema);

        self.accum_score += clamped * dt;
        self.accum_secs += dt;
        if self.accum_secs >= BUCKET_SECS {
            let avg = self.accum_score / self.accum_secs;
            self.head = (self.head + 1) % TREND_BUCKETS as u8;
            self.samples[self.head as usize] = quantize(avg);
            self.baseline[self.head as usize] = quantize(self.ema);
            self.accum_score = 0.0;
            self.accum_secs = 0.0;
        }
    }

    pub fn ordered_samples(&self) -> [f32; TREND_BUCKETS] {
        let mut out = unpack_ring(&self.samples, self.head);
        if self.seeded && self.accum_secs > 0.0 {
            out[TREND_BUCKETS - 1] = (self.accum_score / self.accum_secs).clamp(0.0, 100.0) / 100.0;
        }
        out
    }

    pub fn ordered_baseline(&self) -> [f32; TREND_BUCKETS] {
        let mut out = unpack_ring(&self.baseline, self.head);
        if self.seeded {
            out[TREND_BUCKETS - 1] = self.ema.clamp(0.0, 100.0) / 100.0;
        }
        out
    }
}

pub(super) struct PowerSample {
    pub usage: PowerUsage,
    pub trend: PowerTrend,
    pub trend_score: f32,
    pub history: PowerHistory,
}

#[derive(Default)]
pub(super) struct PowerTracker {
    entries: HashMap<ProcKey, PowerHistory>,
}

impl PowerTracker {
    pub(super) fn new() -> Self {
        Self::default()
    }

    pub(super) fn update(
        &mut self,
        key: ProcKey,
        cpu_pct: f32,
        disk_bps: u64,
        gpu_pct: f32,
        dt_secs: f32,
    ) -> PowerSample {
        let disk_mb_s = disk_bps as f32 / (1024.0 * 1024.0);
        let score = (cpu_pct + disk_mb_s + gpu_pct * 0.5).clamp(0.0, 100.0);

        let hist = self.entries.entry(key).or_default();
        hist.push(score, dt_secs);

        PowerSample {
            usage: PowerLevel::from_score(score),
            trend: PowerLevel::from_score(hist.ema),
            trend_score: hist.ema,
            history: *hist,
        }
    }

    pub(super) fn retain_alive(&mut self, alive: &HashSet<ProcKey>) {
        self.entries.retain(|k, _| alive.contains(k));
    }
}

fn quantize(v: f32) -> u8 {
    (v.clamp(0.0, 100.0) * 2.55).round() as u8
}

fn unpack_ring(ring: &[u8; TREND_BUCKETS], head: u8) -> [f32; TREND_BUCKETS] {
    let mut out = [0.0; TREND_BUCKETS];
    for i in 0..TREND_BUCKETS {
        let idx = (head as usize + 1 + i) % TREND_BUCKETS;
        out[i] = ring[idx] as f32 / 255.0;
    }
    out
}
