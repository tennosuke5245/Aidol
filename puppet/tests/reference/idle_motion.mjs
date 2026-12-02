// Idle motion signals for a 2D puppet: blink, breath, gaze drift, and per-parameter
// spring smoothing (gives follow-through: body lags head, head lags gaze).
// Pure functions + a seeded random source, so a test can replay the same run.
// Values are starting points; tune by eye on your own character.

export const DEFAULTS = {
  blink: { min: 1.8, max: 6.0, duration: 0.17, closeShare: 0.45, doubleChance: 0.18, doubleGap: 0.07 },
  breath: { min: 3.2, max: 4.6, inhale: 0.4, exhaleEnd: 0.88 },
  gaze: { centerChance: 0.45, x: 0.8, y: 0.5, min: 0.8, max: 3.3 },
  // [stiffness, damping ratio]; lower stiffness = slower, so the body trails the head
  springs: {
    gazeX: [260, 0.9], gazeY: [260, 0.9],
    angleX: [55, 0.72], angleY: [55, 0.72], angleZ: [45, 0.75],
    bodyAngleX: [14, 0.9], bodyAngleZ: [12, 0.9],
    default: [120, 0.95],
  },
};

export function rng(seed = 1) {
  let s = seed >>> 0;
  return () => {
    s = (s + 0x6d2b79f5) >>> 0;
    let x = Math.imul(s ^ (s >>> 15), 1 | s);
    x ^= x + Math.imul(x ^ (x >>> 7), 61 | x);
    return ((x ^ (x >>> 14)) >>> 0) / 4294967296;
  };
}

const smooth = (a, b, x) => { const t = Math.min(1, Math.max(0, (x - a) / (b - a))); return t * t * (3 - 2 * t); };
const between = (r, lo, hi) => lo + r() * (hi - lo);

export function createIdle({ seed = 1, ...over } = {}) {
  const cfg = {
    blink: { ...DEFAULTS.blink, ...over.blink },
    breath: { ...DEFAULTS.breath, ...over.breath },
    gaze: { ...DEFAULTS.gaze, ...over.gaze },
  };
  const r = rng(seed);
  const st = {
    t: 0,
    blink: { start: 1.5, double: false },
    breath: { phase: 0, period: between(r, cfg.breath.min, cfg.breath.max) },
    gaze: { x: 0, y: 0, next: 0 },
  };

  function blink() {
    const b = st.blink, c = cfg.blink;
    if (st.t < b.start) return 1;
    const x = (st.t - b.start) / c.duration;
    if (x >= 1) {
      if (b.double) { b.double = false; b.start = st.t + c.doubleGap; }
      else { b.start = st.t + between(r, c.min, c.max); b.double = r() < c.doubleChance; }
      return 1;
    }
    // close fast, open a little slower
    return x < c.closeShare ? 1 - x / c.closeShare : (x - c.closeShare) / (1 - c.closeShare);
  }

  function breath(dt) {
    const b = st.breath, c = cfg.breath;
    b.phase += dt / b.period;
    if (b.phase >= 1) { b.phase -= 1; b.period = between(r, c.min, c.max); }
    // inhale, slower exhale, short pause at the bottom; the period drifts so it never ticks
    if (b.phase < c.inhale) return smooth(0, c.inhale, b.phase);
    if (b.phase < c.exhaleEnd) return 1 - smooth(c.inhale, c.exhaleEnd, b.phase);
    return 0;
  }

  function gaze() {
    const g = st.gaze, c = cfg.gaze;
    if (st.t >= g.next) {
      const centre = r() < c.centerChance;
      g.x = centre ? 0 : (r() * 2 - 1) * c.x;
      g.y = centre ? 0 : (r() * 2 - 1) * c.y;
      g.next = st.t + between(r, c.min, c.max);
    }
    return [g.x, g.y];
  }

  return {
    step(dt) {
      st.t += dt;
      const [gazeX, gazeY] = gaze();
      return { t: st.t, eyeOpen: blink(), breath: breath(dt), gazeX, gazeY };
    },
  };
}

// Critically-damped-ish spring towards a target; call once per frame per parameter.
export function createSprings(table = DEFAULTS.springs) {
  const cur = {}, vel = {};
  return function follow(id, target, dt) {
    const [k, zeta] = table[id] ?? table.default;
    if (!(id in cur)) { cur[id] = target; vel[id] = 0; return target; }
    const c = 2 * Math.sqrt(k) * zeta;
    // sub-step so large frame times stay stable
    const n = Math.max(1, Math.ceil(dt / (1 / 240)));
    const h = dt / n;
    for (let i = 0; i < n; i++) {
      vel[id] += (k * (target - cur[id]) - c * vel[id]) * h;
      cur[id] += vel[id] * h;
    }
    return cur[id];
  };
}
