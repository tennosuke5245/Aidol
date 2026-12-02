// 用技能的 idle_motion.mjs 產生 Rust 版要逐位對齊的答案：node tests/reference/golden.mjs > tests/golden_idle.rs
import { createIdle, createSprings } from './idle_motion.mjs';
const num = (x) => { const s = String(x); return /[.e]/.test(s) ? s : s + '.0'; };
const lines = ['// 自動產生：node tests/reference/golden.mjs > tests/golden_idle.rs（不要手改）', '#![allow(dead_code)]'];
for (const seed of [1, 7]) {
  const idle = createIdle({ seed });
  const rows = [];
  for (let i = 0; i < 3600; i++) {
    const s = idle.step(1 / 60);
    if (i % 7 === 0) rows.push(`(${i}, ${num(s.eyeOpen)}, ${num(s.breath)}, ${num(s.gazeX)}, ${num(s.gazeY)})`);
  }
  lines.push(`pub const IDLE_SEED_${seed}: &[(usize, f64, f64, f64, f64)] = &[\n${rows.join(',\n')},\n];`);
}
// 彈簧：第一次到 0，之後追 1；每 10 幀插一個 0.05 秒的長幀
for (const [id, k, z] of [['ANGLE_X', 55, 0.72], ['ANGLE_Z', 45, 0.75], ['BODY_X', 14, 0.9], ['GAZE', 260, 0.9], ['OTHER', 120, 0.95]]) {
  const key = { ANGLE_X: 'angleX', ANGLE_Z: 'angleZ', BODY_X: 'bodyAngleX', GAZE: 'gazeX', OTHER: 'other' }[id];
  const f = createSprings();
  f(key, 0, 1 / 60);
  const v = [];
  for (let i = 0; i < 120; i++) v.push(num(f(key, 1, i % 10 === 9 ? 0.05 : 1 / 60)));
  lines.push(`pub const SPRING_${id}: (f64, f64, &[f64]) = (${num(k)}, ${num(z)}, &[${v.join(', ')}]);`);
}
console.log(lines.join('\n'));
