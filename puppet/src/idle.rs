//! 待機動作：眨眼、呼吸、視線飄移、參數彈簧。
//! 逐行照 puppet-rigging-motion 技能的 idle_motion.mjs 移植（tests/reference/idle_motion.mjs），
//! 同一個 seed 產生的數字和 JS 版逐位相同（tests/behaviour.rs 的 golden 測試）。

use crate::math::{ceil, sqrt, smoothstep};

/// mulberry32：和 JS 版的 rng() 相同。
#[derive(Clone, Copy)]
pub struct Rng {
    s: u32,
}

impl Rng {
    pub const fn new(seed: u32) -> Self {
        Rng { s: seed }
    }
    pub fn next(&mut self) -> f64 {
        self.s = self.s.wrapping_add(0x6d2b_79f5);
        let s = self.s;
        let mut x = (s ^ (s >> 15)).wrapping_mul(1 | s);
        x ^= x.wrapping_add((x ^ (x >> 7)).wrapping_mul(61 | x));
        ((x ^ (x >> 14)) as f64) / 4294967296.0
    }
    fn between(&mut self, lo: f64, hi: f64) -> f64 {
        lo + self.next() * (hi - lo)
    }
}

#[derive(Clone, Copy)]
pub struct BlinkCfg { pub min: f64, pub max: f64, pub duration: f64, pub close_share: f64, pub double_chance: f64, pub double_gap: f64 }
#[derive(Clone, Copy)]
pub struct BreathCfg { pub min: f64, pub max: f64, pub inhale: f64, pub exhale_end: f64 }
#[derive(Clone, Copy)]
pub struct GazeCfg { pub center_chance: f64, pub x: f64, pub y: f64, pub min: f64, pub max: f64 }

pub const BLINK: BlinkCfg = BlinkCfg { min: 1.8, max: 6.0, duration: 0.17, close_share: 0.45, double_chance: 0.18, double_gap: 0.07 };
pub const BREATH: BreathCfg = BreathCfg { min: 3.2, max: 4.6, inhale: 0.4, exhale_end: 0.88 };
pub const GAZE: GazeCfg = GazeCfg { center_chance: 0.45, x: 0.8, y: 0.5, min: 0.8, max: 3.3 };

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IdleOut {
    pub t: f64,
    pub eye_open: f64,
    pub breath: f64,
    pub gaze_x: f64,
    pub gaze_y: f64,
}

#[derive(Clone, Copy)]
pub struct Idle {
    r: Rng,
    t: f64,
    blink_start: f64,
    blink_double: bool,
    breath_phase: f64,
    breath_period: f64,
    gaze_x: f64,
    gaze_y: f64,
    gaze_next: f64,
}

impl Idle {
    /// 全部是 0（給 wasm 的全域變數）；用之前要用 Idle::new 換掉。
    pub const fn zeroed() -> Self {
        Idle { r: Rng::new(0), t: 0.0, blink_start: 0.0, blink_double: false, breath_phase: 0.0, breath_period: 0.0, gaze_x: 0.0, gaze_y: 0.0, gaze_next: 0.0 }
    }

    pub fn new(seed: u32) -> Self {
        let mut r = Rng::new(seed);
        let period = r.between(BREATH.min, BREATH.max);
        Idle { r, t: 0.0, blink_start: 1.5, blink_double: false, breath_phase: 0.0, breath_period: period, gaze_x: 0.0, gaze_y: 0.0, gaze_next: 0.0 }
    }

    pub(crate) fn blink_in_progress(&self) -> bool {
        self.t > self.blink_start && self.t < self.blink_start + BLINK.duration
    }

    fn blink(&mut self) -> f64 {
        let c = BLINK;
        if self.t < self.blink_start {
            return 1.0;
        }
        let x = (self.t - self.blink_start) / c.duration;
        if x >= 1.0 {
            if self.blink_double {
                self.blink_double = false;
                self.blink_start = self.t + c.double_gap;
            } else {
                self.blink_start = self.t + self.r.between(c.min, c.max);
                self.blink_double = self.r.next() < c.double_chance;
            }
            return 1.0;
        }
        // 閉得快、張開稍慢
        if x < c.close_share { 1.0 - x / c.close_share } else { (x - c.close_share) / (1.0 - c.close_share) }
    }

    fn breath(&mut self, dt: f64) -> f64 {
        let c = BREATH;
        self.breath_phase += dt / self.breath_period;
        if self.breath_phase >= 1.0 {
            self.breath_phase -= 1.0;
            self.breath_period = self.r.between(c.min, c.max);
        }
        // 吸氣、比較慢的吐氣、底部短暫停頓；週期每次不同，不會看出節拍
        if self.breath_phase < c.inhale {
            return smoothstep(0.0, c.inhale, self.breath_phase);
        }
        if self.breath_phase < c.exhale_end {
            return 1.0 - smoothstep(c.inhale, c.exhale_end, self.breath_phase);
        }
        0.0
    }

    fn gaze(&mut self) -> (f64, f64) {
        let c = GAZE;
        if self.t >= self.gaze_next {
            let centre = self.r.next() < c.center_chance;
            self.gaze_x = if centre { 0.0 } else { (self.r.next() * 2.0 - 1.0) * c.x };
            self.gaze_y = if centre { 0.0 } else { (self.r.next() * 2.0 - 1.0) * c.y };
            self.gaze_next = self.t + self.r.between(c.min, c.max);
        }
        (self.gaze_x, self.gaze_y)
    }

    /// 馬上眨一次眼（大幅轉頭時用）：正在眨、或下一次本來就快到了，就不另外插一次。
    pub fn force_blink(&mut self) {
        if self.t < self.blink_start && self.blink_start - self.t > 0.3 {
            self.blink_start = self.t;
            self.blink_double = false;
        }
    }

    pub fn step(&mut self, dt: f64) -> IdleOut {
        self.t += dt;
        let (gaze_x, gaze_y) = self.gaze();
        let eye_open = self.blink();
        let breath = self.breath(dt);
        IdleOut { t: self.t, eye_open, breath, gaze_x, gaze_y }
    }
}

/// 一個參數的彈簧（[硬度, 阻尼比]）。第一次呼叫直接到目標，之後以 1/240 秒的小步追。
#[derive(Clone, Copy)]
pub struct Spring {
    pub cur: f64,
    pub vel: f64,
    pub ready: bool,
}

impl Spring {
    pub const fn new() -> Self {
        Spring { cur: 0.0, vel: 0.0, ready: false }
    }

    pub fn snap(&mut self, target: f64) {
        self.cur = target;
        self.vel = 0.0;
        self.ready = true;
    }

    pub fn follow(&mut self, k: f64, zeta: f64, target: f64, dt: f64) -> f64 {
        if !self.ready {
            self.snap(target);
            return target;
        }
        let c = 2.0 * sqrt(k) * zeta;
        let n0 = ceil(dt / (1.0 / 240.0));
        let n = if n0 < 1.0 { 1.0 } else { n0 };
        let h = dt / n;
        let mut i = 0.0;
        while i < n {
            self.vel += (k * (target - self.cur) - c * self.vel) * h;
            self.cur += self.vel * h;
            i += 1.0;
        }
        self.cur
    }
}
