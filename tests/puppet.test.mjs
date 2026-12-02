// 會動的人偶（第 1 期起）：puppet.wasm 是不是最新的、琳的部件檔對得上、wasm 在 JS 這邊動得起來（含晃動、髮束鏈、主擺錘與果凍）。
// 引擎本身的行為（待機、彈簧、轉頭、眨眼、晃動、重力、果凍）在 Rust 那邊測：cd puppet && cargo test
import test from 'node:test';
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { puppetSourceHash } from '../scripts/puppet-source-hash.mjs';
import { AUTO, createPuppet, loadEngine, parsePose } from '../src/puppet/runtime.js';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const wasm = readFileSync(path.join(root, 'src/puppet/puppet.wasm'));
const meta = JSON.parse(readFileSync(path.join(root, 'src/puppet/puppet.wasm.json'), 'utf8'));
const rigDir = path.join(root, 'src/assets/puppet/rin');
const rig = JSON.parse(readFileSync(path.join(rigDir, 'puppet.json'), 'utf8'));

test('puppet.wasm 是用目前的 puppet/ 原始碼編的', () => {
  assert.equal(meta.source, puppetSourceHash(root), 'puppet/ 改過了：請跑 bun scripts/build-puppet.mjs');
  assert.equal(meta.wasm, createHash('sha256').update(wasm).digest('hex'));
  assert.equal(WebAssembly.Module.imports(new WebAssembly.Module(wasm)).length, 0, 'wasm 不需要任何外部函式');
  // 引擎的全域變數要全部是 0（放進 bss）；有一個欄位不是 0，整個引擎的緩衝區就會塞進檔案（約 600 KB）
  assert.ok(wasm.length < 64 * 1024, `puppet.wasm 應該只有幾十 KB，實際 ${wasm.length} bytes`);
});

test('wasm 裡沒有本機路徑', () => {
  const text = wasm.toString('latin1');
  for (const local of [os.homedir(), root]) assert.ok(!text.includes(local), '這台電腦的路徑');
  // 編譯工具鏈的路徑（核心函式庫的錯誤位置）也不行
  assert.doesNotMatch(text, /\.rustup|\.cargo|rustlib|[A-Za-z]:\\/);
});

// WebP 的寬高（無損 VP8L 或延伸 VP8X）
function webpSize(file) {
  const b = readFileSync(file);
  assert.equal(b.toString('ascii', 0, 4), 'RIFF');
  assert.equal(b.toString('ascii', 8, 12), 'WEBP');
  const chunk = b.toString('ascii', 12, 16);
  if (chunk === 'VP8L') {
    const bits = b.readUInt32LE(21);
    return [(bits & 0x3fff) + 1, ((bits >> 14) & 0x3fff) + 1];
  }
  if (chunk === 'VP8X') return [b.readUIntLE(24, 3) + 1, b.readUIntLE(27, 3) + 1];
  throw new Error(`${file}: ${chunk}`);
}

test('琳的部件：每個檔案都在，大小和 puppet.json 一致', () => {
  assert.equal(rig.format, 'aidol-puppet-lab');
  assert.equal(rig.version, 8);
  assert.ok(rig.parts.length >= 20, `部件 ${rig.parts.length} 個`);
  assert.equal(new Set(rig.parts.map((part) => part.id)).size, rig.parts.length, '部件編號不重複');
  for (const part of rig.parts) {
    assert.deepEqual(webpSize(path.join(rigDir, part.file)), [part.w, part.h], part.id);
    assert.ok(part.x >= 0 && part.y >= 0 && part.x + part.w <= rig.canvas.w && part.y + part.h <= rig.canvas.h, part.id);
  }
  // 畫的順序：後髮在最下面、前髮在最上面；瞳在白目後面才畫（白目先寫 stencil）；領子蓋在吊帶上
  const order = rig.parts.map((part) => part.id);
  // 髮根跟著後髮，顎旁暗層則稍微隨臉轉，接住前方鬢髮與後髮之間露出的部分。
  assert.deepEqual(order.slice(0, 2), ['hair_back_fill', 'hair_back']);
  const [fill, back0] = rig.parts.slice(0, 2);
  assert.equal(fill.role, back0.role);
  assert.deepEqual(fill.grid, back0.grid);
  assert.equal(fill.depth[0], back0.depth[0]);
  assert.ok(back0.depth[1] < 0 && fill.depth[1] > 0 && fill.depth[1] < 1, '外層後髮往後退，顎旁暗層跟著臉轉一部分');
  assert.ok(!rig.sways.some((sway) => sway.binds.some((b) => b.part === 'hair_back_fill')), '暗色後髮不晃');
  // 前髮（第 1.2 期）：一束一束的髮束，最上面是頭頂那塊（bangs_cap，蓋住髮束的髮根）
  const strands = rig.parts.filter((part) => ['hairFront', 'hairSide'].includes(part.role) && part.id !== 'ahoge' && part.id !== 'bangs_cap').map((part) => part.id);
  assert.ok(strands.length >= 8, `前髮拆成 ${strands.length} 束`);
  const firstFront = Math.min(...strands.map((id) => order.indexOf(id)));
  const lastFront = order.indexOf('bangs_cap');
  assert.ok(lastFront > Math.max(...strands.map((id) => order.indexOf(id))), '頭頂那塊蓋在髮束上面');
  // 呆毛在前髮後面（根部插在頭頂的頭髮裡）
  assert.ok(firstFront > order.indexOf('face') && order.indexOf('ahoge') < firstFront);
  assert.ok(order.indexOf('collar') > order.indexOf('apron') && order.indexOf('apron') > order.indexOf('shirt'));
  for (const side of [0, 1]) assert.ok(order.indexOf(`eye_white_${side}`) < order.indexOf(`iris_${side}`));
  // 眼睛、眉毛畫在瀏海上面（透け目、透け眉：原圖的眼尾翹起、眉毛都畫在髮絲上）；雙眼皮的線在瀏海下面
  for (const side of [0, 1]) {
    for (const id of [`eye_white_${side}`, `lash_upper_${side}`, `brow_${side}`]) assert.ok(order.indexOf(id) > lastFront, `${id} 在瀏海上面`);
    assert.ok(order.indexOf(`crease_${side}`) > order.indexOf('face') && order.indexOf(`crease_${side}`) < firstFront, `crease_${side}`);
  }
  // 呆毛用 curl（整根繞根部轉，形狀不會被拉長），髮尾有 lead（轉頭時慢半拍）
  const ahoge = rig.sways.find((sway) => sway.id === 'ahoge');
  assert.equal(ahoge.binds[0].kind, 'curl');
  assert.ok(ahoge.lead > 0);
  for (const eye of rig.eyes) assert.equal(eye.lid.top.length, eye.lid.bottom.length);
  // 晃動：每一顆都套在存在的部件上；頭髮、耳朵、呆毛、瞳、圍裙都有
  for (const sway of rig.sways) for (const b of sway.binds) assert.ok(order.includes(b.part), `${sway.id} → ${b.part}`);
  const bound = new Set(rig.sways.flatMap((sway) => sway.binds.map((b) => b.part)));
  for (const id of [...strands, 'hair_back', 'hair_shadow', 'ear_0', 'ear_1', 'ahoge', 'iris_0', 'iris_1', 'apron']) assert.ok(bound.has(id), `${id} 沒有晃動`);
  // 髮束鏈：每一束一條鏈（第一顆的 chain bind 套在那一束上），parent 都是緊接在前面的那一顆
  for (const id of strands) {
    const first = rig.sways.findIndex((sway) => sway.binds.some((b) => b.part === id && b.kind === 'chain'));
    assert.ok(first >= 0 && rig.sways[first].parent === undefined, `${id} 的鏈`);
    let n = 1;
    while (rig.sways[first + n]?.parent === rig.sways[first + n - 1].id) n++;
    assert.ok(n >= 2 && n <= 6, `${id} 的鏈有 ${n} 段`);
    // 第 1.3 期：每一段都跟著主擺錘（前髮或側髮那一條，比它早加），不跑自己的物理 → 整片一起擺
    for (let j = 0; j < n; j++) {
      const s = rig.sways[first + j];
      if (rig.parts.find(part => part.id === id).role === 'hairSide') assert.equal(s.attach, 'hairSide', s.id);
      const m = rig.sways.findIndex((sway) => sway.id === s.master);
      assert.ok(m >= 0 && m < first && /^(front|side)_m\d$/.test(s.master) && rig.sways[m].master === undefined, `${s.id} 的主擺錘 ${s.master}`);
      assert.ok(Math.abs(s.amp) <= 1.5, `${s.id} amp ${s.amp}`);
    }
  }
  // 外層：每一組髮束（X2，swing）、整片前髮連頭頂那塊（X1，bend）、上下甩（Y，squash）都在髮束自己的 chain 後面
  const bindsOf = (id) => rig.sways.flatMap((sway, i) => sway.binds.filter((b) => b.part === id).map((b) => ({ ...b, i })));
  for (const id of strands) {
    const kinds = bindsOf(id).map((b) => b.kind);
    assert.equal(kinds[0], 'chain', `${id}：chain 在最前面`);
    assert.ok(kinds.includes('bend') && kinds.includes('squash'), `${id}：X1、Y`);
  }
  assert.deepEqual(bindsOf('bangs_cap').map((b) => b.kind), ['bend', 'squash'], '頭頂那塊跟著整片前髮動（第 1.2 期是不動的）');
  // 瀏海影子跟著蓋在它上面的那幾束（分欄的 chain）
  assert.ok(bindsOf('hair_shadow').filter((b) => b.kind === 'chain' && Number.isFinite(b.col)).length >= 3);
  // 後髮（中層，第 1.4 期）：三欄、每欄 3 段的鏈，跟著後髮自己的主擺錘（back_m0～2，和瀏海同一個相位）；
  // 從屬的質點沒有 px 的上限，倍數要小（第 1.3 期整欄 1 倍跟著轉，甩出 100 px、脖子旁邊露出背景）
  const backMasters = rig.sways.filter((sway) => /^back_m\d$/.test(sway.id));
  assert.equal(backMasters.length, 3);
  assert.equal(new Set(backMasters.map((sway) => sway.spring.join(','))).size, 1, '後髮主擺錘三段一樣快');
  const back = rig.sways.filter((sway) => /^back_(left|mid|right)_\d$/.test(sway.id));
  assert.equal(back.length, 9);
  for (const s of back) {
    const m = rig.sways.findIndex((sway) => sway.id === s.master);
    assert.ok(/^back_m\d$/.test(s.master) && m >= 0 && m < rig.sways.indexOf(s) && s.amp > 0 && s.amp <= 0.45, `${s.id} 跟著 ${s.master}，倍數 ${s.amp}`);
  }
  // 第 1.5 期：後髮也接前髮的 Y（點頭時中層和前髮、側邊長髮束一起上下飄，不會互相滑）；chain 在前、squash 在後
  assert.deepEqual(bindsOf('hair_back').map((b) => b.kind), ['chain', 'chain', 'chain', 'squash']);
  assert.ok(rig.sways.filter((sway) => sway.twitch).length === 2, '兩隻耳朵會自己抖');
});

test('網址姿勢參數', () => {
  assert.deepEqual(parsePose('ax:0.5,ay:-1,eye:0.2,gx:1,bogus:3,az:x'), { angleX: 0.5, angleY: -1, eyeOpen0: 0.2, eyeOpen1: 0.2, gazeX: 1 });
  assert.equal(parsePose(null), null);
  assert.deepEqual(parsePose(''), {});
});

// 在畫面實際繪製的三角形內插，讓原畫上的筆畫隨網格移動。
function meshSampler(puppet) {
  const indices = puppet.indices();
  return (id, x, y) => {
    const part = puppet.parts.find(p => p.id === id);
    const [cols, rows] = part.grid;
    const gx = (x - part.x) * cols / part.w, gy = (y - part.y) * rows / part.h;
    const col = Math.min(Math.floor(gx), cols - 1), row = Math.min(Math.floor(gy), rows - 1);
    const u = gx - col, v = gy - row;
    const firstTriangle = u + v <= 1;
    const weights = firstTriangle ? [1 - u - v, v, u] : [1 - v, 1 - u, u + v - 1];
    const first = part.firstIndex + (row * cols + col) * 6 + (firstTriangle ? 0 : 3);
    const positions = puppet.positions();
    return [0, 1].map(axis => weights.reduce((sum, w, i) => sum + w * positions[2 * indices[first + i] + axis], 0));
  };
}

test('琳斜轉時原畫的暖影跟著下巴，落在頸部輪廓內', async () => {
  const puppet = createPuppet(await loadEngine(wasm), rig);
  const shadow = rig.parts.find(p => p.id === 'neck_cast_shadow');
  assert.equal(shadow.shadowOn, 'neck');
  const order = rig.parts.map(p => p.id);
  assert.ok(order.indexOf('neck') < order.indexOf(shadow.id) && order.indexOf(shadow.id) < order.indexOf('chin_shadow'));
  puppet.auto(0);
  const sample = meshSampler(puppet);
  for (const [angleX, angleY, angleZ] of [[0, 0, 0], [-0.76, 0.85, 1], [0.97, 0.95, -1], [-1, -1, 1], [1, -1, -1]]) {
    puppet.pose({ angleX, angleY, angleZ });
    puppet.snap();
    const [jawX, jawY] = sample('chin_shadow', 514, 732);
    const [shadeX, shadeY] = sample(shadow.id, 514, 765);
    assert.ok(Math.abs(shadeX - jawX) < 12, '影尖跟著下巴左右轉');
    assert.ok(shadeY - jawY > 22 && shadeY - jawY < 44, '抬頭與低頭仍看得到一層頸影');
  }
});

test('琳點頭或斜著低頭時頭頂跟隨雙眼，下巴仍有透視縮短', async () => {
  const puppet = createPuppet(await loadEngine(wasm), rig);
  puppet.auto(AUTO.physics);
  const sample = meshSampler(puppet);
  function landmarks() {
    return {
      crown: sample('bangs_cap', 490, 159)[1], parting: sample('bangs_cap', 518, 180)[1],
      eyes: (sample('iris_0', 426, 514)[1] + sample('iris_1', 601, 514)[1]) / 2,
      chin: sample('face', 516, 710)[1], ear: sample('ear_0', 226, 110)[1],
      cowlick: sample('ahoge', 516, 163)[1],
    };
  }
  const advance = frames => { for (let i = 0; i < frames; i++) puppet.step(1 / 30); };
  for (const angleX of [-1, 0, 1]) {
    puppet.pose({ angleX, angleY: 0 });
    puppet.snap();
    const rest = landmarks();
    for (const angleY of [-1, 1]) {
      puppet.set('angleY', angleY);
      advance(15);
      const pose = landmarks();
      const delta = name => pose[name] - rest[name];
      const scale = (a, b) => (pose[b] - pose[a]) / (rest[b] - rest[a]);
      const where = `x=${angleX}, y=${angleY}`;
      for (const name of Object.keys(rest)) assert.ok(-angleY * delta(name) > 3, `${where}: ${name} 一起點頭`);
      for (const name of ['parting', 'ear', 'cowlick']) {
        assert.ok(Math.abs(delta(name) - delta('crown')) < 4, `${where}: ${name} 跟隨頭頂`);
      }
      assert.ok(scale('crown', 'eyes') > 0.93 && scale('crown', 'eyes') < 1.035, `${where}: 額頭比例`);
      assert.ok(Math.abs(scale('crown', 'chin') - 1) < 0.055, `${where}: 頭部全長`);
      if (angleY < 0) {
        assert.ok(scale('eyes', 'chin') > 0.94 && scale('eyes', 'chin') < 0.99, `${where}: 下半臉略為縮短`);
      }
      puppet.set('angleY', 0);
      advance(60);
      const returned = landmarks();
      for (const name of Object.keys(rest)) assert.ok(Math.abs(returned[name] - rest[name]) < 0.5, `${where}: ${name} 回正`);
    }
  }
});

test('琳轉頭時兩側髮束保有寬度，點頭時後髮保有長度', async () => {
  const puppet = createPuppet(await loadEngine(wasm), rig);
  puppet.auto(0);
  puppet.snap();
  const base = puppet.positions().slice();
  const indices = puppet.indices();

  // 取原圖可見筆畫所在的網格邊，中點最接近 (x, y)；量帶方向的長度也能抓到翻面。
  function checkEdge(id, x, y, vertical) {
    const part = puppet.parts.find(p => p.id === id);
    const [cols, rows] = part.grid;
    const gridX = (x - part.x) * cols / part.w;
    const gridY = (y - part.y) * rows / part.h;
    const col = vertical ? Math.round(gridX) : Math.floor(gridX);
    const row = vertical ? Math.floor(gridY) : Math.round(gridY);
    const first = indices[part.firstIndex] + row * (cols + 1) + col;
    const next = first + (vertical ? cols + 1 : 1);
    const axis = vertical ? 1 : 0;
    const span = positions => positions[2 * next + axis] - positions[2 * first + axis];
    for (const direction of [-1, 1]) {
      puppet.pose({ angleX: vertical ? 0 : direction, angleY: vertical ? direction : 0 });
      puppet.snap();
      const scale = span(puppet.positions()) / span(base);
      assert.ok(scale >= 0.5 && scale <= 1.65, `${id} ${direction}: ${scale.toFixed(2)}`);
    }
  }

  checkEdge('d_long_left', 334, 495, false);
  checkEdge('m_long_right', 693, 515, false);
  checkEdge('hair_back', 271, 489, true);
});

// 跨原畫兩側的鬢髮取樣，每列依序是高度與左右墨線的 x。jaw 是下顎墨線在高度 650、675 的 x。
const sideLocks = [
  { id: 'd_long_left', widths: [[490, 277, 359], [570, 302, 381], [650, 356, 383]], tip: 390, jaw: [398, 433], temple: 323.5 },
  { id: 'm_long_right', widths: [[490, 675, 749], [570, 652, 725], [650, 649, 680]], tip: 645, jaw: [625, 591], temple: 686 },
];

test('琳左右轉頭時鬢髮維持束寬，髮尖沿著下顎輪廓移動', async () => {
  const puppet = createPuppet(await loadEngine(wasm), rig);
  puppet.auto(0);
  const sample = meshSampler(puppet);
  function jawDistance({ id, tip, jaw }) {
    const [x, y] = sample(id, tip, 685);
    const [ax, ay] = sample('face', jaw[0], 650);
    const [bx, by] = sample('face', jaw[1], 675);
    const dx = bx - ax, dy = by - ay;
    const t = Math.max(0, Math.min(1, ((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy)));
    return Math.hypot(x - ax - t * dx, y - ay - t * dy);
  }
  const restDistances = sideLocks.map(jawDistance);
  for (const [direction, pitch] of [[-1, 0], [1, 0], [-1, -0.5], [1, 0.5]]) {
    puppet.pose({ angleX: direction, angleY: pitch });
    puppet.snap();
    for (const [index, lock] of sideLocks.entries()) {
      const { id, widths, tip } = lock;
      for (const [y, left, right] of widths) {
        const width = (sample(id, right, y)[0] - sample(id, left, y)[0]) / (right - left);
        assert.ok(width > 0.73 && width < 1.37, `${id} 轉向 ${direction}，高度 ${y} 的束寬 ${width}`);
      }
      const travel = (part, x) => direction * (sample(part, x, 685)[0] - x);
      const backGap = travel(id, tip) - travel('hair_back', tip);
      const distance = jawDistance(lock);
      assert.ok(Math.abs(distance - restDistances[index]) < 4, `${id} 髮尖到下顎輪廓的距離 ${distance}`);
      assert.ok(backGap > 23, `${id} 髮尖與後髮仍有前後層次 ${backGap}`);
    }
  }
});

test('琳換方向時鬢髮的末段比太陽穴晚擺，回彈後收住', async () => {
  const on = createPuppet(await loadEngine(wasm), rig);
  const off = createPuppet(await loadEngine(wasm), rig);
  on.auto(AUTO.physics);
  off.auto(0);
  const moving = meshSampler(on), rigid = meshSampler(off);
  for (const start of [-1, 1]) {
    for (const puppet of [on, off]) {
      puppet.set('angleX', start);
      puppet.snap();
      puppet.set('angleX', -start);
    }
    const records = sideLocks.map(() => []);
    for (let frame = 0; frame < 100; frame++) {
      on.step(1 / 60);
      off.step(1 / 60);
      const lag = (id, x, y) => start * (moving(id, x, y)[0] - rigid(id, x, y)[0]);
      sideLocks.forEach(({ id, temple, tip }, i) => {
        records[i].push([lag(id, temple, 405), lag(id, tip, 685), lag('hair_back', tip, 685)]);
      });
    }
    for (const [i, frames] of records.entries()) {
      const id = sideLocks[i].id;
      const root = frames.map(row => row[0]), tip = frames.map(row => row[1]);
      const rootPeak = Math.max(...root), tipPeak = Math.max(...tip);
      assert.ok(rootPeak < 8 && tipPeak > 12 && tipPeak < 30, `${id} 太陽穴與髮尾慢了 ${rootPeak}、${tipPeak} px`);
      assert.ok(tip.indexOf(tipPeak) > root.indexOf(rootPeak), `${id} 髮尾晚於太陽穴擺到最遠`);
      assert.ok(frames.every(([, lock, back]) => Math.abs(lock - back) < 10), `${id} 髮尾和後髮的擺幅相近`);
      assert.ok(Math.min(...tip) < -1 && Math.abs(tip.at(-1)) < 1, `${id} 髮尾回彈後停住`);
    }
  }
});

test('琳換向與斜低頭時兩鬢的交接線連續，下巴旁的髮尾仍可獨立甩動', async () => {
  const puppet = createPuppet(await loadEngine(wasm), rig);
  const freeRig = { ...rig, version: 6 };
  delete freeRig.seams;
  const free = createPuppet(await loadEngine(wasm), freeRig);
  const sewn = meshSampler(puppet), unsewn = meshSampler(free);
  const contacts = [
    ['d_long_left', 'b_upper_left', 354, 302], ['d_long_left', 'c_outer_left', 283, 439],
    ['d_long_left', 'e_purple', 368, 513], ['m_long_right', 'j_white', 677, 501],
    ['m_long_right', 'k_navy', 746, 459],
    ['l_pink', 'k_navy', 779, 437],
  ];
  for (const p of [puppet, free]) { p.auto(AUTO.physics); p.set('angleX', 1); p.snap(); }
  for (const [turn, pitch, roll] of [[-1, 0, 0], [1, -0.9, 0.4], [-1, 0.5, -0.4], [0, 0, 0]]) {
    for (const p of [puppet, free]) p.pose({ angleX: turn, angleY: pitch, angleZ: roll });
    for (let frame = 0; frame < 36; frame++) {
      puppet.step(1 / 60); free.step(1 / 60);
      for (const [side, upper, x, y] of contacts) {
        const [sx, sy] = sewn(side, x, y), [ux, uy] = sewn(upper, x, y);
        const distance = Math.hypot(sx - ux, sy - uy);
        assert.ok(distance < 8, `${side}、${upper} 在 (${x}, ${y}) 錯開 ${distance} px`);
      }
      for (const { id, tip } of sideLocks) assert.deepEqual(sewn(id, tip, 685), unsewn(id, tip, 685));
    }
  }
});

test('琳左右搖頭時髮心跟著轉，高光上下的橫移平順銜接', async () => {
  const puppet = createPuppet(await loadEngine(wasm), rig);
  puppet.auto(0);
  const sample = meshSampler(puppet);
  const x = 515;
  for (const direction of [-1, 1]) {
    puppet.pose({ angleX: direction, bodyX: -0.6 * direction });
    puppet.snap();
    const shift = (part, y) => direction * (sample(part, x, y)[0] - x);
    // 正面畫上可見的髮心墨線，以及同一束瀏海跨過高光的幾個位置。
    const crown = shift('bangs_cap', 175);
    const band = [280, 300, 320, 340].map(y => shift('h_sweep', y));
    assert.ok(crown > 4 && crown < band[0], `髮心橫移 ${crown} px、瀏海上方 ${band[0]} px`);
    for (let i = 1; i < band.length; i++) {
      const shear = (band[i] - band[i - 1]) / 20;
      assert.ok(shear > 0 && shear < 0.32, `高光附近的橫移梯度 ${shear}`);
    }
  }
});

test('琳眨眼時上下瞼一起收合，外眼角收短，目頭連成平順的墨線', async () => {
  const puppet = createPuppet(await loadEngine(wasm), rig);
  puppet.auto(0);
  const sample = meshSampler(puppet);
  // 探針落在原圖兩眼的真實墨線上。瞳孔上方的上睫毛厚約 10 px，外眼角的尖筆長約 40 px。
  const marks = [
    { center: 427, wing: 381, join: 447, tip: 470, tipY: 507 },
    { center: 603, wing: 648, join: 582, tip: 559, tipY: 508 },
  ];
  for (const open of [1, 0.75, 0.5, 0.25, 0]) {
    puppet.pose({ eyeOpen0: open, eyeOpen1: open });
    puppet.snap();
    for (const [side, { center, wing, join, tip, tipY }] of marks.entries()) {
      const upper = (x, y) => sample(`lash_upper_${side}`, x, y)[1];
      const lower = (x, y) => sample(`lash_lower_${side}`, x, y)[1];
      const upperEdge = upper(center, 484);
      const lowerEdge = lower(center, 548);
      const where = `眼 ${side} 開度 ${open}`;
      assert.ok(Math.abs(lowerEdge - upperEdge - 64 * open) < 4, `${where} 兩瞼間距 ${lowerEdge - upperEdge}`);
      if (open <= 0.5) {
        assert.ok(upperEdge > 495 && lowerEdge < 541, `${where} 上下眼瞼應一起向中間收`);
        assert.ok(Math.abs(upper(tip, tipY) - upper(join, 490)) < 15, `${where} 目頭沒有向上折起`);
      }
      if (open === 0) {
        assert.ok(upperEdge > 512 && upperEdge < 533, `${where} 兩瞼在眼睛下半部相接`);
        assert.ok(Math.abs(upper(join, 490) - lower(join, 546)) < 4, `${where} 靠目頭的上下墨線相接`);
        const line = upper(center, 484) - upper(center, 474);
        const hook = upper(wing, 524) - upper(wing, 484);
        assert.ok(line > 1.5 && line < 8.5, `${where} 閉眼主筆厚 ${line} px`);
        assert.ok(hook >= 0 && hook < 20, `${where} 外眼角尖筆長 ${hook} px`);
      }
    }
  }
});

test('琳單眼閉合時保留另一眼的開度，斜向快速轉頭時閉眼遮罩維持零面積', async () => {
  const puppet = createPuppet(await loadEngine(wasm), rig);
  puppet.auto(AUTO.physics);
  const indices = puppet.indices();
  const whites = [0, 1].map(side => puppet.parts.find(part => part.id === `eye_white_${side}`));
  // 直接量 WebGL 遮罩網格每一欄的首尾兩點，轉頭時同時檢查橫向與縱向。
  function columnHeights(part) {
    const [cols, rows] = part.grid;
    const pos = puppet.positions();
    return Array.from({ length: cols + 1 }, (_, col) => {
      const top = 2 * (indices[part.firstIndex] + col);
      const bottom = top + 2 * rows * (cols + 1);
      return Math.hypot(pos[top] - pos[bottom], pos[top + 1] - pos[bottom + 1]);
    });
  }
  for (const closed of [0, 1]) {
    puppet.pose({ angleX: -1, angleY: 0.6, eyeOpen0: 1, eyeOpen1: 1 });
    puppet.snap();
    const other = whites[1 - closed];
    const openHeights = columnHeights(other);
    puppet.set(`eyeOpen${closed}`, 0);
    puppet.snap();
    assert.deepEqual(columnHeights(other), openHeights, '另一眼保留原本的開度');
    puppet.pose({ angleX: 1, angleY: -0.6 });
    for (let i = 0; i < 36; i++) {
      puppet.step(1 / 60);
      assert.ok(Math.max(...columnHeights(whites[closed])) < 0.001, `眼 ${closed} 換向第 ${i + 1} 幀白目收在同一條線上`);
      assert.ok(Math.max(...columnHeights(other)) > 30, '另一眼仍張開');
    }
  }
});

test('琳自然眨眼以每秒 30 幀播放時，中途能看見雙瞼接觸，之後完整張開', async () => {
  const puppet = createPuppet(await loadEngine(wasm), rig);
  puppet.auto(AUTO.blink | AUTO.physics);
  puppet.snap();
  const sample = meshSampler(puppet);
  let partlyClosed = false;
  let touched = false;
  for (let frame = 0; frame < 30 * 8; frame++) {
    puppet.step(1 / 30);
    const edge = sample('eye_white_0', 427, 483);
    const lower = sample('eye_white_0', 427, 547);
    const gap = Math.hypot(edge[0] - lower[0], edge[1] - lower[1]);
    if (gap > 1 && gap < 60) partlyClosed = true;
    if (partlyClosed && gap < 0.001) touched = true;
    if (touched && gap > 63.5) return;
  }
  assert.fail('自然眨眼須依序經過半閉、合攏與張開');
});

test('琳在 wasm 裡動得起來：正面和原圖一樣，轉頭時前髮移最多，閉眼時睫毛往下', async () => {
  const engine = await loadEngine(wasm);
  const puppet = createPuppet(engine, rig);
  assert.equal(puppet.vertexCount, rig.parts.reduce((n, p) => n + (p.grid[0] + 1) * (p.grid[1] + 1), 0));
  const uvs = puppet.uvs();
  const base = Float32Array.from(puppet.positions());
  // 正面：每個頂點都在部件方格的位置上
  rig.parts.forEach((part, i) => {
    const first = rig.parts.slice(0, i).reduce((n, p) => n + (p.grid[0] + 1) * (p.grid[1] + 1), 0);
    const k = first + (part.grid[0] + 1) * (part.grid[1] + 1) - 1; // 右下角
    assert.ok(Math.abs(base[k * 2] - (part.x + part.w)) < 1e-3 && Math.abs(base[k * 2 + 1] - (part.y + part.h)) < 1e-3, part.id);
    assert.equal(uvs[k * 2], 1);
  });
  const range = (id) => {
    const index = rig.parts.findIndex((p) => p.id === id);
    const first = rig.parts.slice(0, index).reduce((n, p) => n + (p.grid[0] + 1) * (p.grid[1] + 1), 0);
    return [first, first + (rig.parts[index].grid[0] + 1) * (rig.parts[index].grid[1] + 1)];
  };
  // 部件裡最接近 (x, y) 的頂點
  const near = (id, x, y) => {
    const [a, b] = range(id);
    let best = a;
    for (let k = a; k < b; k++) if (Math.hypot(base[k * 2] - x, base[k * 2 + 1] - y) < Math.hypot(base[best * 2] - x, base[best * 2 + 1] - y)) best = k;
    return best;
  };
  const moved = (k) => [puppet.positions()[k * 2] - base[k * 2], puppet.positions()[k * 2 + 1] - base[k * 2 + 1]];
  const eye = rig.eyes[0];
  const tip = rig.sways.findLast((sway) => sway.id.startsWith('g_center_'));
  const bangs = near('g_center', tip.tip[0], tip.tip[1]), cheek = near('face', 516, 640), lash = near('lash_upper_0', eye.cx, eye.top);
  // 只轉頭（把身體跟著頭的那一份抵消，量頭本身）
  puppet.set('angleX', 1);
  puppet.set('bodyX', -0.6);
  puppet.snap();
  assert.ok(moved(bangs)[0] > moved(cheek)[0] && moved(cheek)[0] > 0, '瀏海尖移得比臉多，都往右');
  puppet.set('angleX', 0);
  puppet.set('bodyX', 0);
  puppet.set('eyeOpen0', 0);
  puppet.snap();
  assert.ok(moved(lash)[1] > 20, '閉眼時上睫毛拉到下眼瞼');
  puppet.set('eyeOpen0', 1);
  // 晃動：頭往右轉，中間那束瀏海的髮尾先落在後面（往左），之後彈回來停住
  puppet.auto(AUTO.physics);
  puppet.snap();
  puppet.set('angleX', 1);
  const mid = puppet.sways.find((sway) => sway.id === tip.id).index;
  let lag = 0, over = 0;
  for (let i = 0; i < 180; i++) {
    puppet.step(1 / 60);
    const [dx] = puppet.swayD(mid);
    lag = Math.min(lag, dx);
    if (lag < -3) over = Math.max(over, dx);
  }
  assert.ok(lag < -3 && over > 0.5, `瀏海慢半拍再彈回來：lag ${lag}, over ${over}`);
  assert.ok(Math.abs(puppet.swayD(mid)[0]) < 0.3, '3 秒後停住');
  // 多擺一次就停（第 1.5 期）：轉頭後看得到的髮尾（前髮、側邊長髮束、後髮各一）往兩邊各超過 1 px 的來回最多一次，
  // 1.3 秒內停在 1 px 以內；第 1.3、1.4 期來回兩、三次，看起來像果凍
  const swings = (id) => puppet.sways.find((sway) => sway.id === id).index;
  const visible = ['i_brown', 'd_long_left', 'back_left'].map((n) => rig.sways.findLast((sway) => sway.id.startsWith(`${n}_`)).id);
  for (const id of visible) {
    puppet.set('angleX', 0);
    puppet.snap();
    puppet.set('angleX', 1);
    const k = swings(id);
    let side = 0, flips = 0, last = 0;
    for (let i = 0; i < 150; i++) {
      puppet.step(1 / 60);
      const [dx] = puppet.swayD(k);
      const sgn = dx > 1 ? 1 : dx < -1 ? -1 : 0;
      if (sgn && side && sgn !== side) flips++;
      if (sgn) side = sgn;
      if (Math.abs(dx) > 1) last = (i + 1) / 60;
    }
    assert.ok(flips <= 1 && last <= 1.3, `${id}：來回 ${flips} 次、${last.toFixed(2)} 秒停`);
  }
  puppet.set('angleX', 1);
  for (let i = 0; i < 240; i++) puppet.step(1 / 60);
  // 整片一起擺（第 1.3 期）：前髮往下垂的髮束，髮尾那段往左往右的方向每一幀都一樣（橫的髮束轉的時候主要是上下動，不算）
  const down = (sway) => (sway.tip[1] - sway.root[1]) / Math.hypot(sway.tip[0] - sway.root[0], sway.tip[1] - sway.root[1]) > 0.6;
  const tipsOf = rig.sways.filter((sway) => sway.master === 'front_m3' && down(sway)).map((sway) => puppet.sways.find((s) => s.id === sway.id).index);
  puppet.set('angleX', -1);
  let against = 0;
  for (let i = 0; i < 120; i++) {
    puppet.step(1 / 60);
    const xs = tipsOf.map((k) => puppet.swayD(k)[0]).filter((x) => Math.abs(x) > 2);
    if (xs.some((x) => x > 0) && xs.some((x) => x < 0)) against++;
  }
  assert.ok(tipsOf.length >= 5 && against === 0, `前髮一起擺：${tipsOf.length} 束，方向不一樣的幀 ${against}`);
  puppet.set('angleX', 1);
  for (let i = 0; i < 240; i++) puppet.step(1 / 60);
  // 戳一下：頭的果凍先往下沉（壓扁）
  puppet.poke(rig.head.cx, rig.head.cy - 80, 1);
  let sink = 0;
  for (let i = 0; i < 20; i++) { puppet.step(1 / 60); sink = Math.max(sink, puppet.swayD('jelly')[1]); }
  assert.ok(sink > 2, `戳一下頭會扁：${sink}`);
  puppet.set('angleX', 0);
  // 自動待機跑 10 秒：數字都正常
  puppet.set('eyeOpen0', 1);
  puppet.auto(AUTO.idle);
  let blinked = false;
  for (let i = 0; i < 600; i++) {
    puppet.step(1 / 60);
    if (puppet.value('eyeOpen0') < 0.2) blinked = true;
  }
  assert.ok(blinked, '10 秒內會眨眼');
  assert.ok(puppet.positions().every(Number.isFinite));
});
