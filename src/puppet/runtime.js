// 人偶引擎（puppet.wasm，Rust 寫的核心）在 JS 這邊的介面：
// 讀 puppet.json 建部件，每幀 step，直接從 wasm 記憶體讀頂點給畫面畫。
// 這個檔案不碰 DOM，bun test 也能跑（tests/puppet.test.mjs）。

export const ROLE = { face: 0, hairFront: 1, hairBack: 2, eyeWhite: 3, iris: 4, lashUpper: 5, lashLower: 6, body: 7, headFlat: 8, brow: 9, crease: 10, hairSide: 11 };
export const PARAM = { angleX: 0, angleY: 1, angleZ: 2, bodyX: 3, bodyZ: 4, breath: 5, eyeOpen0: 6, eyeOpen1: 7, gazeX: 8, gazeY: 9, bodyY: 10 };
// physics：頭髮、耳朵、瞳的晃動與果凍；life：微風與耳朵自己抖
export const AUTO = { blink: 1, breath: 2, gaze: 4, sway: 8, follow: 16, physics: 32, life: 64, idle: 111 };
export const ATTACH = { head: 0, headFlat: 1, body: 2, hairSide: 3 };
export const BIND = { bend: 0, rotate: 1, shift: 2, sag: 3, curl: 4, chain: 5, swing: 6, squash: 7 };
export const ENGINE_VERSION = 8;
// rig 2：sways 可以有 lead、binds 可以是 curl、部件可以是 crease（2026-11-30）
// rig 3：髮束鏈：sways 可以有 parent（上一顆的 id，要緊接在它後面）、rod；binds 可以是 chain（2026-11-30）
// rig 4：一組擺錘帶一整片頭髮：sways 可以有 master（主擺錘的 id，要在它前面）、amp；binds 可以是 swing、squash，chain 可以有 col（2026-11-30）
// rig 5：每隻眼可以用原畫座標指定上下眼瞼相接的兩端與弧度。
// rig 6：鬢髮部件及其髮束鏈的錨點可用 hairSide 一起轉過臉頰。
// rig 7：在原圖座標描出髮片的接縫，附近的頂點共用部分位移。
// rig 8：投影的 shadowOn 指向接收影子的部件。
export const RIG_VERSION = 8;
const LID_MAX = 64;
// pp_sway_d 的這個編號是頭的果凍（= 引擎的 MAX_SWAYS）
const JELLY_SWAY = 96;

// 網址參數 ?puppet=ax:0.5,ay:0,az:0,eye:1,gx:0,gy:0,breath:0 → 固定姿勢（截圖、測試用：自動動作全關）
const URL_KEYS = { ax: 'angleX', ay: 'angleY', az: 'angleZ', bx: 'bodyX', by: 'bodyY', bz: 'bodyZ', breath: 'breath', eye: ['eyeOpen0', 'eyeOpen1'], eye0: 'eyeOpen0', eye1: 'eyeOpen1', gx: 'gazeX', gy: 'gazeY' };
export function parsePose(text) {
  if (typeof text !== 'string') return null;
  const pose = {};
  for (const item of text.split(',')) {
    const [key, raw] = item.split(':');
    const value = Number(raw);
    const target = URL_KEYS[key?.trim()];
    if (!target || !Number.isFinite(value)) continue;
    for (const name of [target].flat()) pose[name] = value;
  }
  return pose;
}

export async function loadEngine(source) {
  const bytes = source instanceof ArrayBuffer || ArrayBuffer.isView(source) ? source : await (await fetch(source)).arrayBuffer();
  const { instance } = await WebAssembly.instantiate(bytes, {});
  const e = instance.exports;
  if (e.pp_version() !== ENGINE_VERSION) throw new Error(`puppet.wasm version ${e.pp_version()}, expected ${ENGINE_VERSION}`);
  return e;
}

function distanceToSeam(x, y, path) {
  let closest = Infinity;
  for (let i = 1; i < path.length; i++) {
    const [ax, ay] = path[i - 1], [bx, by] = path[i];
    const dx = bx - ax, dy = by - ay;
    const lengthSquared = dx * dx + dy * dy;
    const t = lengthSquared ? Math.max(0, Math.min(1, ((x - ax) * dx + (y - ay) * dy) / lengthSquared)) : 0;
    closest = Math.min(closest, Math.hypot(x - ax - t * dx, y - ay - t * dy));
  }
  return closest;
}

// 接縫只在載入時取樣。幾道接縫接近時，以最近的一道為主，交會處才平均分配。
function registerSeams(engine, parts, partIndex, seams) {
  const samples = new Map();
  for (const { parts: pair, weights, path, radius } of seams) {
    if (!Array.isArray(pair) || pair.length !== 2 || pair[0] === pair[1] || !pair.every(id => partIndex.has(id))
        || !Array.isArray(weights) || weights.length !== 2 || !weights.every(w => Number.isFinite(w) && w >= 0 && w <= 1)
        || !Number.isFinite(radius) || radius <= 0 || !Array.isArray(path) || path.length < 2
        || !path.every(p => Array.isArray(p) && p.length === 2 && p.every(Number.isFinite))) throw new Error('invalid mesh seam');
    for (const side of [0, 1]) {
      if (!weights[side]) continue;
      const index = partIndex.get(pair[side]), source = partIndex.get(pair[1 - side]);
      const part = parts[index];
      const [cols, rows] = part.grid.map(n => Math.min(64, Math.max(1, Math.trunc(n))));
      for (let row = 0; row <= rows; row++) {
        for (let col = 0; col <= cols; col++) {
          const distance = distanceToSeam(part.x + part.w * col / cols, part.y + part.h * row / rows, path);
          if (distance >= radius) continue;
          const t = 1 - distance / radius;
          const influence = t * t * (3 - 2 * t);
          const local = row * (cols + 1) + col, key = `${index}/${local}`;
          if (!samples.has(key)) samples.set(key, { index, local, total: 0, peak: 0, sources: [] });
          const sample = samples.get(key);
          const share = influence ** 4;
          sample.sources.push({ source, weight: share * weights[side] });
          sample.total += share;
          sample.peak = Math.max(sample.peak, influence);
        }
      }
    }
  }
  for (const { index, local, total, peak, sources } of samples.values()) {
    for (const { source, weight } of sources) {
      if (!engine.pp_seam_sample(index, local, source, peak * weight / total)) throw new Error('invalid or oversized mesh seam');
    }
  }
}

// rig：puppet.json（format aidol-puppet-lab）。一個 wasm 實例只放一個人偶。
// 晃動（sways）：每一顆是跟著頭或身體跑的質點，binds 把它套到部件上（bend 頭髮、rotate 耳朵、shift 瞳、sag 吊帶、curl 呆毛）。
// 髮束鏈：一束頭髮是幾顆一串的質點（parent 指向上一顆、緊接在它後面；rod 是桿子），第一顆的 chain bind 讓部件沿著整條鏈彎。
// 主擺錘：master 指向一顆早一點加的質點（看不見的擺錘鏈），這一顆不跑自己的物理，轉的角度 = amp × 主擺錘的角度，
// 整片頭髮一起擺；swing bind 把整片（或一組）繞那一顆的髮根轉，上緣不動、越往下越多（放在 chain 後面）。
export function createPuppet(e, rig, { seed = 1 } = {}) {
  if (rig?.format !== 'aidol-puppet-lab') throw new Error('not an aidol-puppet-lab rig');
  if ((rig.version ?? 0) > RIG_VERSION) throw new Error(`rig version ${rig.version} is newer than this engine (${RIG_VERSION})`);
  e.pp_init(seed >>> 0);
  const h = rig.head;
  e.pp_head(h.cx, h.cy, h.rx, h.ry, h.pivot[0], h.pivot[1], h.yawMax ?? 20, h.pitchMax ?? 14, h.rollMax ?? 10, rig.canvas.h);
  if (rig.body) e.pp_body(rig.body.cx ?? h.cx, rig.body.radius ?? h.rx * 1.6, rig.body.yawMax ?? 4, rig.body.neckDepth ?? -0.5);
  if (rig.jelly) e.pp_jelly(rig.jelly.k ?? 170, rig.jelly.zeta ?? 0.32, rig.jelly.limit ?? 6, rig.jelly.squash ?? 2.4, rig.jelly.soft ?? 0.8);
  for (const eye of rig.eyes || []) {
    const lid = eye.lid || { x0: eye.left, step: 1, top: [], bottom: [] };
    const n = Math.min(LID_MAX, lid.top.length);
    const scratch = new Float32Array(e.memory.buffer, e.pp_lid_scratch(), LID_MAX * 2);
    scratch.set(lid.top.slice(0, n), 0);
    scratch.set(lid.bottom.slice(0, n), LID_MAX);
    e.pp_eye(eye.side, eye.cx, eye.cy, eye.gaze[0], eye.gaze[1], lid.x0, lid.step, n);
    if (lid.closed) {
      const { left, right, sag } = lid.closed;
      e.pp_eye_closed(eye.side, left[0], left[1], right[0], right[1], sag);
    }
  }
  const parts = rig.parts.map((part) => {
    const role = ROLE[part.role];
    if (role === undefined) throw new Error(`unknown part role ${part.role}`);
    const index = e.pp_add_part(role, part.side ?? -1, part.x, part.y, part.w, part.h, part.grid[0], part.grid[1], part.depth?.[0] ?? 0, part.depth?.[1] ?? 0);
    if (index < 0) throw new Error(`too many parts or vertices at ${part.id}`);
    return { ...part, roleId: role, firstIndex: e.pp_part_first_index(index), indexCount: e.pp_part_index_count(index) };
  });
  const partIndex = new Map(parts.map((part, i) => [part.id, i]));
  if (rig.seams?.length) registerSeams(e, parts, partIndex, rig.seams);
  const swayIndex = new Map();
  const sways = (rig.sways || []).map((sway) => {
    const attach = ATTACH[sway.attach ?? 'head'];
    if (attach === undefined) throw new Error(`unknown sway attach ${sway.attach}`);
    const [k, zeta] = sway.spring ?? [90, 0.35];
    const index = e.pp_add_sway(attach, sway.root[0], sway.root[1], sway.tip[0], sway.tip[1], sway.depth ?? 0, k, zeta, sway.limit ?? 10, sway.gravity ?? 0, sway.wind ?? 0, sway.twitch ? 1 : 0);
    if (index < 0) throw new Error(`too many sways at ${sway.id}`);
    // lead：髮尾額外的深度（呆毛這種長在頭頂的髮束，轉頭時才會慢半拍）
    if (sway.lead) e.pp_sway_lead(index, sway.lead);
    // 髮束鏈：parent 一定是上一顆（chain bind 從第一顆往後一顆一顆接）
    if (sway.parent !== undefined || sway.rod) {
      let parent = -1;
      if (sway.parent !== undefined) {
        parent = swayIndex.get(sway.parent);
        if (parent === undefined || parent !== index - 1) throw new Error(`sway ${sway.id}: parent ${sway.parent} must be the sway right before it`);
      }
      e.pp_sway_chain(index, parent, sway.rod ?? 0.85);
    }
    if (sway.master !== undefined) {
      const master = swayIndex.get(sway.master);
      if (master === undefined) throw new Error(`sway ${sway.id}: master ${sway.master} must come before it`);
      if (rig.sways[master].master !== undefined) throw new Error(`sway ${sway.id}: master ${sway.master} follows another master`);
      e.pp_sway_master(index, master, sway.amp ?? 1);
    }
    swayIndex.set(sway.id, index);
    for (const b of sway.binds || []) {
      const part = partIndex.get(b.part);
      const kind = BIND[b.kind ?? 'bend'];
      if (part === undefined || kind === undefined) throw new Error(`bad bind on ${sway.id}: ${b.part} ${b.kind}`);
      if (e.pp_add_bind(part, index, kind, b.gain ?? 1, b.power ?? 1.5, Number.isFinite(b.col) ? b.col : NaN) < 0) throw new Error(`too many binds at ${sway.id}`);
    }
    return { ...sway, index };
  });
  const vertexCount = e.pp_vertex_count();
  const indexCount = e.pp_index_count();
  // 引擎不配置記憶體，緩衝區位置固定；保險起見，記憶體換了就重建視圖
  let buffer = null, positions = null;
  const view = () => {
    if (buffer !== e.memory.buffer) { buffer = e.memory.buffer; positions = new Float32Array(buffer, e.pp_positions(), vertexCount * 2); }
    return positions;
  };
  e.pp_snap();
  // poke(x, y)：戳一下（原圖座標），頭先壓扁再彈回來。
  // swayD(i)：一顆質點這一幀的差距（測試、除錯用），i 是 'jelly' 時是頭的果凍。
  const id = (name) => { const value = PARAM[name]; if (value === undefined) throw new Error(`unknown param ${name}`); return value; };
  return {
    rig, parts, sways, vertexCount, indexCount,
    uvs: () => new Float32Array(e.memory.buffer, e.pp_uvs(), vertexCount * 2).slice(),
    indices: () => new Uint32Array(e.memory.buffer, e.pp_indices(), indexCount).slice(),
    positions: view,
    set: (name, value) => e.pp_set(id(name), value),
    value: (name) => e.pp_value(id(name)),
    auto: (flags) => e.pp_auto(flags),
    pointer: (x, y) => e.pp_pointer(x, y),
    poke: (x, y, strength = 1) => e.pp_poke(x, y, strength),
    swayD: (i) => { const j = i === 'jelly' ? JELLY_SWAY : i; return [e.pp_sway_d(j, 0), e.pp_sway_d(j, 1)]; },
    pose(pose) { for (const [name, value] of Object.entries(pose || {})) this.set(name, value); },
    snap: () => e.pp_snap(),
    step: (dt) => e.pp_step(dt),
  };
}
