// 2026-11-24 以前的範例角色「凜」，留給測試當固定資料：
// 這些測試檢查的是「同一份角色資料編譯出來的描述、差異和 schema 不變」（例如 compile-baseline-2026-10-13.json），
// 換掉範例角色（shared/domain.mjs 的 demoCharacter，現在是「琳」）不應該讓它們失去比較的基準。
import { newCharacter } from '../../shared/domain.mjs';

export function legacyDemoCharacter() {
  const character = newCharacter('rin', '凜', '在軌道城市之間送件的信使。沉著、敏銳，重視承諾。');
  character.persona.traits = ['沉著', '敏銳', '守信'];
  character.identity = { hair: '銀白短髮', eyes: '琥珀金色', silhouette: '俐落、輕盈的機能服輪廓' };
  character.style = { id: 'cel-anime', name: '日式賽璐珞', description: '乾淨細線稿、賽璐珞陰影、深藍與青綠配色；服裝結構清楚。', references: [
    { id: 'rin-linework-example', assetId: 'demo-rin-hair', role: 'style', focus: ['線條', '陰影'] },
    { id: 'rin-material-example', assetId: 'demo-rin-clasp', role: 'material', focus: ['金屬', '配色'] },
  ], directions: {
    A: { id: 'A', name: '輕渲染', mixer: { composition: 1, detail: 1, hairDetail: 2, rendering: 1, background: 0, accessories: 1, saturation: 2, value: 2, contrast: 2 } },
    B: { id: 'B', name: '標準', mixer: { composition: 2, detail: 2, hairDetail: 2, rendering: 2, background: 1, accessories: 2, saturation: 2, value: 2, contrast: 2 } },
  }, activeDirection: 'A' };
  character.dna = {
    body: { age: 'youngAdult', headRatio: '7.5', build: 'slim', height: 'tall' },
    hair: { style: 'layered', length: 'short', volume: 'natural', bangs: 'side', texture: 'soft', color: 'silver', accent: null },
    face: { mood: 'cool', eyeShape: 'sharp', brows: 'straight', eyeColor: 'amber' },
  };
  character.palette = [
    { id: 'silver', name: '銀白', hex: '#D8DAE0', use: 'hair' },
    { id: 'amber', name: '琥珀', hex: '#C28A3E', use: 'eyes' },
    { id: 'navy', name: '深藍', hex: '#2C3446', use: 'primary' },
    { id: 'teal', name: '青綠', hex: '#3D8A84', use: 'secondary' },
    { id: 'brass', name: '黃銅', hex: '#B38B4D', use: 'metal' },
    { id: 'ink', name: '墨', hex: '#1F1F23', use: 'accent' },
  ];
  character.locks = ['銀白短髮', '琥珀金色眼睛', '黃銅月牙扣具'];
  const definitions = [
    ['hair', '髮型', 'hair', '銀白短髮與側邊短束。'],
    ['coat', '機能外套', 'garment', '深藍機能外套，帶青綠滾邊與非對稱扣具。'],
    ['pants', '長褲', 'garment', '深色修身長褲，便於移動。'],
    ['boots', '短靴', 'footwear', '深藍短靴與青綠細節。'],
    ['clasp', '胸前扣具', 'accessory', '黃銅月牙扣具，作為信使的辨識配件。'],
  ];
  for (const [id, name, kind, description] of definitions) {
    character.components[id] = { id, name, kind, description, designStatus: 'confirmed', assetId: `demo-rin-${id}` };
    character.adopted[id] = `demo-rin-${id}`;
  }
  character.outfits.combat.spec = { style: 'traveler', silhouette: 'balanced', layers: 'layered', detail: 'functional', colors: ['navy', 'teal', 'brass'] };
  character.outfits.combat.equipped = definitions.map(([id]) => ({ id: `${id}-worn`, componentId: id, anchor: ({ hair: '頭部', coat: '軀幹', pants: '下半身', boots: '雙腳', clasp: '外套胸前' })[id], enabled: true }));
  character.adopted.character = 'demo-rin-sheet';
  return character;
}

