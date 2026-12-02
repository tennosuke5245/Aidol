#!/usr/bin/env node
// 把 puppet/（Rust 人偶核心）編成 WebAssembly，放到 src/puppet/puppet.wasm，並記錄原始碼與 wasm 的雜湊。
// bun test 會比對雜湊：改了 puppet/ 的程式卻沒重編，測試會失敗。
//
// 需要：Rust（rustup）與 wasm32 目標：rustup target add wasm32-unknown-unknown
// 用法：bun scripts/build-puppet.mjs            （或 node scripts/build-puppet.mjs）
//       bun scripts/build-puppet.mjs --check    只檢查 puppet.wasm 有沒有過期，不編譯
// 沒辦法裝 wasm32 目標時（例如離線），可以用 nightly 從原始碼編 core：
//       RUSTC_BOOTSTRAP=1 PUPPET_CARGO_FLAGS="-Zbuild-std=core" PUPPET_RUSTFLAGS="-Zlocation-detail=none" bun scripts/build-puppet.mjs
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { copyFileSync, readFileSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { puppetSourceHash } from './puppet-source-hash.mjs';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const crate = path.join(root, 'puppet');
const out = path.join(root, 'src', 'puppet', 'puppet.wasm');
const meta = path.join(root, 'src', 'puppet', 'puppet.wasm.json');
const sha256 = (data) => createHash('sha256').update(data).digest('hex');

if (process.argv.includes('--check')) {
  const recorded = JSON.parse(readFileSync(meta, 'utf8'));
  const source = puppetSourceHash(root);
  const wasm = sha256(readFileSync(out));
  if (recorded.source !== source || recorded.wasm !== wasm) {
    console.error('build-puppet：src/puppet/puppet.wasm 過期了（puppet/ 的程式改過），請跑 bun scripts/build-puppet.mjs');
    process.exit(1);
  }
  console.log('build-puppet：puppet.wasm 是最新的。');
  process.exit(0);
}

const run = (cmd, args, env = {}) => execFileSync(cmd, args, { cwd: crate, stdio: ['ignore', 'pipe', 'inherit'], encoding: 'utf8', env: { ...process.env, ...env } });
// 本機路徑不能留在 wasm 裡（會公開）：把家目錄和專案路徑換掉
const remap = [`--remap-path-prefix=${os.homedir()}=~`, `--remap-path-prefix=${root}=aidol`];
const rustflags = [process.env.RUSTFLAGS, ...remap, process.env.PUPPET_RUSTFLAGS].filter(Boolean).join(' ');
const extra = (process.env.PUPPET_CARGO_FLAGS || '').split(/\s+/).filter(Boolean);
try {
  run('cargo', ['build', '--release', '--target', 'wasm32-unknown-unknown', ...extra], { RUSTFLAGS: rustflags });
} catch {
  console.error('build-puppet：編譯失敗。確認裝了 Rust 與 wasm32 目標（rustup target add wasm32-unknown-unknown）。');
  process.exit(1);
}
const built = path.join(crate, 'target', 'wasm32-unknown-unknown', 'release', 'aidol_puppet.wasm');
const bytes = readFileSync(built);
const text = bytes.toString('latin1');
for (const needle of [os.homedir(), root, os.homedir().replace(/\\/g, '/'), root.replace(/\\/g, '/')]) {
  if (needle.length > 3 && text.includes(needle)) {
    console.error(`build-puppet：wasm 裡有本機路徑（${needle}），不能公開。`);
    process.exit(1);
  }
}
if (!WebAssembly.validate(bytes)) { console.error('build-puppet：編出來的 wasm 無效。'); process.exit(1); }
copyFileSync(built, out);
const rustc = run('rustc', ['--version']).trim();
const info = { engine: 'aidol-puppet', source: puppetSourceHash(root), wasm: sha256(bytes), bytes: bytes.length, rustc };
writeFileSync(meta, `${JSON.stringify(info, null, 2)}\n`);
console.log(`build-puppet：src/puppet/puppet.wasm ${bytes.length} bytes（${rustc}）`);
