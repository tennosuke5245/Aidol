import YAML from 'yaml';
import Ajv from 'ajv';
import { ages, headRatios, builds, heights, hairStyles, hairLengths, hairVolumes, hairBangs, hairTextures, hairColors, moods, eyeShapes, brows, eyeColors, skinTones, hairDyeStyles, hairExtras, pupils, faceShapes, faceMarks, speciesKinds, earTypes, hornTypes, tailTypes, wingTypes, speciesExtras, outfitStyles, silhouettes, layerOptions, detailOptions, outfitScenes, paletteUses, mixerKeys, defaultMixer, ids } from './libraries.mjs';
import { hexPattern } from './colors.mjs';

export class DomainError extends Error {
  constructor(message, status = 422, code = 'INVALID_INPUT', details) {
    super(message);
    this.status = status;
    this.code = code;
    this.details = details;
  }
}

export const idPattern = '^(?!(?:__proto__|constructor|prototype)$)[a-zA-Z0-9][a-zA-Z0-9_-]{0,79}$';
// 側面只出現在三視圖的角度（allViews）；部件的輸出視角還沒有側面。
export const outputViews = ['front', 'full', 'back', 'detail'];
export const viewLabels = { front: '正面主圖', full: '完整主圖', back: '背面', detail: '細節', side: '側面' };
// 三視圖的基本三個角度（人物節點下方的「視角」節點；可以從一張三視圖裁出來）。
export const turnaroundViews = ['front', 'side', 'back'];
// 加角度：使用者自己加的角度，只能照正面一張張畫，不從三視圖裁。
export const extraViews = ['frontQuarter', 'backQuarter', 'otherSide'];
// 所有角度的排列順序：像轉台一樣正面→斜前方→側面→斜後方→背面，最後是另一側。
export const allViews = ['front', 'frontQuarter', 'side', 'backQuarter', 'back', 'otherSide'];
// 三視圖裡正面以外的角度（只能照正面一張張畫的那些）。
export const isAngleView = (view) => view !== 'front' && allViews.includes(view);
export const turnaroundLabels = { front: '正面', side: '側面', back: '背面', frontQuarter: '斜前方', backQuarter: '斜後方', otherSide: '另一側' };
// 每個角度怎麼轉、看得到哪一邊（寫進交給 AI 的說明）。左右一律以角色自己為準，避免把左右兩邊不一樣的東西畫反。
export const viewSpecs = {
  front: '正面：臉和身體正對畫面；角色的右手在畫面左邊、左手在畫面右邊。',
  frontQuarter: '斜前方：臉和身體朝畫面左前方（斜 45 度），看得到正面和角色的左半邊。',
  side: '側面：臉朝畫面左的正側面輪廓，看到的是角色的左半邊（左手、左腰、左腳那一側）。',
  backQuarter: '斜後方：背對畫面、臉朝畫面左後方（斜 45 度），看得到背面和角色的左半邊。',
  back: '背面：背對畫面；角色的左手在畫面左邊、右手在畫面右邊，和正面左右相反（正面時在畫面右邊的東西，背面在畫面左邊）。',
  otherSide: '另一側：臉朝畫面右的正側面輪廓，看到的是角色的右半邊（右手、右腰、右腳那一側）；只有右邊才有的東西要畫清楚。',
};
const id = { type: 'string', pattern: idPattern };
const text = { type: 'string', maxLength: 12000 };
const strings = { type: 'array', items: text, maxItems: 100 };
const choice = list => ({ enum: ids(list) });
const label = { type: 'string', minLength: 1, maxLength: 160 };
const unit = { type: 'number', minimum: 0, maximum: 1 };
const mixer = { type: 'object', additionalProperties: false, required: mixerKeys, properties: Object.fromEntries(mixerKeys.map(key => [key, { type: 'integer', minimum: 0, maximum: 4 }])) };
// 2.0 起的結構化角色 DNA；全部選填，舊的 schema_version 1 檔案不需改寫即可讀取。
// 2026-10-13 起：顏色欄位可以是預設代號或自訂的 #RRGGBB；新增膚色、挑染方式、髮型細節、瞳孔、臉型、臉部特徵與種族（都是選填，舊檔照讀）。
const hex = { type: 'string', pattern: hexPattern };
const color = list => ({ anyOf: [choice(list), hex] });
const orNull = schema => ({ anyOf: [...(schema.anyOf || [schema]), { type: 'null' }] });
const several = (list, maxItems = 8) => ({ type: 'array', maxItems, uniqueItems: true, items: choice(list) });
const dna = {
  type: 'object', additionalProperties: false,
  properties: {
    body: { type: 'object', additionalProperties: false, properties: { age: choice(ages), headRatio: choice(headRatios), build: choice(builds), height: choice(heights), skin: color(skinTones) } },
    hair: { type: 'object', additionalProperties: false, properties: { style: choice(hairStyles), length: choice(hairLengths), volume: choice(hairVolumes), bangs: choice(hairBangs), texture: choice(hairTextures), color: color(hairColors), accent: orNull(color(hairColors)), accentStyle: choice(hairDyeStyles), extras: several(hairExtras) } },
    // eyeColor：兩眼的顏色；異色瞳時是角色的右眼，eyeColorLeft 是左眼（空＝和右眼一樣）。
    face: { type: 'object', additionalProperties: false, properties: { mood: choice(moods), eyeShape: choice(eyeShapes), brows: choice(brows), eyeColor: color(eyeColors), eyeColorLeft: orNull(color(eyeColors)), pupil: choice(pupils), shape: choice(faceShapes), marks: several(faceMarks) } },
    // 種族：kind 是一鍵套用的主題，其餘是可以細調的特徵；color 是特徵色（空＝耳朵、尾巴跟髮色）。
    species: { type: 'object', additionalProperties: false, properties: { kind: choice(speciesKinds), ears: choice(earTypes), horns: choice(hornTypes), tail: choice(tailTypes), wings: choice(wingTypes), extras: several(speciesExtras), color: orNull(hex) } },
    notes: text,
  },
};
const palette = { type: 'array', maxItems: 16, items: { type: 'object', additionalProperties: false, required: ['id', 'name', 'hex'], properties: { id, name: { type: 'string', minLength: 1, maxLength: 40 }, hex: { type: 'string', pattern: '^#[0-9A-Fa-f]{6}$' }, use: choice(paletteUses) } } };
const outfitSpec = { type: 'object', additionalProperties: false, properties: { scene: choice(outfitScenes), style: choice(outfitStyles), silhouette: choice(silhouettes), layers: choice(layerOptions), detail: choice(detailOptions), colors: { type: 'array', maxItems: 6, items: id } } };

export const characterSchema = {
  $id: 'https://aidol.local/schema/character-v1',
  type: 'object', additionalProperties: false,
  required: ['schema_version', 'id', 'name', 'revision', 'persona', 'identity', 'style', 'components', 'outfits', 'adopted'],
  properties: {
    schema_version: { enum: [1, 2] }, id, name: { type: 'string', minLength: 1, maxLength: 160 },
    revision: { type: 'integer', minimum: 1 },
    persona: { type: 'object', additionalProperties: false, required: ['description', 'traits'], properties: { description: text, traits: strings } },
    identity: { type: 'object', additionalProperties: text, properties: { hair: text, eyes: text } },
    dna, palette,
    locks: { type: 'array', maxItems: 12, items: label },
    style: {
      type: 'object', additionalProperties: false, required: ['id', 'name', 'description', 'references'],
      properties: {
        id, name: text, description: text,
        directions: { type: 'object', maxProperties: 6, propertyNames: id, additionalProperties: { type: 'object', additionalProperties: false, required: ['id', 'name', 'mixer'], properties: { id, name: { type: 'string', minLength: 1, maxLength: 40 }, mixer } } },
        activeDirection: id,
        references: { type: 'array', maxItems: 100, items: {
          type: 'object', additionalProperties: false, required: ['id', 'assetId', 'role', 'focus'],
          // canon：定稿。這張圖就是角色長相的正確答案，畫圖時不得改設計（只改視角、姿勢與排版）。
          properties: { id, assetId: id, role: { enum: ['style', 'identity', 'color', 'clothing', 'composition', 'material'] }, focus: strings, canon: { type: 'boolean' } },
        } },
      },
    },
    components: { type: 'object', maxProperties: 100, propertyNames: id, additionalProperties: {
      type: 'object', additionalProperties: false, required: ['id', 'name', 'kind', 'description', 'designStatus'],
      properties: {
        id, name: { type: 'string', minLength: 1, maxLength: 160 }, kind: { enum: ['body', 'hair', 'garment', 'accessory', 'weapon', 'footwear', 'other'] },
        description: text, designStatus: { enum: ['draft', 'proposed', 'confirmed'] }, assetId: id,
        views: { type: 'object', propertyNames: { enum: outputViews }, additionalProperties: id },
        // 自動拆解裝備時記下這件在立繪上的位置（0–1 比例），畫布用它裁出縮圖、拉出關聯線。
        crop: { type: 'object', additionalProperties: false, required: ['assetId', 'x', 'y', 'width', 'height'], properties: { assetId: id, x: unit, y: unit, width: unit, height: unit } },
      },
    } },
    outfits: { type: 'object', maxProperties: 100, propertyNames: id, additionalProperties: {
      type: 'object', additionalProperties: false, required: ['id', 'name', 'equipped'],
      properties: { id, name: text, spec: outfitSpec, equipped: { type: 'array', maxItems: 100, items: {
        type: 'object', additionalProperties: false, required: ['id', 'componentId', 'anchor', 'enabled'],
        properties: { id, componentId: id, anchor: text, enabled: { type: 'boolean' } },
      } } },
    } },
    adopted: { type: 'object', propertyNames: id, additionalProperties: id },
  },
};

const validateSchema = new Ajv({ allErrors: true, strict: false }).compile(characterSchema);

export function validateCharacter(character, assetIds) {
  if (!validateSchema(character)) {
    throw new DomainError('人物描述格式不正確，請檢查必要欄位與資料型別。', 422, 'INVALID_CHARACTER', validateSchema.errors.map((error) => ({ path: error.instancePath || '/', message: error.message, field: error.params.missingProperty })));
  }
  const knownAssets = assetIds ? new Set(assetIds) : null;
  const requireAsset = (assetId, location) => {
    if (knownAssets && !knownAssets.has(assetId)) throw new DomainError(`${location} 引用了不存在的圖片：${assetId}`, 422, 'UNKNOWN_ASSET');
  };
  const references = new Set();
  for (const reference of character.style.references) {
    if (references.has(reference.id)) throw new DomainError('繪風參考的 ID 不可重複。');
    references.add(reference.id);
    requireAsset(reference.assetId, '繪風參考');
  }
  for (const [key, component] of Object.entries(character.components)) {
    if (key === 'character' || key !== component.id) throw new DomainError('部件鍵名必須與部件 ID 相同，且不可使用 character。');
    if (component.assetId) requireAsset(component.assetId, component.name);
    if (component.crop) requireAsset(component.crop.assetId, component.name);
    for (const assetId of Object.values(component.views || {})) requireAsset(assetId, component.name);
  }
  for (const [key, outfit] of Object.entries(character.outfits)) {
    if (key !== outfit.id) throw new DomainError('穿搭鍵名必須與穿搭 ID 相同。');
    const slots = new Set();
    for (const equipped of outfit.equipped) {
      if (slots.has(equipped.id)) throw new DomainError('同一套穿搭中的裝備 ID 不可重複。');
      slots.add(equipped.id);
      if (!Object.hasOwn(character.components, equipped.componentId)) throw new DomainError(`穿搭引用了不存在的部件：${equipped.componentId}`, 422, 'UNKNOWN_COMPONENT');
    }
  }
  const directions = character.style.directions || {};
  for (const [key, direction] of Object.entries(directions)) if (key !== direction.id) throw new DomainError('畫風方向的鍵名必須與方向 ID 相同。');
  if (character.style.activeDirection && !Object.hasOwn(directions, character.style.activeDirection)) throw new DomainError('目前畫風方向不存在。', 422, 'UNKNOWN_DIRECTION');
  const swatches = new Set();
  for (const swatch of character.palette || []) {
    if (swatches.has(swatch.id)) throw new DomainError('色票 ID 不可重複。');
    swatches.add(swatch.id);
  }
  for (const outfit of Object.values(character.outfits)) {
    for (const color of outfit.spec?.colors || []) if (!swatches.has(color)) throw new DomainError(`穿搭配色引用了不存在的色票：${color}`, 422, 'UNKNOWN_SWATCH');
  }
  for (const [target, assetId] of Object.entries(character.adopted)) {
    if (target !== 'character' && !Object.hasOwn(character.components, target)) throw new DomainError(`採用稿引用了不存在的部件：${target}`, 422, 'UNKNOWN_COMPONENT');
    requireAsset(assetId, '採用稿');
  }
  return character;
}

export function parseCharacterYaml(source, assetIds) {
  if (typeof source !== 'string' || source.length > 500000) throw new DomainError('YAML 必須是小於 500 KB 的文字。');
  let parsed;
  try {
    const document = YAML.parseDocument(source, { uniqueKeys: true });
    if (document.errors.length) throw document.errors[0];
    parsed = document.toJS({ maxAliasCount: 20 });
  } catch {
    throw new DomainError('YAML 無法解析，請檢查縮排、重複欄位或引用。', 422, 'INVALID_YAML');
  }
  return validateCharacter(parsed, assetIds);
}

export function characterYaml(character) {
  return YAML.stringify(character, { lineWidth: 0 });
}

export function newCharacter(id, name, brief = '') {
  return {
    schema_version: 2, id, name, revision: 1,
    persona: { description: brief, traits: [] }, identity: { hair: '', eyes: '' },
    style: { id: 'default', name: '待設定繪風', description: '', references: [], directions: { A: { id: 'A', name: '日常動畫', mixer: defaultMixer() } }, activeDirection: 'A' },
    components: {}, outfits: { combat: { id: 'combat', name: '主要穿搭', equipped: [] } }, adopted: {},
  };
}

export function demoCharacter() {
  // 範例角色「琳」（2026-11-24 起，取代「凜」；代號沿用 rin）：AIDOL 的看板角色，頭髮與呆毛照 logo。
  const character = newCharacter('rin', '琳', '在 AIDOL 工作室幫設計師畫草稿的貓耳少年。手很快、愛畫畫，常常偷偷把你畫進速寫裡。');
  character.persona.traits = ['愛畫畫', '調皮', '專注'];
  character.identity = { hair: '暖金色蓬亂短髮，頭頂一根往右彎的呆毛', eyes: '清亮的紫色', silhouette: '白襯衫捲袖加深靛藍畫家圍裙，輕快的少年輪廓' };
  character.style = { id: 'comic-ink', name: '日式美漫', description: '手繪墨線帶自然筆壓、線尾收尖；最深的陰影用硬邊實心黑；平塗，每種材質一個硬邊陰影；暖金、深靛藍、象牙白。', references: [
    { id: 'rin-linework-example', assetId: 'demo-rin-hair', role: 'style', focus: ['線條', '陰影'] },
    { id: 'rin-material-example', assetId: 'demo-rin-pen', role: 'material', focus: ['金屬', '配色'] },
  ], directions: {
    A: { id: 'A', name: '少即是多', mixer: { composition: 1, detail: 1, hairDetail: 1, rendering: 0, background: 0, accessories: 1, saturation: 2, value: 3, contrast: 3 } },
    B: { id: 'B', name: '標準', mixer: { composition: 2, detail: 2, hairDetail: 1, rendering: 2, background: 1, accessories: 1, saturation: 2, value: 3, contrast: 3 } },
  }, activeDirection: 'A' };
  character.dna = {
    body: { age: 'teen', headRatio: '5.5', build: 'slim', height: 'short' },
    hair: { style: 'sleepy-messy', length: 'short', volume: 'fluffy', bangs: 'center', texture: 'spiky', color: '#EBB46A', accent: null, extras: ['ahoge'] },
    face: { mood: 'mischievous', eyeShape: 'round', brows: 'soft', eyeColor: 'violet', shape: 'round', marks: ['blush'] },
    species: { kind: 'cat', ears: 'cat', tail: 'cat', extras: ['fangs'] },
  };
  character.palette = [
    { id: 'gold', name: '暖金', hex: '#EBB46A', use: 'hair' },
    { id: 'violet', name: '紫', hex: '#875FA3', use: 'eyes' },
    { id: 'indigo', name: '深靛藍', hex: '#2E2F44', use: 'primary' },
    { id: 'ivory', name: '象牙白', hex: '#F4E6D2', use: 'secondary' },
    { id: 'pen-gold', name: '筆金', hex: '#D4A24C', use: 'metal' },
    { id: 'ink', name: '墨', hex: '#1F1F23', use: 'accent' },
  ];
  character.locks = ['暖金色頭髮與往右彎的呆毛', '紫色眼睛', '金色繪圖筆'];
  const definitions = [
    ['hair', '髮型', 'hair', '暖金色蓬亂短髮，幾大片尖髮束，頭頂一根往右彎、收尖的呆毛。'],
    ['shirt', '襯衫', 'garment', '寬鬆的象牙白襯衫，軟領，袖子捲到手肘。'],
    ['apron', '畫家圍裙', 'garment', '深靛藍吊帶圍裙，下擺一個大口袋；背後兩條肩帶平行往下、不交叉。'],
    ['shorts', '短褲', 'garment', '象牙白短褲，長度在膝上，後腰有尾巴開口。'],
    ['shoes', '帆布鞋', 'footwear', '象牙白低筒帆布鞋，深靛藍鞋帶與鞋底。'],
    ['pen', '金色繪圖筆', 'accessory', '細長的金色繪圖筆，他的招牌小物。'],
  ];
  for (const [id, name, kind, description] of definitions) {
    character.components[id] = { id, name, kind, description, designStatus: 'confirmed', assetId: `demo-rin-${id}` };
    character.adopted[id] = `demo-rin-${id}`;
  }
  character.outfits.combat.spec = { style: 'workshop', silhouette: 'balanced', layers: 'layered', detail: 'clean', colors: ['indigo', 'ivory', 'gold'] };
  character.outfits.combat.equipped = definitions.map(([id]) => ({ id: `${id}-worn`, componentId: id, anchor: ({ hair: '頭部', shirt: '上身', apron: '上身外層', shorts: '下半身', shoes: '雙腳', pen: '右手' })[id], enabled: true }));
  character.adopted.character = 'demo-rin-sheet';
  return character;
}
