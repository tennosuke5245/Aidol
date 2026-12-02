// 會動的人偶（第 1 期）：Rust 核心（WebAssembly）＋ WebGL2，範例角色琳的部件由 ChatGPT 一層一層畫在純綠底上再去背。
// 頭髮、耳朵、呆毛、瞳都會慢半拍晃；身體跟著頭；戳一下頭會先扁再彈回來。
// 從「更多」選單打開；網址加 ?puppet 會直接打開，?puppet=ax:0.5,ay:0,eye:1 再固定在那個姿勢（截圖、測試用）。
import { useEffect, useRef, useState } from 'react';
import { ArrowCounterClockwise, CircleNotch, WarningCircle } from '@phosphor-icons/react';
import { useT } from '../i18n';
import { Toggle } from '../ui';
import { AUTO, createPuppet, loadEngine, parsePose } from './runtime.js';
import { createRenderer, fitPuppetView, loadPartImages } from './renderer.js';
import wasmUrl from './puppet.wasm?url';
import rig from '../assets/puppet/rin/puppet.json';

const files = import.meta.glob('../assets/puppet/rin/*.webp', { eager: true, query: '?url', import: 'default' });
const urlOf = (file) => files[`../assets/puppet/rin/${file}`];
// 斜著抬頭和髮尾回彈時，呆毛會超出原畫上緣。
const previewHeadroom = 32;

const SLIDERS = [
  { key: 'yaw', params: ['angleX'], min: -1, max: 1, initial: 0 },
  { key: 'pitch', params: ['angleY'], min: -1, max: 1, initial: 0 },
  { key: 'roll', params: ['angleZ'], min: -1, max: 1, initial: 0 },
  { key: 'eyes', params: ['eyeOpen0', 'eyeOpen1'], min: 0, max: 1, initial: 1 },
];
const initialValues = () => Object.fromEntries(SLIDERS.map(s => [s.key, s.initial]));

export function urlPose() {
  if (typeof location === 'undefined') return null;
  // ?puppet 只打開抽屜；?puppet=ax:0.5 這樣帶了姿勢才固定
  const raw = new URLSearchParams(location.search).get('puppet');
  return raw ? parsePose(raw) : null;
}

export default function PuppetLab() {
  const t = useT();
  const canvasRef = useRef(null);
  const puppetRef = useRef(null);
  const fixed = useRef(urlPose());
  const [state, setState] = useState({ status: 'loading' });
  const [idle, setIdle] = useState(!fixed.current);
  const [follow, setFollow] = useState(false);
  const [values, setValues] = useState(() => {
    const pose = fixed.current || {};
    return { yaw: pose.angleX ?? 0, pitch: pose.angleY ?? 0, roll: pose.angleZ ?? 0, eyes: pose.eyeOpen0 ?? 1 };
  });
  const [fps, setFps] = useState(0);

  useEffect(() => {
    let alive = true, frame = 0, renderer = null, observer = null;
    const canvas = canvasRef.current;
    (async () => {
      try {
        const [engine, images] = await Promise.all([loadEngine(wasmUrl), loadPartImages(rig.parts, urlOf)]);
        if (!alive) { images.forEach(image => image.close?.()); return; }
        const puppet = createPuppet(engine, rig, { seed: 1 });
        renderer = createRenderer(canvas, puppet, images, previewHeadroom);
        puppetRef.current = puppet;
        // 固定姿勢：不會動，但歪頭時頭髮照重力垂下來（截圖看得到）
        if (fixed.current) { puppet.pose(fixed.current); puppet.auto(AUTO.physics); puppet.snap(); }
        renderer.resize();
        observer = new ResizeObserver(() => renderer.resize());
        observer.observe(canvas);
        setState({ status: 'ready' });
        let last = performance.now(), count = 0, since = last;
        const tick = (now) => {
          if (!alive) return;
          const dt = Math.min(0.1, (now - last) / 1000);
          last = now;
          if (!fixed.current) puppet.step(dt);
          renderer.draw();
          count += 1;
          if (now - since >= 1000) { setFps(Math.round(count * 1000 / (now - since))); count = 0; since = now; }
          frame = requestAnimationFrame(tick);
        };
        frame = requestAnimationFrame(tick);
        canvas.dataset.ready = 'true';
      } catch (error) {
        if (alive) setState({ status: 'error', code: error.code, reason: error.message });
      }
    })();
    return () => { alive = false; cancelAnimationFrame(frame); observer?.disconnect(); renderer?.dispose(); puppetRef.current = null; };
  }, []);

  // 自動動作與滑桿 → 引擎
  useEffect(() => {
    const puppet = puppetRef.current;
    if (!puppet || fixed.current) return;
    // 晃動一直開著（拉滑桿、看游標時頭髮也會晃）；「自己動」再加上眨眼、呼吸、視線、擺動、微風、耳朵抖
    puppet.auto((idle ? AUTO.idle : AUTO.physics) | (follow ? AUTO.follow : 0));
  }, [idle, follow, state.status]);
  useEffect(() => {
    const puppet = puppetRef.current;
    if (!puppet) return;
    for (const slider of SLIDERS) for (const name of slider.params) puppet.set(name, values[slider.key]);
    if (fixed.current) puppet.snap();
  }, [values, state.status]);

  // 看著游標：整個視窗的游標位置，換成以人偶臉為中心的 −1..1
  useEffect(() => {
    if (!follow) return undefined;
    const move = (event) => {
      const canvas = canvasRef.current;
      const puppet = puppetRef.current;
      if (!canvas || !puppet) return;
      const box = canvas.getBoundingClientRect();
      const [scale, ox, oy] = fitPuppetView(rig.canvas, box.width, box.height, previewHeadroom);
      const cx = box.left + ox + rig.head.cx * scale;
      const cy = box.top + oy + rig.head.cy * scale;
      const reach = Math.max(box.width, 240);
      puppet.pointer(Math.max(-1, Math.min(1, (event.clientX - cx) / reach)), Math.max(-1, Math.min(1, (cy - event.clientY) / reach)));
    };
    window.addEventListener('pointermove', move);
    return () => window.removeEventListener('pointermove', move);
  }, [follow]);

  // 戳一下：用目前的取景把畫布上的位置換回原圖座標。
  const poke = (event) => {
    const canvas = canvasRef.current;
    const puppet = puppetRef.current;
    if (!canvas || !puppet || fixed.current) return;
    const box = canvas.getBoundingClientRect();
    const [scale, ox, oy] = fitPuppetView(rig.canvas, box.width, box.height, previewHeadroom);
    const x = (event.clientX - box.left - ox) / scale;
    const y = (event.clientY - box.top - oy) / scale;
    puppet.poke(x, y, 1);
  };

  const change = (key, value) => {
    setValues(current => ({ ...current, [key]: value }));
    // 跟著游標時頭的角度由游標決定；拉角度滑桿就改回手動
    if (key !== 'eyes') setFollow(false);
  };
  const reset = () => { setValues(initialValues()); setFollow(false); };

  return <div className="puppet-lab">
    <p className="hint">{t('puppet.hint', { name: rig.name })}</p>
    <div className="puppet-stage">
      <canvas ref={canvasRef} className="puppet-canvas" role="img" aria-label={t('puppet.canvasLabel', { name: rig.name })} onPointerDown={poke} />
      {state.status === 'loading' && <p className="puppet-status"><CircleNotch size={16} className="spin" />{t('puppet.loading')}</p>}
      {state.status === 'error' && <p className="puppet-status is-error" role="alert"><WarningCircle size={16} weight="bold" />{state.code === 'NO_WEBGL2' ? t('puppet.noWebgl') : t('puppet.error', { reason: state.reason })}</p>}
      {state.status === 'ready' && fps > 0 && !fixed.current && <span className="puppet-fps num" aria-hidden="true">{t('puppet.fps', { fps })}</span>}
    </div>
    <div className="puppet-switches">
      <label className="toggle-line"><Toggle checked={idle} onChange={setIdle} label={t('puppet.idle')} disabled={Boolean(fixed.current)} />{t('puppet.idle')}</label>
      <label className="toggle-line"><Toggle checked={follow} onChange={setFollow} label={t('puppet.follow')} disabled={Boolean(fixed.current)} />{t('puppet.follow')}</label>
    </div>
    <div className="puppet-sliders">
      {SLIDERS.map(slider => {
        const value = values[slider.key];
        // 有正負的滑桿從中間往兩邊填色，眼睛從左邊填
        const at = ((value - slider.min) / (slider.max - slider.min)) * 100;
        const origin = slider.min < 0 ? 50 : 0;
        return <label className="puppet-slider" key={slider.key}>
          <span>{t(`puppet.slider.${slider.key}`)}</span>
          <input type="range" min={slider.min} max={slider.max} step={0.01} value={value} style={{ '--from': `${Math.min(origin, at)}%`, '--to': `${Math.max(origin, at)}%` }}
            aria-valuetext={slider.key === 'eyes' ? t('puppet.percent', { value: Math.round(value * 100) }) : t('puppet.signed', { value: Math.round(value * 100) })}
            onChange={event => change(slider.key, Number(event.target.value))} />
        </label>;
      })}
    </div>
    <div className="puppet-actions">
      <button type="button" className="btn btn-secondary" onClick={reset}><ArrowCounterClockwise size={15} />{t('puppet.reset')}</button>
    </div>
  </div>;
}
