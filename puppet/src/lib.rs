//! AIDOL 的 2D 人偶引擎核心（第 1 期：每個東西都會跟著動）。
//!
//! 部件是一張張透明圖，各自鋪一張規則方格網格；每一幀照參數算出每個頂點的位置，
//! 交給畫面那邊（WebGL2）畫。這裡只管數字，不碰圖。
//!
//! - 轉頭：把頭當成一顆球（橢圓 cx, cy, rx, ry）。貼在臉上的部件照球面算深度，
//!   鼻子、前髮比臉凸出，後面的頭髮在耳朵高度往後退；左右轉、上下看用真的旋轉，
//!   遠側自然收窄、近側稍微放寬；歪頭繞脖子轉。
//! - 身體：上半身是一個圓柱，左右轉時胸前比肩膀移得多（底部固定、越上面轉越多）；
//!   呼吸時胸口往上、稍微變寬；抬頭時上半身跟著挺一點。身體會慢半拍跟著頭。
//! - 眼：上下眼瞼沿原畫指定的閉合線相遇，白目同步收攏，眉毛跟著往下一點；
//!   瞳跟著視線移，畫的時候被白目剪裁。
//! - 晃動（sway）：頭髮、貓耳、呆毛、瞳……每一個都是一顆「跟著錨點跑的質點」，
//!   錨點是它剛性地跟著頭或身體時應該在的位置。錨點一動，質點慢半拍、衝過頭再彈回來，
//!   差距（d）照部件上的權重套到頂點上：頭髮越往髮尾越多（bend）、耳朵整片繞耳根轉（rotate）、
//!   瞳整片平移（shift）。歪頭時髮尾往下垂回去一些（gravity）、平常有一點微風（wind）、
//!   耳朵偶爾自己抖一下（twitch）。
//! - 髮束鏈（第 1.2 期）：一束頭髮是幾顆串起來的質點（髮根 → 中段 → 髮尾）。第一顆的支點是貼在頭上的髮根，
//!   之後每一顆的支點是上一顆；每一顆追「支點 + 這一段在頭上的方向」，再用桿子（rod）拉回這一段的長度，
//!   所以頭髮是轉過去、不是被拉斜，越往下越晚動、擺越大，回來時中段先回、髮尾還在甩，擺起來是 S 形。
//!   部件照它在髮束上的位置跟著每一段轉（chain：線性混合蒙皮），髮根附近保持原樣，不會和頭皮分開。
//! - 一組擺錘帶一整片頭髮（第 1.3 期，照 Live2D 建模師的做法）：前髮、側髮、後髮各一條看不見的擺錘鏈（主擺錘），
//!   每一束頭髮的每一段跟著主擺錘對應的那一段轉（master、amp），所以整片一起擺、同一個相位，不會各甩各的；
//!   外層再用 swing 把每一組髮束繞上緣轉、整片前髮（連頭頂那塊）往旁邊推，上緣不動、越往下越多，頭頂和髮束之間不會折一下；
//!   上下甩時整片前髮往下拖、兩側收成沙漏（squash）。瀏海影子跟著蓋在它上面的那幾束的鏈（有欄位的 chain）。
//! - 果凍：頭本身也有一顆質點。頭往下沉、被戳一下時先壓扁再彈回來（面積不變），
//!   臉的下半部轉頭時慢一點跟上，看起來軟軟的。
//! - 待機：眨眼、呼吸、視線、官方 SDK 式的頭部擺動；大幅轉頭時順便眨眼。
//!
//! 沒有任何相依，也不配置記憶體：所有緩衝區都是固定大小的陣列，wasm 那邊直接讀指標。
//! 數值的出處見 puppet-rigging-motion 技能與 docs/design/puppet（數值寫在下面的常數）。

#![cfg_attr(target_arch = "wasm32", no_std)]

pub mod idle;
pub mod math;

use idle::{Idle, Rng, Spring};
use math::{atan2, ceil, clamp, cos, exp, floor, lerp, ln, sin, smoothstep, sqrt, PI};

/// 3：雙眼皮（CREASE）、呆毛的 CURL、髮尾的 lead、上下看用圓柱深度、果凍錨點分軸（2026-11-30）
/// 4：髮束鏈（sway 的 parent、rod；bind CHAIN）、部件／質點／綁定的上限放大（2026-11-30）
/// 5：一組擺錘帶一整片頭髮（sway 的 master、amp；bind SWING、SQUASH；有欄位的 CHAIN）、質點／綁定的上限放大（2026-11-30）
/// 6：自訂眼瞼閉合線。7：鬢髮的曲面與髮束鏈錨點。8：髮片接縫可共用局部網格位移。
pub const VERSION: u32 = 8;
pub const MAX_PARTS: usize = 64;
pub const MAX_VERTS: usize = 12288;
pub const MAX_INDICES: usize = 65536;
pub const LID_MAX: usize = 64;
pub const MAX_SWAYS: usize = 96;
pub const MAX_BINDS: usize = 192;
const MAX_SEAM_SAMPLES: usize = 4096;
/// 一條髮束鏈最多幾顆質點
pub const CHAIN_MAX: usize = 6;

/// 部件的角色：決定它怎麼動。
pub mod role {
    /// 臉（膚色、鼻、口、腮紅、下巴的影子）：貼在球面上，再加上 depth；下巴以下漸漸改跟身體
    pub const FACE: u32 = 0;
    /// 前髮：貼在球面上，再加上 depth（上緣 depth_top、下緣 depth_bottom，單位是頭半徑）
    pub const HAIR_FRONT: u32 = 1;
    /// 後面的頭髮：頭頂貼在球面上，耳朵高度以下不貼球面、照 depth_bottom 平移
    pub const HAIR_BACK: u32 = 2;
    pub const EYE_WHITE: u32 = 3;
    pub const IRIS: u32 = 4;
    pub const LASH_UPPER: u32 = 5;
    pub const LASH_LOWER: u32 = 6;
    /// 身體（脖子、衣服、圍裙）：depth_top 是它在圓柱前面多少（圍裙比衣服前面、脖子在裡面）
    pub const BODY: u32 = 7;
    /// 不貼球面、只照 depth 平移的頭部部件（貓耳、垂在臉旁的側髮）
    pub const HEAD_FLAT: u32 = 8;
    /// 眉毛：貼在球面上；閉眼時往下一點
    pub const BROW: u32 = 9;
    /// 雙眼皮的線：閉眼時跟著上眼皮往下一部分
    pub const CREASE: u32 = 10;
    /// 鬢髮從太陽穴垂向下巴，末端沿著臉頰外側轉動。
    pub const HAIR_SIDE: u32 = 11;
    pub const COUNT: u32 = 12;
}

/// 參數編號。角度、身體、視線都是 −1..1；眼睛 0（閉）..1（開）；呼吸 0..1。
pub mod param {
    pub const ANGLE_X: usize = 0; // > 0：臉轉向畫面右邊
    pub const ANGLE_Y: usize = 1; // > 0：抬頭
    pub const ANGLE_Z: usize = 2; // > 0：順時針歪頭
    pub const BODY_X: usize = 3; // > 0：上半身轉向畫面右邊
    pub const BODY_Z: usize = 4; // > 0：上半身順時針傾斜
    pub const BREATH: usize = 5;
    pub const EYE_OPEN_0: usize = 6; // side 0：畫面左邊那隻眼
    pub const EYE_OPEN_1: usize = 7;
    pub const GAZE_X: usize = 8; // > 0：看畫面右邊
    pub const GAZE_Y: usize = 9; // > 0：往上看
    pub const BODY_Y: usize = 10; // > 0：上半身挺起來（抬頭時跟著）
    pub const COUNT: usize = 11;
}

/// 自動動作（可以疊加）
pub mod auto {
    pub const BLINK: u32 = 1;
    pub const BREATH: u32 = 2;
    pub const GAZE: u32 = 4;
    pub const SWAY: u32 = 8;
    /// 頭和視線跟著指標（pp_pointer）
    pub const FOLLOW: u32 = 16;
    /// 頭髮、耳朵、瞳的晃動與果凍（關掉就是第 0 期的硬梆梆）
    pub const PHYSICS: u32 = 32;
    /// 微風與耳朵自己抖（只在 PHYSICS 開著時有用）
    pub const LIFE: u32 = 64;
    pub const IDLE: u32 = BLINK | BREATH | GAZE | SWAY | PHYSICS | LIFE;
}

/// 晃動怎麼套到部件上
pub mod bind {
    /// 頭髮：權重 = t^power（t 是頂點在髮根→髮尾上的位置，0..1）
    pub const BEND: u32 = 0;
    /// 耳朵、呆毛：整片繞根部轉，根部附近漸漸轉（不會折一條線）
    pub const ROTATE: u32 = 1;
    /// 瞳：整片平移
    pub const SHIFT: u32 = 2;
    /// 兩端固定、中間晃（吊帶、緞帶）：權重 = sin(πt)
    pub const SAG: u32 = 3;
    /// 呆毛、捲起來的髮束：每個頂點繞根部轉，離根部越遠轉越多（角度 × (距離/長度)^power），形狀整條一起彎
    pub const CURL: u32 = 4;
    /// 髮束鏈：sway 是鏈的第一顆，後面 parent 一顆接一顆的都算；每個頂點照它在髮束（原圖上的折線）上的位置，
    /// 跟著那一段轉、伸縮（相鄰兩段在關節附近平滑交接），髮根附近 power 段長以內漸漸保持原樣（貼著頭皮）。
    /// 有欄位時（瀏海影子）：同一個部件的幾條鏈照欄位交接，每個頂點跟著最近的兩束
    pub const CHAIN: u32 = 5;
    /// 外層的變形器（Live2D 的 X1：整片前髮連頭頂那塊；X2：一組髮束）：繞 sway 的髮根轉 sway 這一幀的角度，
    /// 權重 = t^power（t 是頂點在 sway 的髮根→髮尾上的位置，0..1）：上緣不動、越往下轉越多。
    /// 要放在同一個部件的 chain 後面（外層最後套）。有欄位時和 bend 一樣分欄交接（瀏海影子跟著每一組轉）。
    pub const SWING: u32 = 6;
    /// 上下甩（Live2D 的 Y）：只看 sway 的垂直差距 d.y。頂點往下移 d.y × t^power（髮尾慢半拍），
    /// 兩側以 sway 的髮根 x 為中心往內收或往外鼓，權重 sin(πt) × gain × d.y ÷ 長度：
    /// 抬頭時頭髮往下拖、兩側收成沙漏，低頭時往上、兩側鼓成籃子。
    pub const SQUASH: u32 = 7;
}

/// 晃動的錨點跟著什麼走
pub mod attach {
    /// 頭，貼在球面上（前髮、瞳）
    pub const HEAD: u32 = 0;
    /// 頭，不貼球面（耳朵、側髮）
    pub const HEAD_FLAT: u32 = 1;
    pub const BODY: u32 = 2;
    pub const HAIR_SIDE: u32 = 3;
}

#[derive(Clone, Copy, PartialEq)]
enum HeadProfile {
    Face,
    Hair,
    SideLock,
}

/// 參數彈簧 [硬度, 阻尼比]；硬度 0 表示不經過彈簧。身體比頭慢，看起來是頭先動、身體跟上。
const SPRINGS: [[f64; 2]; param::COUNT] = [
    [55.0, 0.72],  // 頭 X
    [55.0, 0.72],  // 頭 Y
    [45.0, 0.75],  // 頭 Z
    [14.0, 0.9],   // 身體 X
    [12.0, 0.9],   // 身體 Z
    [0.0, 0.0],    // 呼吸（本來就平滑）
    [120.0, 0.95], // 眼睛（手動的開度；眨眼另外乘上去）
    [120.0, 0.95],
    [260.0, 0.9], // 視線
    [260.0, 0.9],
    [12.0, 0.9], // 身體 Y
];

/// 身體跟著頭：頭的目標乘上這些比例加到身體的目標上（再經過比較慢的彈簧，就是慢半拍）。
pub const BODY_FOLLOW_X: f64 = 0.6;
pub const BODY_FOLLOW_Y: f64 = 0.35;
pub const BODY_FOLLOW_Z: f64 = 0.3;
/// 呼吸：上半身以底部為準拉高的比例、胸口變寬的比例、吸氣時頭微微抬起的量（參數單位）。
const BREATH_LIFT: f64 = 0.015;
const BREATH_WIDE: f64 = 0.004;
/// 自動呼吸與手動姿勢交接的秒數。
const BREATH_BLEND_TIME: f64 = 0.32;
pub const BREATH_NOD: f64 = 0.05;
/// 身體 Y（挺胸）到底時，脖子那一帶往上移的像素。
const BODY_LEAN_PX: f64 = 5.0;
/// 身體傾斜到底的角度。
const BODY_TILT_DEG: f64 = 3.0;
/// 身體左右轉時，最底下那一排轉的比例（越往上越接近 1）：底部的裁切線不會晃出來。
const BODY_TWIST_BOTTOM: f64 = 0.35;
/// 臉的下半部當成圓柱：v 超過這個值，深度不再往下變小（下巴才會跟著臉轉）。
const JAW_V: f64 = 0.45;
/// 深度用的橫向半徑比畫出來的臉寬一點（u 乘上這個值）：臉比球扁一些，近側不會放太寬。
const DEPTH_U: f64 = 0.9;
/// 後髮從太陽穴上方到耳朵下方逐漸繞到臉後，讓整段長度分攤點頭時的位移。
const BACK_V0: f64 = -0.46;
const BACK_V1: f64 = 0.32;
/// 臉的部件在下巴以下（脖子上的影子）：v 從這裡到這裡，由跟著頭漸變成跟著身體，影子的下緣留在脖子上。
const NECK_V0: f64 = 1.17;
const NECK_V1: f64 = 1.36;
/// 閉眼時上睫毛往下拉的量（眼睛高度的倍數）。
const LASH_CLOSE: f64 = 0.97;
/// 閉眼時雙眼皮的線往下的量（眼睛高度的倍數）。
const CREASE_CLOSE: f64 = 0.45;
/// 上下看的深度：臉從左頰到右頰差不多一樣深（像橫放的圓柱），u 只算這個比例。
/// 只用球面的話，抬頭時臉中間上移、兩頰和下顎角留在原地，下巴變平、兩頰露出來，臉看起來被拉長（2026-11-30 使用者回饋）。
pub const PITCH_U: f64 = 0.5;
/// 點頭時整顆頭相對頸部轉軸的前距，以及臉、髮層額外深度的比例（單位為頭部縱向半徑）。
const PITCH_BASE_DEPTH: f64 = 0.48;
const PITCH_RELIEF: f64 = 0.25;
/// 閉眼時眉毛往下的像素。
const BROW_DROP: f64 = 3.0;
/// 質點的阻尼裡，有多少是「對空氣」而不是「對錨點」：轉頭的時候髮尾會拖在後面一點。
const AIR: f64 = 0.5;
/// 髮束鏈每一段最多伸長、縮短幾成（桿子是軟的：甩出去稍微拉長、回來稍微壓扁）
const CHAIN_STRETCH: f64 = 0.06;
/// 髮束鏈相鄰兩段在關節前後多少段長內交接（混合蒙皮）
const CHAIN_BLEND: f64 = 0.5;
/// 髮束鏈的彎曲剛性：下一段的靜止方向跟著上一段轉多少（0：永遠朝頭上原本的方向；1：像一根硬棒）。
/// 一半：上一段擺出去，下一段也跟著轉一半、再自己慢半拍，彎起來是順的弧，不會在關節折一個角
const CHAIN_FOLLOW: f64 = 0.5;
const DEG: f64 = PI / 180.0;
/// 髮束跨過頭部輪廓時，把深度的漸變分散到輪廓兩側。過渡太窄會把鬢角的一小段擠細、另一側撐寬。
/// 球面裡面（q ≫ κ）和原本一樣；靜止時不管深度是多少都在原圖的位置。
const HAIR_SOFT: f64 = 0.12;
/// 額頭以上的高度以臉的縱向半徑為單位。髮冠高於臉球的頂端，髮心保留少量深度。
const CROWN_HEIGHT: f64 = 1.72;
const CROWN_DEPTH: f64 = 0.14;

/// sqrt(max(q, 0))；soft > 0 時用 sqrt(softplus(q))，在 q = 0 附近是平滑的
fn sphere_depth(q: f64, soft: f64) -> f64 {
    if soft <= 0.0 {
        return if q > 0.0 { sqrt(q) } else { 0.0 };
    }
    let x = q / soft;
    let sp = if x > 30.0 { q } else if x < -30.0 { 0.0 } else { soft * ln(1.0 + exp(x)) };
    sqrt(sp)
}
/// 質點離錨點最遠是 limit 的幾倍（超過就直接拉回來，甩得太猛也不會飛走）。
pub const HARD_LIMIT: f64 = 2.5;
/// 大幅轉頭時順便眨眼：目標在 0.15 秒內變化超過這麼多（參數單位），且離上次眨眼夠久。
const TURN_BLINK: f64 = 0.55;
const TURN_BLINK_COOLDOWN: f64 = 1.2;
/// 耳朵自己抖一下的間隔（秒）、一次抖動的初速（limit × 角頻率的倍數）、兩耳一起抖的機率。
const TWITCH_MIN: f64 = 4.0;
const TWITCH_MAX: f64 = 12.0;
const TWITCH_KICK: f64 = 1.3;
const TWITCH_BOTH: f64 = 0.3;

#[derive(Clone, Copy)]
pub struct Part {
    pub role: u32,
    pub side: i32,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub cols: u32,
    pub rows: u32,
    pub depth_top: f32,
    pub depth_bottom: f32,
    pub first_vertex: u32,
    pub vertex_count: u32,
    pub first_index: u32,
    pub index_count: u32,
}

impl Part {
    const fn empty() -> Self {
        Part { role: 0, side: 0, x: 0.0, y: 0.0, w: 0.0, h: 0.0, cols: 0, rows: 0, depth_top: 0.0, depth_bottom: 0.0, first_vertex: 0, vertex_count: 0, first_index: 0, index_count: 0 }
    }
}

#[derive(Clone, Copy)]
pub struct Head {
    pub cx: f64,
    pub cy: f64,
    pub rx: f64,
    pub ry: f64,
    pub pivot_x: f64,
    pub pivot_y: f64,
    pub yaw_max: f64,
    pub pitch_max: f64,
    pub roll_max: f64,
    pub bottom: f64,
}

/// 上半身的圓柱：中心線 x、半徑（約半個肩寬）、左右轉到底的角度、脖子在圓柱裡多深（負的是在前面那層的後面）。
#[derive(Clone, Copy)]
pub struct Body {
    pub cx: f64,
    pub radius: f64,
    pub yaw_max: f64,
    pub neck_depth: f64,
}

/// 頭的果凍：質點的彈簧、最遠差多少像素、壓扁的倍數、臉下半部跟著晃的倍數。
#[derive(Clone, Copy)]
pub struct Jelly {
    pub k: f64,
    pub zeta: f64,
    pub limit: f64,
    pub squash: f64,
    pub soft: f64,
}

pub const JELLY_DEFAULT: Jelly = Jelly { k: 170.0, zeta: 0.32, limit: 6.0, squash: 2.4, soft: 0.8 };

#[derive(Clone, Copy)]
struct ClosedLid {
    left: [f64; 2],
    right: [f64; 2],
    sag: f64,
}

impl ClosedLid {
    fn height(&self, x: f64) -> f64 {
        let t = clamp((x - self.left[0]) / (self.right[0] - self.left[0]), 0.0, 1.0);
        lerp(self.left[1], self.right[1], t) + 4.0 * t * (1.0 - t) * self.sag
    }
}

#[derive(Clone, Copy)]
pub struct Eye {
    pub cx: f64,
    pub cy: f64,
    pub gaze_x: f64,
    pub gaze_y: f64,
    pub x0: f64,
    pub step: f64,
    pub n: usize,
    pub top: [f32; LID_MAX],
    pub bottom: [f32; LID_MAX],
    closed: Option<ClosedLid>,
}

impl Eye {
    const fn empty() -> Self {
        Eye { cx: 0.0, cy: 0.0, gaze_x: 0.0, gaze_y: 0.0, x0: 0.0, step: 0.0, n: 0, top: [0.0; LID_MAX], bottom: [0.0; LID_MAX], closed: None }
    }

    /// x 處的上下眼皮（超出範圍取兩端）
    fn lids(&self, x: f64) -> (f64, f64) {
        if self.n == 0 {
            return (self.cy, self.cy);
        }
        let step = if self.step > 0.0 { self.step } else { 1.0 };
        let f = clamp((x - self.x0) / step, 0.0, (self.n - 1) as f64);
        let i = f as usize;
        let j = if i + 1 < self.n { i + 1 } else { i };
        let t = f - i as f64;
        (lerp(self.top[i] as f64, self.top[j] as f64, t), lerp(self.bottom[i] as f64, self.bottom[j] as f64, t))
    }

    fn lid_y(&self, role: u32, x: f64, y: f64, open: f64) -> f64 {
        if open == 1.0 {
            return y;
        }
        let (top, bottom) = self.lids(x);
        let target = if let Some(curve) = self.closed {
            let contact = curve.height(x);
            match role {
                role::LASH_UPPER => {
                    // 上緣的墨線隨角度收細；眼尾畫在眼白上方的垂刺閉眼時也轉進眼線裡。
                    let ink = y - top;
                    contact + ink * if ink > 0.0 { 0.25 } else { 0.55 }
                }
                role::LASH_LOWER => contact + (y - bottom),
                role::CREASE => y + (contact - top) * 0.76,
                _ => contact, // 眼白整欄收在同一點，瞳孔的遮罩面積一同歸零。
            }
        } else {
            // 舊人偶的眼皮線只有張眼形狀，仍以下眼瞼作為閉合位置。
            match role {
                role::LASH_UPPER => y + (bottom - top) * LASH_CLOSE,
                role::LASH_LOWER => y - 1.5,
                role::CREASE => y + (bottom - top) * CREASE_CLOSE,
                _ => bottom,
            }
        };
        lerp(target, y, open)
    }
}

/// 一顆跟著錨點跑的質點。root、tip 是原圖上的位置；錨點是 tip 剛性地跟著頭或身體時的位置。
#[derive(Clone, Copy)]
pub struct Sway {
    pub attach: u32,
    pub root: [f64; 2],
    pub tip: [f64; 2],
    pub depth: f64,
    /// 髮尾（質點）額外的深度：只加在髮尾，根部不加。頭頂附近的髮束（呆毛）在轉軸上，轉頭時本來幾乎不動，
    /// 給它一點 lead，轉頭時才會慢半拍；靜止的姿勢不受影響（髮尾的剛性位置也一起加）。
    pub lead: f64,
    pub k: f64,
    pub zeta: f64,
    /// 差距最多幾個像素（軟性的：接近時越來越難再拉開）
    pub limit: f64,
    /// 歪頭時，髮尾往下垂回去的比例（0：完全跟著頭歪；1：永遠朝下）
    pub gravity: f64,
    /// 微風的幅度（像素）
    pub wind: f64,
    /// 會不會自己抖一下（耳朵）
    pub twitch: bool,
    pub phase: f64,
    /// 狀態：質點位置、速度、上一幀的錨點（含重力，質點追的目標）、這一幀剛性的髮尾位置與根部位置
    pub p: [f64; 2],
    pub v: [f64; 2],
    pub anchor: [f64; 2],
    pub rigid: [f64; 2],
    pub root_w: [f64; 2],
    /// 輸出：這一幀質點和剛性位置的差距（含重力造成的下垂；已經過軟性上限）
    pub d: [f64; 2],
    pub ready: bool,
    /// 髮束鏈：上一顆的編號（−1：支點是貼在頭上的 root）。parent 或 rod 有設定的質點是鏈的一部分，
    /// limit 的單位變成度（這一段最多偏幾度，軟性的）
    pub parent: i32,
    /// 桿子：每一小步把這一段拉回原本長度的比例（0..1；0 是沒有桿子）
    pub rod: f64,
    /// 鏈的狀態：上一幀結束時這一段的靜止向量（支點 → 這一顆，含重力），這一幀在它和新的之間內插
    pub rv: [f64; 2],
    /// 鏈的輸出：這一顆在畫面上的位置（從髮根一段一段接下來；角度經過軟性上限、長度最多差 CHAIN_STRETCH）
    pub out: [f64; 2],
    /// 鏈的輸出：這一段相對於頭上的靜止方向轉了幾度（弧度；= CHAIN_FOLLOW × 上一段 + 自己的，經過軟性上限）。
    /// 一般的質點是質點偏離錨點的角度（繞根部，小角度）。
    pub ang: f64,
    /// 跟著主擺錘擺（第 1.3 期）：master 是主擺錘的編號（−1：自己算物理）。從屬的質點不跑自己的物理，
    /// 這一段轉的角度 = amp × 主擺錘的 ang，位置從自己的髮根一段一段接（重力、頭的姿勢用自己的）。
    /// 一整片頭髮的每一束共用一組擺錘，所以一起擺、同一個相位（Live2D 一個物理群組輸出 X1～X4，所有髮束共用）；
    /// 每一束不一樣的地方是 amp 和它自己的形狀。
    pub master: i32,
    pub amp: f64,
}

impl Sway {
    const fn empty() -> Self {
        Sway { attach: 0, root: [0.0; 2], tip: [0.0; 2], depth: 0.0, lead: 0.0, k: 0.0, zeta: 0.0, limit: 0.0, gravity: 0.0, wind: 0.0, twitch: false, phase: 0.0, p: [0.0; 2], v: [0.0; 2], anchor: [0.0; 2], rigid: [0.0; 2], root_w: [0.0; 2], d: [0.0; 2], ready: false, parent: 0, rod: 0.0, rv: [0.0; 2], out: [0.0; 2], ang: 0.0, master: 0, amp: 0.0 }
    }

    /// 是不是髮束鏈的一顆（從屬的質點也算：輸出一樣是一段一段接下來的）
    pub fn chained(&self) -> bool {
        self.parent >= 0 || self.rod > 0.0 || self.master >= 0
    }

    /// 是不是跟著主擺錘擺（不跑自己的物理）
    pub fn slaved(&self) -> bool {
        self.master >= 0
    }

    /// 鏈的輸出：支點 → 質點的角度（相對於「跟著上一段轉了 follow 的靜止方向」）經過軟性上限，加上上一段輸出角度的 CHAIN_FOLLOW 倍；
    /// 長度最多差 CHAIN_STRETCH；接在 base 後面（base 是這一段的根部剛性位置加上上一顆的位移，上一顆的髮尾和這一段的根部深度不同時也對得上）。
    /// 回傳 (位置, 角度)
    fn chain_out(&self, pivot: [f64; 2], base: [f64; 2], follow: f64, parent_ang: f64) -> ([f64; 2], f64) {
        let rv = self.rv;
        let (cx, cy) = (self.p[0] - pivot[0], self.p[1] - pivot[1]);
        let lr = sqrt(rv[0] * rv[0] + rv[1] * rv[1]);
        let lc = sqrt(cx * cx + cy * cy);
        let (fs, fc) = (sin(follow), cos(follow));
        let (tx, ty) = (rv[0] * fc - rv[1] * fs, rv[0] * fs + rv[1] * fc);
        let (rel, lam) = if lr < 1e-9 || lc < 1e-9 {
            (0.0, 1.0)
        } else {
            (atan2(tx * cy - ty * cx, tx * cx + ty * cy), clamp(lc / lr, 1.0 - CHAIN_STRETCH, 1.0 + CHAIN_STRETCH))
        };
        let lim = self.limit * DEG;
        let u = rel / lim;
        let a = CHAIN_FOLLOW * parent_ang + lim * u / sqrt(sqrt(1.0 + u * u * u * u));
        let (sn, cs) = (sin(a), cos(a));
        ([base[0] + (rv[0] * cs - rv[1] * sn) * lam, base[1] + (rv[0] * sn + rv[1] * cs) * lam], a)
    }
}

/// 把一顆質點的差距套到一個部件上
#[derive(Clone, Copy)]
pub struct Bind {
    pub part: u32,
    pub sway: u32,
    pub kind: u32,
    pub gain: f64,
    pub power: f64,
    /// 同一個部件有好幾顆質點（前髮左、中、右）時，這顆負責的欄位中心 x；沒有欄位時 col_on = false
    pub col: f64,
    pub col_on: bool,
}

impl Bind {
    const fn empty() -> Self {
        Bind { part: 0, sway: 0, kind: 0, gain: 0.0, power: 0.0, col: 0.0, col_on: false }
    }
}

// 載入時找出相鄰圖層上對應的三角形。逐幀只取三個頂點的位移。
#[derive(Clone, Copy)]
struct SeamSample {
    vertex: usize,
    source: [u32; 3],
    barycentric: [f32; 3],
    weight: f32,
    delta: [f32; 2],
}

impl SeamSample {
    const EMPTY: Self = Self { vertex: 0, source: [0; 3], barycentric: [0.0; 3], weight: 0.0, delta: [0.0; 2] };
}

/// 這一幀頭和身體的姿勢（已換成弧度與像素）
#[derive(Clone, Copy)]
struct Pose {
    sy: f64,
    cy: f64,
    sp: f64,
    cp: f64,
    roll: f64,
    roll_s: f64,
    roll_c: f64,
    body_yaw: f64,
    body_lean: f64,
    breath: f64,
    tilt_s: f64,
    tilt_c: f64,
    sx_head: f64,
    sy_head: f64,
    pivot_x: f64,
    pivot_y: f64,
}

pub struct Engine {
    pub head: Head,
    pub body: Body,
    pub jelly: Jelly,
    pub eyes: [Eye; 2],
    pub parts: [Part; MAX_PARTS],
    pub part_count: usize,
    pub vertex_count: usize,
    pub index_count: usize,
    pub base: [f32; MAX_VERTS * 2],
    pub positions: [f32; MAX_VERTS * 2],
    pub uvs: [f32; MAX_VERTS * 2],
    pub indices: [u32; MAX_INDICES],
    pub lid_scratch: [f32; LID_MAX * 2],
    pub sways: [Sway; MAX_SWAYS],
    pub sway_count: usize,
    pub binds: [Bind; MAX_BINDS],
    pub bind_count: usize,
    seams: [SeamSample; MAX_SEAM_SAMPLES],
    seam_count: usize,
    /// 頭的果凍質點（錨點是臉的正中央）
    pub head_sway: Sway,
    /// 手動設定的目標值
    pub manual: [f64; param::COUNT],
    /// 這一幀最後用的值（含眨眼、自動動作）
    pub out: [f64; param::COUNT],
    springs: [Spring; param::COUNT],
    idle: Idle,
    breath_mix: f64,
    show_blink: bool,
    rng: Rng,
    twitch_next: f64,
    /// 大幅轉頭眨眼用：頭的目標（慢慢追的那份）、上次觸發的時間
    turn_lp: [f64; 2],
    turn_blink_at: f64,
    pub auto: u32,
    pub pointer: [f64; 2],
    pub t: f64,
}

const DEFAULT_MANUAL: [f64; param::COUNT] = [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 0.0];

/// 微風：三個週期互不成整數比的正弦相加，看不出重複（−1..1 附近）。
fn wind_at(t: f64, phase: f64) -> f64 {
    let w = 2.0 * PI * t;
    0.55 * sin(w / 3.7 + phase) + 0.3 * sin(w / 1.9 + 1.7 * phase) + 0.15 * sin(w / 0.83 + 2.3 * phase)
}

fn rotate_about(x: f64, y: f64, cx: f64, cy: f64, s: f64, c: f64) -> (f64, f64) {
    let dx = x - cx;
    let dy = y - cy;
    (cx + dx * c - dy * s, cy + dx * s + dy * c)
}

impl Engine {
    /// 全部是 0 的引擎：wasm 的全域變數用它，才會放進不佔檔案大小的 bss。用之前要先 reset。
    pub const fn zeroed() -> Self {
        Engine {
            head: Head { cx: 0.0, cy: 0.0, rx: 0.0, ry: 0.0, pivot_x: 0.0, pivot_y: 0.0, yaw_max: 0.0, pitch_max: 0.0, roll_max: 0.0, bottom: 0.0 },
            body: Body { cx: 0.0, radius: 0.0, yaw_max: 0.0, neck_depth: 0.0 },
            jelly: Jelly { k: 0.0, zeta: 0.0, limit: 0.0, squash: 0.0, soft: 0.0 },
            eyes: [Eye::empty(), Eye::empty()],
            parts: [Part::empty(); MAX_PARTS],
            part_count: 0,
            vertex_count: 0,
            index_count: 0,
            base: [0.0; MAX_VERTS * 2],
            positions: [0.0; MAX_VERTS * 2],
            uvs: [0.0; MAX_VERTS * 2],
            indices: [0; MAX_INDICES],
            lid_scratch: [0.0; LID_MAX * 2],
            sways: [Sway::empty(); MAX_SWAYS],
            sway_count: 0,
            binds: [Bind::empty(); MAX_BINDS],
            bind_count: 0,
            seams: [SeamSample::EMPTY; MAX_SEAM_SAMPLES],
            seam_count: 0,
            head_sway: Sway::empty(),
            manual: [0.0; param::COUNT],
            out: [0.0; param::COUNT],
            springs: [Spring::new(); param::COUNT],
            idle: Idle::zeroed(),
            breath_mix: 0.0,
            show_blink: false,
            rng: Rng::new(0),
            twitch_next: 0.0,
            turn_lp: [0.0; 2],
            turn_blink_at: 0.0,
            auto: 0,
            pointer: [0.0, 0.0],
            t: 0.0,
        }
    }

    pub fn new() -> Self {
        let mut e = Self::zeroed();
        e.reset(1);
        e
    }

    /// 清空部件與狀態，換一個 seed 重新開始。頭、身體、果凍回到預設值。
    pub fn reset(&mut self, seed: u32) {
        self.part_count = 0;
        self.vertex_count = 0;
        self.index_count = 0;
        self.sway_count = 0;
        self.bind_count = 0;
        self.seam_count = 0;
        self.manual = DEFAULT_MANUAL;
        self.out = DEFAULT_MANUAL;
        self.springs = [Spring::new(); param::COUNT];
        self.idle = Idle::new(seed);
        self.breath_mix = 0.0;
        self.show_blink = false;
        self.rng = Rng::new(seed ^ 0x9e37_79b9);
        self.twitch_next = TWITCH_MIN + self.rng.next() * (TWITCH_MAX - TWITCH_MIN);
        self.turn_lp = [0.0; 2];
        self.turn_blink_at = -10.0;
        self.auto = 0;
        self.pointer = [0.0, 0.0];
        self.t = 0.0;
        self.eyes = [Eye::empty(), Eye::empty()];
        self.set_head(0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 20.0, 14.0, 10.0, 1024.0);
        self.jelly = JELLY_DEFAULT;
        self.head_sway = Sway::empty();
    }

    #[allow(clippy::too_many_arguments)]
    pub fn set_head(&mut self, cx: f64, cy: f64, rx: f64, ry: f64, pivot_x: f64, pivot_y: f64, yaw_max: f64, pitch_max: f64, roll_max: f64, bottom: f64) {
        self.head = Head { cx, cy, rx: if rx > 1.0 { rx } else { 1.0 }, ry: if ry > 1.0 { ry } else { 1.0 }, pivot_x, pivot_y, yaw_max, pitch_max, roll_max, bottom };
        // 身體的預設：中心和頭一樣、半徑約兩個臉寬的一半；之後 set_body 可以覆蓋
        self.body = Body { cx, radius: if rx > 1.0 { rx * 1.6 } else { 1.0 }, yaw_max: 4.0, neck_depth: -0.5 };
    }

    pub fn set_body(&mut self, cx: f64, radius: f64, yaw_max: f64, neck_depth: f64) {
        self.body = Body { cx, radius: if radius > 1.0 { radius } else { 1.0 }, yaw_max, neck_depth };
    }

    pub fn set_jelly(&mut self, k: f64, zeta: f64, limit: f64, squash: f64, soft: f64) {
        self.jelly = Jelly { k: if k > 0.0 { k } else { 0.0 }, zeta, limit: if limit > 0.0 { limit } else { 0.0 }, squash, soft };
    }

    /// 眼睛：中心、視線到底時瞳移動的像素、眼皮線（從 lid_scratch 讀：前 n 個是上緣，後 n 個是下緣）。
    #[allow(clippy::too_many_arguments)]
    pub fn set_eye(&mut self, side: usize, cx: f64, cy: f64, gaze_x: f64, gaze_y: f64, x0: f64, step: f64, n: usize) {
        if side > 1 {
            return;
        }
        let n = if n > LID_MAX { LID_MAX } else { n };
        let mut e = Eye::empty();
        e.cx = cx;
        e.cy = cy;
        e.gaze_x = gaze_x;
        e.gaze_y = gaze_y;
        e.x0 = x0;
        e.step = if step > 0.0 { step } else { 1.0 };
        e.n = n;
        e.top[..n].copy_from_slice(&self.lid_scratch[..n]);
        e.bottom[..n].copy_from_slice(&self.lid_scratch[LID_MAX..LID_MAX + n]);
        self.eyes[side] = e;
    }

    /// 加一個部件，回傳編號；放不下時回傳 −1。
    #[allow(clippy::too_many_arguments)]
    pub fn add_part(&mut self, role: u32, side: i32, x: f32, y: f32, w: f32, h: f32, cols: u32, rows: u32, depth_top: f32, depth_bottom: f32) -> i32 {
        let cols = cols.clamp(1, 64);
        let rows = rows.clamp(1, 64);
        let nv = ((cols + 1) * (rows + 1)) as usize;
        let ni = (cols * rows * 6) as usize;
        if self.part_count >= MAX_PARTS || self.vertex_count + nv > MAX_VERTS || self.index_count + ni > MAX_INDICES || role >= role::COUNT {
            return -1;
        }
        let v0 = self.vertex_count;
        let i0 = self.index_count;
        for r in 0..=rows {
            for c in 0..=cols {
                let k = v0 + (r * (cols + 1) + c) as usize;
                let u = c as f32 / cols as f32;
                let v = r as f32 / rows as f32;
                self.uvs[k * 2] = u;
                self.uvs[k * 2 + 1] = v;
                self.base[k * 2] = x + u * w;
                self.base[k * 2 + 1] = y + v * h;
                self.positions[k * 2] = self.base[k * 2];
                self.positions[k * 2 + 1] = self.base[k * 2 + 1];
            }
        }
        let mut n = i0;
        for r in 0..rows {
            for c in 0..cols {
                let a = (v0 as u32) + r * (cols + 1) + c;
                let b = a + 1;
                let d = a + cols + 1;
                let e = d + 1;
                self.indices[n..n + 6].copy_from_slice(&[a, d, b, b, d, e]);
                n += 6;
            }
        }
        self.parts[self.part_count] = Part { role, side, x, y, w, h, cols, rows, depth_top, depth_bottom, first_vertex: v0 as u32, vertex_count: nv as u32, first_index: i0 as u32, index_count: ni as u32 };
        self.part_count += 1;
        self.vertex_count += nv;
        self.index_count += ni;
        (self.part_count - 1) as i32
    }

    fn add_seam_sample(&mut self, part: usize, local: u32, source: usize, weight: f32) -> bool {
        if part >= self.part_count || source >= self.part_count || part == source || local >= self.parts[part].vertex_count
            || self.seam_count >= MAX_SEAM_SAMPLES || !(0.0..=1.0).contains(&weight) {
            return false;
        }
        let p = self.parts[source];
        if p.w <= 0.0 || p.h <= 0.0 { return false; }
        let vertex = (self.parts[part].first_vertex + local) as usize;
        let gx = ((self.base[2 * vertex] - p.x) / p.w).clamp(0.0, 1.0) * p.cols as f32;
        let gy = ((self.base[2 * vertex + 1] - p.y) / p.h).clamp(0.0, 1.0) * p.rows as f32;
        let col = (gx as u32).min(p.cols - 1);
        let row = (gy as u32).min(p.rows - 1);
        let (u, v) = (gx - col as f32, gy - row as f32);
        let i = (p.first_index + 6 * (row * p.cols + col)) as usize;
        let (i, barycentric) = if u + v <= 1.0 {
            (i, [1.0 - u - v, v, u])
        } else {
            (i + 3, [1.0 - v, 1.0 - u, u + v - 1.0])
        };
        self.seams[self.seam_count] = SeamSample {
            vertex, source: [self.indices[i], self.indices[i + 1], self.indices[i + 2]],
            barycentric, weight, delta: [0.0; 2],
        };
        self.seam_count += 1;
        true
    }

    /// 加一顆晃動的質點，回傳編號；放不下時回傳 −1。
    #[allow(clippy::too_many_arguments)]
    pub fn add_sway(&mut self, attach: u32, root: [f64; 2], tip: [f64; 2], depth: f64, k: f64, zeta: f64, limit: f64, gravity: f64, wind: f64, twitch: bool) -> i32 {
        if self.sway_count >= MAX_SWAYS || attach > attach::HAIR_SIDE {
            return -1;
        }
        let i = self.sway_count;
        let mut s = Sway::empty();
        // empty() 全部是 0（wasm 的全域變數才會放在 bss）；沒有上一顆、沒有主擺錘是 −1
        s.parent = -1;
        s.master = -1;
        s.amp = 1.0;
        s.attach = attach;
        s.root = root;
        s.tip = tip;
        s.depth = depth;
        s.k = if k > 1.0 { k } else { 1.0 };
        s.zeta = clamp(zeta, 0.05, 2.0);
        s.limit = if limit > 0.1 { limit } else { 0.1 };
        s.gravity = clamp(gravity, 0.0, 1.0);
        s.wind = if wind > 0.0 { wind } else { 0.0 };
        s.twitch = twitch;
        // 每一顆的微風錯開一點（黃金角）
        s.phase = (i as f64) * 2.399_963;
        self.sways[i] = s;
        self.sway_count += 1;
        i as i32
    }

    /// 髮尾額外的深度（見 Sway::lead）。編號不對時不做事。
    pub fn set_sway_lead(&mut self, sway: u32, lead: f64) {
        if (sway as usize) < self.sway_count {
            self.sways[sway as usize].lead = clamp(lead, -1.0, 1.0);
        }
    }

    /// 把一顆質點接成髮束鏈的一段：parent 是上一顆（要比它早加；−1 表示支點是貼在頭上的 root），rod 是桿子的比例（0..1）。
    /// 鏈的質點 limit 的單位是度。編號不對時不做事。
    pub fn set_sway_chain(&mut self, sway: u32, parent: i32, rod: f64) {
        let i = sway as usize;
        if i >= self.sway_count || parent >= i as i32 {
            return;
        }
        let s = &mut self.sways[i];
        s.parent = if parent >= 0 { parent } else { -1 };
        s.rod = clamp(rod, 0.0, 1.0);
        s.ready = false;
    }

    /// 讓一顆質點跟著主擺錘擺（見 Sway::master）：轉的角度 = amp × 主擺錘的角度。
    /// 主擺錘要比它早加，自己不能也是從屬的；編號不對時不做事。
    pub fn set_sway_master(&mut self, sway: u32, master: i32, amp: f64) {
        let i = sway as usize;
        if i >= self.sway_count || master < 0 || master >= i as i32 || self.sways[master as usize].slaved() {
            return;
        }
        let s = &mut self.sways[i];
        s.master = master;
        s.amp = clamp(amp, -4.0, 4.0);
        s.ready = false;
    }

    /// 把一顆質點套到一個部件上，回傳編號；放不下或編號不對時回傳 −1。
    #[allow(clippy::too_many_arguments)]
    pub fn add_bind(&mut self, part: u32, sway: u32, kind: u32, gain: f64, power: f64, col: Option<f64>) -> i32 {
        if self.bind_count >= MAX_BINDS || part as usize >= self.part_count || sway as usize >= self.sway_count || kind > bind::SQUASH {
            return -1;
        }
        let i = self.bind_count;
        self.binds[i] = Bind { part, sway, kind, gain, power: if power > 0.05 { power } else { 0.05 }, col: col.unwrap_or(0.0), col_on: col.is_some() };
        self.bind_count += 1;
        i as i32
    }

    pub fn set_param(&mut self, id: usize, value: f64) {
        if id < param::COUNT {
            self.manual[id] = value;
        }
    }

    /// 戳一下（原圖座標）：頭像果凍一樣先壓扁再彈回來，戳的位置偏哪邊就往另一邊晃。
    pub fn poke(&mut self, x: f64, y: f64, strength: f64) {
        let h = self.head;
        let s = clamp(strength, 0.0, 2.0);
        let du = clamp((x - h.cx) / h.rx, -1.5, 1.5);
        let dv = (y - h.cy) / h.ry;
        // 戳在頭上最有感；戳在身體上，頭只會輕輕彈一下
        let near = if dv > 1.3 { 0.45 } else { 1.0 };
        let w = 2.0 * PI * sqrt(self.jelly.k) / (2.0 * PI);
        let kick = s * near * self.jelly.limit * w * 1.4;
        self.head_sway.v[1] += kick;
        self.head_sway.v[0] -= du * kick * 0.35;
    }

    /// 這一幀的目標值：手動值，加上自動動作。
    fn targets(&mut self, dt: f64, snap: bool) -> ([f64; param::COUNT], f64, f64) {
        use param::*;
        let a = self.auto;
        // 只在兩次眨眼之間接手。已經看到的眨眼自然完成，重開時也從下一次完整眨眼開始。
        if snap || !self.idle.blink_in_progress() {
            self.show_blink = a & auto::BLINK != 0;
        }
        let io = self.idle.step(dt);
        let mut tg = self.manual;
        let blink = if self.show_blink { io.eye_open } else { 1.0 };
        let auto_breath = a & auto::BREATH != 0;
        let delta = dt / BREATH_BLEND_TIME;
        self.breath_mix = if snap || self.t == dt {
            if auto_breath { 1.0 } else { 0.0 }
        } else {
            clamp(self.breath_mix + if auto_breath { delta } else { -delta }, 0.0, 1.0)
        };
        let w = smoothstep(0.0, 1.0, self.breath_mix);
        let breath = clamp(self.manual[BREATH], 0.0, 1.0) * (1.0 - w) + io.breath * w;
        if a & auto::FOLLOW != 0 {
            let (px, py) = (clamp(self.pointer[0], -1.0, 1.0), clamp(self.pointer[1], -1.0, 1.0));
            // 官方 SDK 的拖曳對應：頭 = (x, y)，歪頭 = −x·y，眼球 = (x, y)；身體在下面跟著頭
            tg[ANGLE_X] = px;
            tg[ANGLE_Y] = py;
            tg[ANGLE_Z] = -px * py;
            tg[GAZE_X] = px;
            tg[GAZE_Y] = py;
        } else if a & auto::GAZE != 0 {
            tg[GAZE_X] = io.gaze_x;
            tg[GAZE_Y] = io.gaze_y;
        }
        if a & auto::SWAY != 0 {
            // 官方範例的程式化擺動（±30 單位換成 ±1）：週期互不成整數比，看不出重複。跟著指標時降到三成。
            let k = if a & auto::FOLLOW != 0 { 0.3 } else { 1.0 };
            let w = 2.0 * PI * self.t;
            tg[ANGLE_X] += k * (7.5 / 30.0) * sin(w / 6.53);
            tg[ANGLE_Y] += k * (4.0 / 30.0) * sin(w / 3.53);
            tg[ANGLE_Z] += k * (5.0 / 30.0) * sin(w / 5.53);
            tg[BODY_X] += k * (2.0 / 10.0) * sin(w / 15.53);
        }
        // 吸氣時頭跟著胸口微微抬起
        tg[ANGLE_Y] += BREATH_NOD * breath;
        // 身體慢半拍跟著頭（加上去的是頭的目標，身體自己的彈簧比較慢）
        tg[BODY_X] += BODY_FOLLOW_X * clamp(tg[ANGLE_X], -1.0, 1.0);
        tg[BODY_Y] += BODY_FOLLOW_Y * clamp(tg[ANGLE_Y], -1.0, 1.0);
        tg[BODY_Z] += BODY_FOLLOW_Z * clamp(tg[ANGLE_Z], -1.0, 1.0);
        for (i, v) in tg.iter_mut().enumerate() {
            *v = if i == EYE_OPEN_0 || i == EYE_OPEN_1 || i == BREATH { clamp(*v, 0.0, 1.0) } else { clamp(*v, -1.0, 1.0) };
        }
        // 大幅轉頭時順便眨眼（真人轉頭時常常會眨眼）
        if a & auto::BLINK != 0 && dt > 0.0 {
            let f = clamp(dt / 0.15, 0.0, 1.0);
            let jump = math::abs(tg[ANGLE_X] - self.turn_lp[0]) + math::abs(tg[ANGLE_Y] - self.turn_lp[1]);
            if jump > TURN_BLINK && self.t - self.turn_blink_at > TURN_BLINK_COOLDOWN {
                self.idle.force_blink();
                self.turn_blink_at = self.t;
            }
            self.turn_lp[0] += (tg[ANGLE_X] - self.turn_lp[0]) * f;
            self.turn_lp[1] += (tg[ANGLE_Y] - self.turn_lp[1]) * f;
        } else {
            self.turn_lp = [tg[ANGLE_X], tg[ANGLE_Y]];
        }
        (tg, blink, breath)
    }

    /// 前進 dt 秒：自動動作、彈簧、晃動、重算所有頂點。
    pub fn step(&mut self, dt: f64) {
        let dt = clamp(dt, 0.0, 0.5);
        self.t += dt;
        let (tg, blink, breath) = self.targets(dt, false);
        for i in 0..param::COUNT {
            let [k, z] = SPRINGS[i];
            self.out[i] = if k > 0.0 { self.springs[i].follow(k, z, tg[i], dt) } else { tg[i] };
        }
        self.out[param::BREATH] = breath;
        self.apply_blink(blink);
        if self.auto & auto::PHYSICS != 0 {
            if self.auto & auto::LIFE != 0 {
                self.twitch(dt);
            }
            self.physics(dt);
        } else {
            self.rest_physics();
        }
        self.deform();
    }

    /// 不經過彈簧，直接把參數放到目標（截圖、測試、拉滑桿時用）；晃動也回到靜止。
    pub fn snap(&mut self) {
        let (tg, blink, breath) = self.targets(0.0, true);
        for i in 0..param::COUNT {
            self.springs[i].snap(tg[i]);
            self.out[i] = tg[i];
        }
        self.out[param::BREATH] = breath;
        self.apply_blink(blink);
        self.rest_physics();
        self.deform();
    }

    fn apply_blink(&mut self, blink: f64) {
        for (eye, param) in self.eyes.iter().zip([param::EYE_OPEN_0, param::EYE_OPEN_1]) {
            // 在同一次自動眨眼裡留出約 37 ms 讓眼皮相接，再平順張開。
            let aperture = if eye.closed.is_some() { smoothstep(0.22, 1.0, blink) } else { blink };
            self.out[param] *= aperture;
        }
    }

    /// 所有質點放回錨點、速度歸零（只剩重力造成的下垂）
    fn rest_physics(&mut self) {
        self.head_sway.d = [0.0; 2];
        self.head_sway.v = [0.0; 2];
        let p = self.pose();
        let center = self.jelly_anchor(p);
        self.head_sway.p = center;
        self.head_sway.anchor = center;
        self.head_sway.ready = true;
        for i in 0..self.sway_count {
            let (a, g, r) = self.sway_anchor(i, &p);
            if self.sways[i].chained() {
                // 鏈：每一段停在含重力的方向，一段接一段
                let par = self.sways[i].parent;
                let (pp, pd) = if par >= 0 { (self.sways[par as usize].p, self.sways[par as usize].d) } else { (r, [0.0; 2]) };
                let s = &mut self.sways[i];
                s.rigid = g;
                s.root_w = r;
                s.rv = [a[0] - r[0], a[1] - r[1]];
                s.p = [pp[0] + s.rv[0], pp[1] + s.rv[1]];
                s.anchor = if par >= 0 { s.p } else { a };
                s.v = [0.0; 2];
                s.out = [r[0] + pd[0] + s.rv[0], r[1] + pd[1] + s.rv[1]];
                s.ang = 0.0;
                s.d = [s.out[0] - g[0], s.out[1] - g[1]];
                s.ready = true;
                continue;
            }
            let s = &mut self.sways[i];
            // 靜止時質點停在含重力的位置：歪頭時髮尾的下垂在截圖裡也看得到
            s.p = a;
            s.anchor = a;
            s.rigid = g;
            s.root_w = r;
            s.v = [0.0; 2];
            s.d = soft_limit(a[0] - g[0], a[1] - g[1], s.limit);
            s.ang = 0.0;
            s.ready = true;
        }
    }

    /// 耳朵自己抖一下
    fn twitch(&mut self, dt: f64) {
        self.twitch_next -= dt;
        if self.twitch_next > 0.0 {
            return;
        }
        self.twitch_next = TWITCH_MIN + self.rng.next() * (TWITCH_MAX - TWITCH_MIN);
        let mut ids = [0usize; MAX_SWAYS];
        let mut n = 0;
        for i in 0..self.sway_count {
            if self.sways[i].twitch {
                ids[n] = i;
                n += 1;
            }
        }
        if n == 0 {
            return;
        }
        let both = self.rng.next() < TWITCH_BOTH;
        let pick = ((self.rng.next() * n as f64) as usize).min(n - 1);
        let dir = if self.rng.next() < 0.5 { -1.0 } else { 1.0 };
        for (j, &i) in ids[..n].iter().enumerate() {
            if !both && j != pick {
                continue;
            }
            let s = &mut self.sways[i];
            let (rx, ry) = (s.tip[0] - s.root[0], s.tip[1] - s.root[1]);
            let len = sqrt(rx * rx + ry * ry);
            if len < 1.0 {
                continue;
            }
            // 垂直於耳根→耳尖的方向踢一下；兩耳一起抖時往外對稱
            let side = if both { if s.tip[0] < self.head.cx { -1.0 } else { 1.0 } } else { dir };
            let speed = TWITCH_KICK * s.limit * sqrt(s.k) * side;
            s.v[0] += -ry / len * speed;
            s.v[1] += rx / len * speed;
        }
    }

    /// 一顆質點這一幀的錨點（含重力）、剛性的髮尾位置、根部的位置
    fn sway_anchor(&self, i: usize, p: &Pose) -> ([f64; 2], [f64; 2], [f64; 2]) {
        let s = &self.sways[i];
        let (tx, ty, rx, ry) = match s.attach {
            attach::BODY => {
                let (tx, ty) = self.body_point(s.tip[0], s.tip[1], s.depth + s.lead, p);
                let (rx, ry) = self.body_point(s.root[0], s.root[1], s.depth, p);
                (tx, ty, rx, ry)
            }
            a => {
                let (surface, profile) = match a {
                    attach::HAIR_SIDE => (1.0, HeadProfile::SideLock),
                    attach::HEAD => (1.0, HeadProfile::Hair),
                    _ => (0.0, HeadProfile::Face),
                };
                let (tx, ty) = self.head_point(s.tip[0], s.tip[1], surface, s.depth + s.lead, profile, p);
                let (rx, ry) = self.head_point(s.root[0], s.root[1], surface, s.depth, profile, p);
                (tx, ty, rx, ry)
            }
        };
        // 重力：歪頭時，髮尾往下垂回去一些（繞根部轉回來）
        let g = s.gravity * p.roll;
        let (ax, ay) = if g != 0.0 { rotate_about(tx, ty, rx, ry, sin(-g), cos(-g)) } else { (tx, ty) };
        ([ax, ay], [tx, ty], [rx, ry])
    }

    /// 所有質點前進 dt 秒（1/240 秒的小步；錨點在這一幀裡線性移動）
    fn physics(&mut self, dt: f64) {
        let p = self.pose();
        let n0 = ceil(dt / (1.0 / 240.0));
        let n = if n0 < 1.0 { 1.0 } else { n0 };
        let h = dt / n;
        let life = self.auto & auto::LIFE != 0;
        for i in 0..self.sway_count {
            if self.sways[i].chained() {
                continue;
            }
            let (a, g, r) = self.sway_anchor(i, &p);
            let t0 = self.t - dt;
            let s = &mut self.sways[i];
            s.root_w = r;
            s.rigid = g;
            if !s.ready {
                s.p = a;
                s.anchor = a;
                s.v = [0.0; 2];
                s.ready = true;
            }
            let a0 = s.anchor;
            let va = if dt > 0.0 { [(a[0] - a0[0]) / dt, (a[1] - a0[1]) / dt] } else { [0.0; 2] };
            let c = 2.0 * sqrt(s.k) * s.zeta;
            let mut j = 0.0;
            while j < n {
                j += 1.0;
                let f = j / n;
                let ax = lerp(a0[0], a[0], f);
                let ay = lerp(a0[1], a[1], f);
                // 微風：目標本身慢慢飄（橫向為主）
                let (wx, wy) = if life && s.wind > 0.0 {
                    let w = s.wind * wind_at(t0 + f * dt, s.phase);
                    (w, w * 0.25)
                } else {
                    (0.0, 0.0)
                };
                let fx = s.k * (ax + wx - s.p[0]) - c * (s.v[0] - (1.0 - AIR) * va[0]);
                let fy = s.k * (ay + wy - s.p[1]) - c * (s.v[1] - (1.0 - AIR) * va[1]);
                s.v[0] += fx * h;
                s.v[1] += fy * h;
                s.p[0] += s.v[0] * h;
                s.p[1] += s.v[1] * h;
                // 甩得太猛：直接拉回最遠的距離
                let (dx, dy) = (s.p[0] - ax, s.p[1] - ay);
                let dist = sqrt(dx * dx + dy * dy);
                let far = s.limit * HARD_LIMIT;
                if dist > far {
                    s.p[0] = ax + dx * far / dist;
                    s.p[1] = ay + dy * far / dist;
                }
            }
            s.anchor = a;
            s.d = soft_limit(s.p[0] - g[0], s.p[1] - g[1], s.limit);
            // 質點偏離錨點的角度（繞根部；重力的下垂不算，靜止時是 0）：一般的質點也能當主擺錘
            let (ex, ey) = (a[0] - r[0], a[1] - r[1]);
            let l2 = ex * ex + ey * ey;
            s.ang = if l2 > 1.0 { (ex * (s.p[1] - a[1]) - ey * (s.p[0] - a[0])) / l2 } else { 0.0 };
        }
        self.chain_physics(dt, &p, n, h, life);
        // 頭的果凍：錨點是臉的正中央（貼在球面上），壓扁不算在錨點裡（不然會自己推自己）
        let j = self.jelly;
        if j.k > 0.0 && j.limit > 0.0 {
            let [ax, ay] = self.jelly_anchor(p);
            let s = &mut self.head_sway;
            if !s.ready {
                s.p = [ax, ay];
                s.anchor = [ax, ay];
                s.v = [0.0; 2];
                s.ready = true;
            }
            let a0 = s.anchor;
            let va = if dt > 0.0 { [(ax - a0[0]) / dt, (ay - a0[1]) / dt] } else { [0.0; 2] };
            let c = 2.0 * sqrt(j.k) * j.zeta;
            let mut i = 0.0;
            while i < n {
                i += 1.0;
                let f = i / n;
                let tx = lerp(a0[0], ax, f);
                let ty = lerp(a0[1], ay, f);
                let fx = j.k * (tx - s.p[0]) - c * (s.v[0] - (1.0 - AIR) * va[0]);
                let fy = j.k * (ty - s.p[1]) - c * (s.v[1] - (1.0 - AIR) * va[1]);
                s.v[0] += fx * h;
                s.v[1] += fy * h;
                s.p[0] += s.v[0] * h;
                s.p[1] += s.v[1] * h;
                let (dx, dy) = (s.p[0] - tx, s.p[1] - ty);
                let dist = sqrt(dx * dx + dy * dy);
                let far = j.limit * HARD_LIMIT;
                if dist > far {
                    s.p[0] = tx + dx * far / dist;
                    s.p[1] = ty + dy * far / dist;
                }
            }
            s.anchor = [ax, ay];
            s.d = soft_limit(s.p[0] - ax, s.p[1] - ay, j.limit);
        }
    }

    /// 髮束鏈前進 dt 秒：所有鏈的質點一起走小步（子節點要用父節點這一小步的位置）。
    /// 每一顆追「支點 + 這一段在頭上的方向（含重力）」，空氣阻力和一般的質點一樣；
    /// 甩太猛時拉回最遠的角度，再用桿子拉回這一段的長度，速度用位置差重算（PBD），桿子不會把能量加回去。
    fn chain_physics(&mut self, dt: f64, p: &Pose, n: f64, h: f64, life: bool) {
        let mut a1 = [[0.0f64; 2]; MAX_SWAYS];
        let mut rv1 = [[0.0f64; 2]; MAX_SWAYS];
        let mut any = false;
        for i in 0..self.sway_count {
            if !self.sways[i].chained() {
                continue;
            }
            any = true;
            let (a, g, r) = self.sway_anchor(i, p);
            rv1[i] = [a[0] - r[0], a[1] - r[1]];
            a1[i] = a;
            let par = self.sways[i].parent;
            let pivot = if par >= 0 { self.sways[par as usize].p } else { r };
            let s = &mut self.sways[i];
            s.rigid = g;
            s.root_w = r;
            if !s.ready {
                s.rv = rv1[i];
                s.p = [pivot[0] + rv1[i][0], pivot[1] + rv1[i][1]];
                s.anchor = if par >= 0 { s.p } else { a };
                s.v = [0.0; 2];
                s.ready = true;
            }
        }
        if !any {
            return;
        }
        let t0 = self.t - dt;
        // 這一小步每一顆用的支點、頭上的靜止向量、相對於它轉了幾度（子節點要用父節點的）
        let mut piv = [[0.0f64; 2]; MAX_SWAYS];
        let mut rvn = [[0.0f64; 2]; MAX_SWAYS];
        let mut j = 0.0;
        while j < n {
            j += 1.0;
            let f = j / n;
            for i in 0..self.sway_count {
                if !self.sways[i].chained() || self.sways[i].slaved() {
                    continue;
                }
                let par = self.sways[i].parent;
                let (pp, pv) = if par >= 0 { (self.sways[par as usize].p, self.sways[par as usize].v) } else { ([0.0; 2], [0.0; 2]) };
                // 彎曲剛性：上一段現在轉了幾度，這一段的靜止方向跟著轉 CHAIN_FOLLOW 倍
                let follow = if par >= 0 {
                    let q = par as usize;
                    let (rx, ry) = (rvn[q][0], rvn[q][1]);
                    let (cx, cy) = (pp[0] - piv[q][0], pp[1] - piv[q][1]);
                    CHAIN_FOLLOW * atan2(rx * cy - ry * cx, rx * cx + ry * cy)
                } else {
                    0.0
                };
                let s = &mut self.sways[i];
                let rv0 = [lerp(s.rv[0], rv1[i][0], f), lerp(s.rv[1], rv1[i][1], f)];
                rvn[i] = rv0;
                let (fs, fc) = (sin(follow), cos(follow));
                let rv = [rv0[0] * fc - rv0[1] * fs, rv0[0] * fs + rv0[1] * fc];
                let (pivot, va) = if par >= 0 {
                    let drv = if dt > 0.0 { [(rv1[i][0] - s.rv[0]) / dt, (rv1[i][1] - s.rv[1]) / dt] } else { [0.0; 2] };
                    (pp, [pv[0] + drv[0], pv[1] + drv[1]])
                } else {
                    let ax = lerp(s.anchor[0], a1[i][0], f);
                    let ay = lerp(s.anchor[1], a1[i][1], f);
                    let va = if dt > 0.0 { [(a1[i][0] - s.anchor[0]) / dt, (a1[i][1] - s.anchor[1]) / dt] } else { [0.0; 2] };
                    ([ax - rv0[0], ay - rv0[1]], va)
                };
                piv[i] = pivot;
                let anchor = [pivot[0] + rv[0], pivot[1] + rv[1]];
                let (wx, wy) = if life && s.wind > 0.0 {
                    let w = s.wind * wind_at(t0 + f * dt, s.phase);
                    (w, w * 0.25)
                } else {
                    (0.0, 0.0)
                };
                let c = 2.0 * sqrt(s.k) * s.zeta;
                let old = s.p;
                let fx = s.k * (anchor[0] + wx - s.p[0]) - c * (s.v[0] - (1.0 - AIR) * va[0]);
                let fy = s.k * (anchor[1] + wy - s.p[1]) - c * (s.v[1] - (1.0 - AIR) * va[1]);
                s.v[0] += fx * h;
                s.v[1] += fy * h;
                s.p[0] += s.v[0] * h;
                s.p[1] += s.v[1] * h;
                // 甩得太猛：拉回最遠的角度（用弧長算）
                let len = sqrt(rv[0] * rv[0] + rv[1] * rv[1]);
                let far = len * s.limit * DEG * HARD_LIMIT;
                let (dx, dy) = (s.p[0] - anchor[0], s.p[1] - anchor[1]);
                let dist = sqrt(dx * dx + dy * dy);
                if dist > far && dist > 0.0 {
                    s.p[0] = anchor[0] + dx * far / dist;
                    s.p[1] = anchor[1] + dy * far / dist;
                }
                // 桿子：拉回這一段的長度
                if s.rod > 0.0 && len > 1e-9 {
                    let (ex, ey) = (s.p[0] - pivot[0], s.p[1] - pivot[1]);
                    let el = sqrt(ex * ex + ey * ey);
                    if el > 1e-9 {
                        let k = s.rod * (len / el - 1.0);
                        s.p[0] += ex * k;
                        s.p[1] += ey * k;
                    }
                }
                if h > 0.0 {
                    s.v = [(s.p[0] - old[0]) / h, (s.p[1] - old[1]) / h];
                }
            }
        }
        // 這一幀的輸出：從髮根一段一段接下來
        for i in 0..self.sway_count {
            if !self.sways[i].chained() || self.sways[i].slaved() {
                continue;
            }
            let par = self.sways[i].parent;
            let (pp, pd, pang, follow) = if par >= 0 {
                let q = &self.sways[par as usize];
                let qpiv = if q.parent >= 0 { self.sways[q.parent as usize].p } else { q.root_w };
                let (rx, ry) = (q.rv[0], q.rv[1]);
                let (cx, cy) = (q.p[0] - qpiv[0], q.p[1] - qpiv[1]);
                (q.p, q.d, q.ang, CHAIN_FOLLOW * atan2(rx * cy - ry * cx, rx * cx + ry * cy))
            } else {
                (self.sways[i].root_w, [0.0; 2], 0.0, 0.0)
            };
            let s = &mut self.sways[i];
            s.rv = rv1[i];
            s.anchor = if par >= 0 { [pp[0] + rv1[i][0], pp[1] + rv1[i][1]] } else { a1[i] };
            let base = [s.root_w[0] + pd[0], s.root_w[1] + pd[1]];
            let (o, a) = s.chain_out(pp, base, follow, pang);
            s.out = o;
            s.ang = a;
            s.d = [s.out[0] - s.rigid[0], s.out[1] - s.rigid[1]];
        }
        // 跟著主擺錘的：角度 = amp × 主擺錘這一幀的角度，從自己的髮根（加上上一段的位移）接下來，長度不變
        for i in 0..self.sway_count {
            let m = self.sways[i].master;
            if m < 0 {
                continue;
            }
            let ma = self.sways[m as usize].ang;
            let par = self.sways[i].parent;
            let pd = if par >= 0 { self.sways[par as usize].d } else { [0.0; 2] };
            let s = &mut self.sways[i];
            s.rv = rv1[i];
            s.anchor = a1[i];
            let a = s.amp * ma;
            let (sn, cs) = (sin(a), cos(a));
            s.out = [s.root_w[0] + pd[0] + s.rv[0] * cs - s.rv[1] * sn, s.root_w[1] + pd[1] + s.rv[0] * sn + s.rv[1] * cs];
            s.p = s.out;
            s.v = [0.0; 2];
            s.ang = a;
            s.d = [s.out[0] - s.rigid[0], s.out[1] - s.rigid[1]];
        }
    }

    fn pose(&self) -> Pose {
        use param::*;
        let h = &self.head;
        let deg = PI / 180.0;
        let yaw = self.out[ANGLE_X] * h.yaw_max * deg;
        let pitch = self.out[ANGLE_Y] * h.pitch_max * deg;
        let tilt = self.out[BODY_Z] * BODY_TILT_DEG * deg;
        // 歪頭：頭自己的角度，加上身體傾斜帶過來的
        let roll = self.out[ANGLE_Z] * h.roll_max * deg + tilt;
        // 果凍：質點往下（d.y > 0）就壓扁、往上就拉長，面積不變
        // 壓扁最多 6%、拉長最多 3%（拉長太多看起來像被扯長）
        let sq = clamp(self.head_sway.d[1] / h.ry * self.jelly.squash, -0.03, 0.06);
        let sy_head = 1.0 - sq;
        let mut p = Pose {
            sy: sin(yaw),
            cy: cos(yaw),
            sp: sin(pitch),
            cp: cos(pitch),
            roll,
            roll_s: sin(roll),
            roll_c: cos(roll),
            body_yaw: self.out[BODY_X] * self.body.yaw_max * deg,
            body_lean: self.out[BODY_Y] * BODY_LEAN_PX,
            breath: self.out[BREATH],
            tilt_s: sin(tilt),
            tilt_c: cos(tilt),
            sx_head: 1.0 / sy_head,
            sy_head,
            pivot_x: h.pivot_x,
            pivot_y: h.pivot_y,
        };
        // 脖子跟著身體走，頭再跟著脖子
        let (nx, ny) = self.body_point(h.pivot_x, h.pivot_y, self.body.neck_depth, &p);
        p.pivot_x = nx;
        p.pivot_y = ny;
        p
    }

    /// 身體上的一個點：圓柱的左右轉（越上面轉越多）、挺胸、呼吸、傾斜。depth 是它在圓柱表面前面多少（半徑的倍數）。
    fn body_point(&self, x: f64, y: f64, depth: f64, p: &Pose) -> (f64, f64) {
        let h = &self.head;
        let b = &self.body;
        let span = h.bottom - h.pivot_y;
        let wy = if span > 1.0 { clamp((h.bottom - y) / span, 0.0, 1.0) } else { 0.0 };
        // 左右轉：圓柱表面的點真的轉，輪廓上的點不收窄（和頭一樣）
        let yaw = p.body_yaw * lerp(BODY_TWIST_BOTTOM, 1.0, wy);
        let u = (x - b.cx) / b.radius;
        let q = 1.0 - u * u;
        let zs = if q > 0.0 { sqrt(q) } else { 0.0 };
        let z = zs + depth;
        let (s, c) = (sin(yaw), cos(yaw));
        let x1 = b.cx + (u * lerp(1.0, c, zs) + z * s) * b.radius;
        // 挺胸：上面往上一點
        let y1 = y - p.body_lean * wy;
        // 呼吸：以底部為準往上拉，胸口稍微變寬
        let y2 = h.bottom - (h.bottom - y1) * (1.0 + BREATH_LIFT * p.breath);
        let x2 = b.cx + (x1 - b.cx) * (1.0 + BREATH_WIDE * p.breath * wy);
        // 傾斜：繞底部中央轉
        let dx = x2 - b.cx;
        let dy = y2 - h.bottom;
        (b.cx + dx * p.tilt_c - dy * p.tilt_s, h.bottom + dx * p.tilt_s + dy * p.tilt_c)
    }

    /// 水平錨點隨臉轉動。垂直錨點只跟身體與歪頭，避免點頭的弧線再觸發一次拉伸。
    fn jelly_anchor(&self, mut p: Pose) -> [f64; 2] {
        let h = &self.head;
        p.sx_head = 1.0;
        p.sy_head = 1.0;
        let (x, _) = self.head_point(h.cx, h.cy, 1.0, 0.0, HeadProfile::Face, &p);
        let y = p.pivot_y + (h.cx - h.pivot_x) * p.roll_s + (h.cy - h.pivot_y) * p.roll_c;
        [x, y]
    }

    /// 部件與物理錨點共用同一種頭部投影。
    #[allow(clippy::too_many_arguments)]
    fn head_point(&self, x: f64, y: f64, surface: f64, offset: f64, profile: HeadProfile, p: &Pose) -> (f64, f64) {
        let h = &self.head;
        let soft = if profile == HeadProfile::Face { 0.0 } else { HAIR_SOFT };
        let u = (x - h.cx) / h.rx;
        let v = (y - h.cy) / h.ry;
        let ve = if v > JAW_V { JAW_V } else { v };
        let ud = u * DEPTH_U;
        let q = 1.0 - ud * ud - ve * ve;
        // 轉頭時，額頭到髮心的深度沿頭型逐漸收斂；髮冠、前後髮與它們的錨點共用此剖面。
        // 若只採臉球，球頂以上近乎靜止，轉動會集中在瀏海高光所在的窄帶。
        let forehead = -ve;
        let yaw_depth = if forehead > 0.3 {
            let crown = sphere_depth(1.0 - ud * ud, HAIR_SOFT)
                * lerp(1.0, CROWN_DEPTH, smoothstep(0.0, CROWN_HEIGHT, forehead));
            if forehead >= 0.82 {
                crown
            } else {
                lerp(sphere_depth(q, soft), crown, smoothstep(0.3, 0.82, forehead))
            }
        } else {
            sphere_depth(q, soft)
        };
        // 鬢髮上端貼頭皮，下段往臉頰旁的共同深度過渡。整束跟得上轉頭，兩側筆畫也保有寬度。
        let yaw_depth = if profile == HeadProfile::SideLock {
            lerp(yaw_depth, 0.38, 0.55 * smoothstep(-0.65, 0.65, v))
        } else {
            yaw_depth
        };
        let zs = surface * yaw_depth;
        let z = zs + offset;
        // 上下看用的深度：u 只算 PITCH_U，兩頰、下顎角跟著五官和下巴一起上下，臉不會被拉長
        let up = ud * PITCH_U;
        let qp = 1.0 - up * up - ve * ve;
        let zp = surface * sphere_depth(qp, soft);
        // 真的旋轉只用在球面上的點；輪廓上的點（zs = 0）不跟著收窄，頭轉過去不會整顆變小
        let cyaw = lerp(1.0, p.cy, zs);
        let u1 = u * cyaw + z * p.sy;
        // 頭頂、耳朵與臉共用繞頸的俯仰；只有局部深度差形成五官與頭髮的前後位移。
        let pitch_depth = PITCH_BASE_DEPTH * p.cy + PITCH_RELIEF * ((zp + offset) * p.cy - u * p.sy * zs);
        let x1 = h.cx + u1 * h.rx;
        let y1 = h.pivot_y + (y - h.pivot_y) * p.cp - h.ry * pitch_depth * p.sp;
        // 果凍的壓扁以脖子為準（下巴不會離開脖子），再繞原本的脖子點歪頭，整顆移到身體帶過來的脖子位置
        let dx = (x1 - h.pivot_x) * p.sx_head;
        let dy = (y1 - h.pivot_y) * p.sy_head;
        (p.pivot_x + dx * p.roll_c - dy * p.roll_s, p.pivot_y + dx * p.roll_s + dy * p.roll_c)
    }

    fn deform(&mut self) {
        let p = self.pose();
        let physics = self.auto & auto::PHYSICS != 0;
        let jd = if physics { self.head_sway.d } else { [0.0; 2] };
        for pi in 0..self.part_count {
            let part = self.parts[pi];
            let profile = match part.role {
                role::HAIR_FRONT => HeadProfile::Hair,
                role::HAIR_SIDE => HeadProfile::SideLock,
                _ => HeadProfile::Face,
            };
            let side = if part.side == 0 || part.side == 1 { part.side as usize } else { 0 };
            let open = if part.side == 1 { self.out[param::EYE_OPEN_1] } else { self.out[param::EYE_OPEN_0] };
            let eye = self.eyes[side];
            let lid_layer = matches!(part.role, role::LASH_UPPER | role::LASH_LOWER | role::EYE_WHITE | role::CREASE);
            let (gx, gy) = (self.out[param::GAZE_X] * eye.gaze_x, -self.out[param::GAZE_Y] * eye.gaze_y);
            // 這個部件的晃動（在 binds 裡找；數量很少，直接掃）
            let mut my = [0usize; MAX_BINDS];
            let mut nb = 0;
            if physics {
                for b in 0..self.bind_count {
                    if self.binds[b].part as usize == pi {
                        my[nb] = b;
                        nb += 1;
                    }
                }
            }
            let cols = Cols::new(&self.binds, &my[..nb]);
            for k in part.first_vertex as usize..(part.first_vertex + part.vertex_count) as usize {
                let x0 = self.base[k * 2] as f64;
                let y0 = self.base[k * 2 + 1] as f64;
                let mut x = x0;
                let mut y = y0;
                let t = if part.h > 0.0 { clamp((y0 - part.y as f64) / part.h as f64, 0.0, 1.0) } else { 0.0 };
                let (nx, ny) = match part.role {
                    role::BODY => self.body_point(x, y, part.depth_top as f64, &p),
                    r => {
                        let mut surface = 1.0;
                        let mut offset = lerp(part.depth_top as f64, part.depth_bottom as f64, t);
                        match r {
                            role::HAIR_BACK => {
                                // 頭頂貼著球面轉；耳朵高度以下在臉的後面，整片照 depth_bottom 往反方向移
                                let v = (y - self.head.cy) / self.head.ry;
                                let s = smoothstep(BACK_V0, BACK_V1, v);
                                surface = 1.0 - s;
                                offset = lerp(part.depth_top as f64, part.depth_bottom as f64, s);
                            }
                            role::HEAD_FLAT => surface = 0.0,
                            _ if lid_layer => y = eye.lid_y(r, x, y, open),
                            role::IRIS => {
                                x += gx;
                                y += gy;
                            }
                            role::BROW => y += (1.0 - open) * BROW_DROP,
                            _ => {}
                        }
                        let (hx, hy) = self.head_point(x, y, surface, offset, profile, &p);
                        // 臉的下半部軟軟的：轉頭、被戳時慢一點跟上（越往下巴越多）
                        // 閉合時重疊的眼皮與眼白也須取得相同的晃動權重。
                        let skin_y = if lid_layer && eye.closed.is_some() { y } else { y0 };
                        let v = (skin_y - self.head.cy) / self.head.ry;
                        let soft = self.jelly.soft * smoothstep(-0.2, 1.1, v);
                        let (hx, hy) = (hx + jd[0] * soft, hy + jd[1] * soft * 0.3);
                        if r == role::FACE {
                            let w = smoothstep(NECK_V0, NECK_V1, v);
                            if w > 0.0 {
                                let (bx, by) = self.body_point(x, y, self.body.neck_depth, &p);
                                (lerp(hx, bx, w), lerp(hy, by, w))
                            } else {
                                (hx, hy)
                            }
                        } else {
                            (hx, hy)
                        }
                    }
                };
                let (mut fx, mut fy) = (nx, ny);
                if nb > 0 {
                    let (dx, dy) = self.apply_binds(&my[..nb], &cols, x0, y0, fx, fy);
                    fx = dx;
                    fy = dy;
                }
                self.positions[k * 2] = fx as f32;
                self.positions[k * 2 + 1] = fy as f32;
            }
        }
        // 全部髮片先完成各自的晃動，再取同一幀的位移。雙向接縫與繪製順序無關。
        let seams = &mut self.seams[..self.seam_count];
        for sample in seams.iter_mut() {
            for axis in 0..2 {
                let target = 2 * sample.vertex + axis;
                let mut motion = 0.0;
                for i in 0..3 {
                    let source = 2 * sample.source[i] as usize + axis;
                    motion += (self.positions[source] - self.base[source]) * sample.barycentric[i];
                }
                sample.delta[axis] = (motion - (self.positions[target] - self.base[target])) * sample.weight;
            }
        }
        for sample in seams.iter() {
            self.positions[2 * sample.vertex] += sample.delta[0];
            self.positions[2 * sample.vertex + 1] += sample.delta[1];
        }
    }

    /// 把這個部件的晃動套到一個頂點上（x0, y0 是原圖位置，(x, y) 是已經跟著頭或身體動過的位置）
    fn apply_binds(&self, ids: &[usize], cols: &Cols, x0: f64, y0: f64, x: f64, y: f64) -> (f64, f64) {
        let (mut ox, mut oy) = (x, y);
        let mut chain_cols_done = false;
        for &b in ids {
            let bd = &self.binds[b];
            let s = &self.sways[bd.sway as usize];
            let (rx, ry) = (s.tip[0] - s.root[0], s.tip[1] - s.root[1]);
            let len2 = rx * rx + ry * ry;
            let t = if len2 > 1.0 { ((x0 - s.root[0]) * rx + (y0 - s.root[1]) * ry) / len2 } else { 1.0 };
            let t = clamp(t, 0.0, 1.0);
            match bd.kind {
                bind::BEND | bind::SAG => {
                    let w = if bd.kind == bind::BEND { math::powf(t, bd.power) } else { sin(PI * t) };
                    let w = w * bd.gain * if bd.col_on { cols.weight(0, b, x0) } else { 1.0 };
                    ox += s.d[0] * w;
                    oy += s.d[1] * w;
                }
                bind::SHIFT => {
                    ox += s.d[0] * bd.gain;
                    oy += s.d[1] * bd.gain;
                }
                bind::CURL => {
                    // 根部→剛性尖端的向量轉到根部→質點的角度；每個頂點照它離根部多遠轉一部分
                    let (ax, ay) = (s.rigid[0] - s.root_w[0], s.rigid[1] - s.root_w[1]);
                    let l2 = ax * ax + ay * ay;
                    if l2 > 1.0 {
                        let ang = (ax * s.d[1] - ay * s.d[0]) / l2 * bd.gain;
                        let (vx, vy) = (x0 - s.root[0], y0 - s.root[1]);
                        let f = clamp(sqrt(vx * vx + vy * vy) / sqrt(rx * rx + ry * ry), 0.0, 1.5);
                        let a = ang * math::powf(f, bd.power);
                        let (sn, cs) = (sin(a), cos(a));
                        let (nx, ny) = rotate_about(ox, oy, s.root_w[0], s.root_w[1], sn, cs);
                        ox = nx;
                        oy = ny;
                    }
                }
                bind::ROTATE => {
                    // 根部→剛性髮尾的向量轉到根部→質點：小角度，用外積就夠準
                    let (ax, ay) = (s.rigid[0] - s.root_w[0], s.rigid[1] - s.root_w[1]);
                    let l2 = ax * ax + ay * ay;
                    if l2 > 1.0 {
                        let ang = (ax * s.d[1] - ay * s.d[0]) / l2 * bd.gain * smoothstep(0.0, 0.4, t);
                        let (sn, cs) = (sin(ang), cos(ang));
                        let (nx, ny) = rotate_about(ox, oy, s.root_w[0], s.root_w[1], sn, cs);
                        ox = nx;
                        oy = ny;
                    }
                }
                bind::CHAIN if bd.col_on => {
                    // 有欄位的 chain（瀏海影子跟著蓋在它上面的那幾束）：同一組一起算，從同一個位置出發、照欄位權重加起來
                    if chain_cols_done {
                        continue;
                    }
                    chain_cols_done = true;
                    let (mut sx, mut sy) = (0.0, 0.0);
                    for &c in ids {
                        let cd = &self.binds[c];
                        if cd.kind != bind::CHAIN || !cd.col_on {
                            continue;
                        }
                        let w = cols.weight(2, c, x0);
                        if w <= 0.0 {
                            continue;
                        }
                        let (nx, ny) = self.chain_skin(cd.sway as usize, cd.power, cd.gain, x0, y0, ox, oy);
                        sx += (nx - ox) * w;
                        sy += (ny - oy) * w;
                    }
                    ox += sx;
                    oy += sy;
                }
                bind::CHAIN => {
                    let (nx, ny) = self.chain_skin(bd.sway as usize, bd.power, bd.gain, x0, y0, ox, oy);
                    ox = nx;
                    oy = ny;
                }
                bind::SQUASH => {
                    if len2 > 1.0 {
                        let dy = s.d[1];
                        oy += dy * math::powf(t, bd.power);
                        ox -= (x0 - s.root[0]) * bd.gain * dy / sqrt(len2) * sin(PI * t);
                    }
                }
                bind::SWING => {
                    let a = s.ang * bd.gain * math::powf(t, bd.power) * if bd.col_on { cols.weight(1, b, x0) } else { 1.0 };
                    if a != 0.0 {
                        let (sn, cs) = (sin(a), cos(a));
                        let (nx, ny) = rotate_about(ox, oy, s.root_w[0], s.root_w[1], sn, cs);
                        ox = nx;
                        oy = ny;
                    }
                }
                _ => {}
            }
        }
        (ox, oy)
    }

    /// 髮束鏈的蒙皮。(x0, y0) 是頂點在原圖的位置，(x, y) 是它已經跟著頭動過的位置。
    /// 1. 頂點在髮束上的位置 sp：投影到原圖上的折線（髮根 → 每一顆質點），0..段數；髮根以上是 0、髮尾以下是段數。
    /// 2. 每一段的變換：繞上一顆的剛性位置，轉到這一段輸出的角度、沿著這一段伸縮，再移到上一顆的輸出位置。
    /// 3. 最近的關節前後 CHAIN_BLEND 段長內，兩段的結果 smoothstep 交接；髮根 glue 段長以內漸漸回到原本的位置。
    #[allow(clippy::too_many_arguments)]
    fn chain_skin(&self, first: usize, glue: f64, gain: f64, x0: f64, y0: f64, x: f64, y: f64) -> (f64, f64) {
        let mut js = [0usize; CHAIN_MAX];
        let mut kc = 0usize;
        let mut j = first;
        loop {
            js[kc] = j;
            kc += 1;
            if kc >= CHAIN_MAX || j + 1 >= self.sway_count || self.sways[j + 1].parent != j as i32 {
                break;
            }
            j += 1;
        }
        // 1. 投影到折線
        let mut best = f64::MAX;
        let mut sp = 0.0;
        let mut a = self.sways[first].root;
        for (k, &jk) in js[..kc].iter().enumerate() {
            let b = self.sways[jk].tip;
            let (ex, ey) = (b[0] - a[0], b[1] - a[1]);
            let l2 = ex * ex + ey * ey;
            let u = if l2 > 1e-9 { clamp(((x0 - a[0]) * ex + (y0 - a[1]) * ey) / l2, 0.0, 1.0) } else { 0.0 };
            let (qx, qy) = (a[0] + ex * u - x0, a[1] + ey * u - y0);
            let dd = qx * qx + qy * qy;
            if dd < best {
                best = dd;
                sp = k as f64 + u;
            }
            a = b;
        }
        // 2. 第 k 段（0 起算）的變換
        let seg = |k: usize| -> (f64, f64) {
            let s1 = &self.sways[js[k]];
            let (rw0, o0) = if k == 0 { (self.sways[first].root_w, self.sways[first].root_w) } else { (self.sways[js[k - 1]].rigid, self.sways[js[k - 1]].out) };
            let r = [s1.rigid[0] - rw0[0], s1.rigid[1] - rw0[1]];
            let o = [s1.out[0] - o0[0], s1.out[1] - o0[1]];
            let lr = sqrt(r[0] * r[0] + r[1] * r[1]);
            let lo = sqrt(o[0] * o[0] + o[1] * o[1]);
            let (ax, ay) = (x - rw0[0], y - rw0[1]);
            if lr < 1e-9 || lo < 1e-9 {
                return (o0[0] + ax, o0[1] + ay);
            }
            let cs = (r[0] * o[0] + r[1] * o[1]) / (lr * lo);
            let sn = (r[0] * o[1] - r[1] * o[0]) / (lr * lo);
            let (ux, uy) = (r[0] / lr, r[1] / lr);
            let along = (lo / lr - 1.0) * (ax * ux + ay * uy);
            let (bx, by) = (ax + along * ux, ay + along * uy);
            (o0[0] + bx * cs - by * sn, o0[1] + bx * sn + by * cs)
        };
        let (mut tx, mut ty) = if kc == 1 {
            seg(0)
        } else {
            let kj = clamp(floor(sp + 0.5), 1.0, (kc - 1) as f64);
            let w = smoothstep(kj - CHAIN_BLEND, kj + CHAIN_BLEND, sp);
            let ki = kj as usize;
            let (ax, ay) = seg(ki - 1);
            let (bx, by) = seg(ki);
            (lerp(ax, bx, w), lerp(ay, by, w))
        };
        // 3. 髮根貼著頭皮
        if glue > 0.0 {
            let g = 1.0 - smoothstep(0.0, glue, sp);
            tx = lerp(tx, x, g);
            ty = lerp(ty, y, g);
        }
        (lerp(x, tx, gain), lerp(y, ty, gain))
    }
}

/// 一個部件上最多幾個有欄位的綁定（每一種）
const PART_COLS: usize = 32;

/// 有欄位的綁定（同一個部件有好幾顆質點，各管一欄，例如前髮左、中、右）：照欄位的 x 排好，
/// 頂點照它的 x 在相鄰兩欄之間 smoothstep 交接，加起來等於 1。bend／sag 一組、swing 一組、chain 一組，各自交接。
/// 每個部件算一次（不是每個頂點）。
struct Cols {
    x: [[f64; PART_COLS]; 3],
    id: [[usize; PART_COLS]; 3],
    n: [usize; 3],
}

impl Cols {
    fn pool(kind: u32) -> Option<usize> {
        match kind {
            bind::BEND | bind::SAG => Some(0),
            bind::SWING => Some(1),
            bind::CHAIN => Some(2),
            _ => None,
        }
    }

    fn new(binds: &[Bind], ids: &[usize]) -> Self {
        let mut c = Cols { x: [[0.0; PART_COLS]; 3], id: [[0; PART_COLS]; 3], n: [0; 3] };
        for &b in ids {
            let bd = &binds[b];
            if !bd.col_on {
                continue;
            }
            if let Some(q) = Cols::pool(bd.kind) {
                if c.n[q] >= PART_COLS {
                    continue;
                }
                // 依 x 排序插入
                let mut j = c.n[q];
                while j > 0 && c.x[q][j - 1] > bd.col {
                    c.x[q][j] = c.x[q][j - 1];
                    c.id[q][j] = c.id[q][j - 1];
                    j -= 1;
                }
                c.x[q][j] = bd.col;
                c.id[q][j] = b;
                c.n[q] += 1;
            }
        }
        c
    }

    /// 綁定 b（在第 q 組）在 x0 的權重
    fn weight(&self, q: usize, b: usize, x0: f64) -> f64 {
        let (cols, ids, nc) = (&self.x[q], &self.id[q], self.n[q]);
        if nc <= 1 {
            return 1.0;
        }
        let mut j = 0;
        while j < nc && ids[j] != b {
            j += 1;
        }
        if j >= nc {
            return 1.0;
        }
        let c = cols[j];
        if x0 <= cols[0] {
            return if j == 0 { 1.0 } else { 0.0 };
        }
        if x0 >= cols[nc - 1] {
            return if j == nc - 1 { 1.0 } else { 0.0 };
        }
        if x0 >= c {
            if j + 1 < nc && x0 < cols[j + 1] {
                1.0 - smoothstep(c, cols[j + 1], x0)
            } else {
                0.0
            }
        } else if j > 0 && x0 >= cols[j - 1] {
            smoothstep(cols[j - 1], c, x0)
        } else {
            0.0
        }
    }
}

/// 軟性上限：小的差距幾乎不變，接近 limit 時越來越難再拉開（x / sqrt(1 + x²)）。
fn soft_limit(dx: f64, dy: f64, limit: f64) -> [f64; 2] {
    let d = sqrt(dx * dx + dy * dy);
    if d < 1e-9 || limit <= 0.0 {
        return [dx, dy];
    }
    let x = d / limit;
    // limit · x / (1 + x⁴)^(1/4)：x 小時幾乎等於 x，x 大時趨近 limit
    let k = 1.0 / sqrt(sqrt(1.0 + x * x * x * x));
    [dx * k, dy * k]
}

impl Default for Engine {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------- wasm 介面
// 一個 wasm 實例一個人偶。畫面那邊用 pp_positions() 等指標直接讀記憶體；沒有配置記憶體，指標不會變。

static mut ENGINE: Engine = Engine::zeroed();

#[allow(clippy::mut_from_ref)]
fn eng() -> &'static mut Engine {
    // 單執行緒（wasm）；主機上的測試直接建 Engine，不走這裡
    unsafe { &mut *core::ptr::addr_of_mut!(ENGINE) }
}

#[no_mangle]
pub extern "C" fn pp_version() -> u32 {
    VERSION
}
#[no_mangle]
pub extern "C" fn pp_init(seed: u32) {
    eng().reset(seed);
}
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn pp_head(cx: f32, cy: f32, rx: f32, ry: f32, pivot_x: f32, pivot_y: f32, yaw_max: f32, pitch_max: f32, roll_max: f32, bottom: f32) {
    eng().set_head(cx as f64, cy as f64, rx as f64, ry as f64, pivot_x as f64, pivot_y as f64, yaw_max as f64, pitch_max as f64, roll_max as f64, bottom as f64);
}
#[no_mangle]
pub extern "C" fn pp_body(cx: f32, radius: f32, yaw_max: f32, neck_depth: f32) {
    eng().set_body(cx as f64, radius as f64, yaw_max as f64, neck_depth as f64);
}
#[no_mangle]
pub extern "C" fn pp_jelly(k: f32, zeta: f32, limit: f32, squash: f32, soft: f32) {
    eng().set_jelly(k as f64, zeta as f64, limit as f64, squash as f64, soft as f64);
}
#[no_mangle]
pub extern "C" fn pp_lid_scratch() -> *mut f32 {
    eng().lid_scratch.as_mut_ptr()
}
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn pp_eye(side: u32, cx: f32, cy: f32, gaze_x: f32, gaze_y: f32, x0: f32, step: f32, n: u32) {
    eng().set_eye(side as usize, cx as f64, cy as f64, gaze_x as f64, gaze_y as f64, x0 as f64, step as f64, n as usize);
}
#[no_mangle]
pub extern "C" fn pp_eye_closed(side: u32, lx: f32, ly: f32, rx: f32, ry: f32, sag: f32) {
    if side < 2 && lx < rx && [lx, ly, rx, ry, sag].iter().all(|v| v.is_finite()) {
        eng().eyes[side as usize].closed = Some(ClosedLid { left: [lx as f64, ly as f64], right: [rx as f64, ry as f64], sag: sag as f64 });
    }
}
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn pp_add_part(role: u32, side: i32, x: f32, y: f32, w: f32, h: f32, cols: u32, rows: u32, depth_top: f32, depth_bottom: f32) -> i32 {
    eng().add_part(role, side, x, y, w, h, cols, rows, depth_top, depth_bottom)
}
#[no_mangle]
pub extern "C" fn pp_seam_sample(part: u32, local: u32, source: u32, weight: f32) -> bool {
    eng().add_seam_sample(part as usize, local, source as usize, weight)
}
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn pp_add_sway(attach: u32, root_x: f32, root_y: f32, tip_x: f32, tip_y: f32, depth: f32, k: f32, zeta: f32, limit: f32, gravity: f32, wind: f32, twitch: u32) -> i32 {
    eng().add_sway(attach, [root_x as f64, root_y as f64], [tip_x as f64, tip_y as f64], depth as f64, k as f64, zeta as f64, limit as f64, gravity as f64, wind as f64, twitch != 0)
}
/// col 不是有限的數（NaN）時表示沒有欄位
#[no_mangle]
pub extern "C" fn pp_add_bind(part: u32, sway: u32, kind: u32, gain: f32, power: f32, col: f32) -> i32 {
    let col = if col.is_finite() { Some(col as f64) } else { None };
    eng().add_bind(part, sway, kind, gain as f64, power as f64, col)
}
/// 髮尾額外的深度（呆毛這種長在頭頂、轉頭時本來幾乎不動的髮束用）
#[no_mangle]
pub extern "C" fn pp_sway_lead(sway: u32, lead: f32) {
    eng().set_sway_lead(sway, lead as f64);
}
/// 髮束鏈：parent 是上一顆（−1：支點是貼在頭上的 root），rod 是桿子的比例
#[no_mangle]
pub extern "C" fn pp_sway_chain(sway: u32, parent: i32, rod: f32) {
    eng().set_sway_chain(sway, parent, rod as f64);
}
/// 跟著主擺錘擺：master 是主擺錘的編號（要比它早加），amp 是角度的倍數
#[no_mangle]
pub extern "C" fn pp_sway_master(sway: u32, master: i32, amp: f32) {
    eng().set_sway_master(sway, master, amp as f64);
}
#[no_mangle]
pub extern "C" fn pp_vertex_count() -> u32 {
    eng().vertex_count as u32
}
#[no_mangle]
pub extern "C" fn pp_index_count() -> u32 {
    eng().index_count as u32
}
#[no_mangle]
pub extern "C" fn pp_positions() -> *const f32 {
    eng().positions.as_ptr()
}
#[no_mangle]
pub extern "C" fn pp_uvs() -> *const f32 {
    eng().uvs.as_ptr()
}
#[no_mangle]
pub extern "C" fn pp_indices() -> *const u32 {
    eng().indices.as_ptr()
}
#[no_mangle]
pub extern "C" fn pp_part_first_index(i: u32) -> u32 {
    let e = eng();
    if (i as usize) < e.part_count { e.parts[i as usize].first_index } else { 0 }
}
#[no_mangle]
pub extern "C" fn pp_part_index_count(i: u32) -> u32 {
    let e = eng();
    if (i as usize) < e.part_count { e.parts[i as usize].index_count } else { 0 }
}
#[no_mangle]
pub extern "C" fn pp_set(id: u32, value: f32) {
    eng().set_param(id as usize, value as f64);
}
#[no_mangle]
pub extern "C" fn pp_value(id: u32) -> f32 {
    let e = eng();
    if (id as usize) < param::COUNT { e.out[id as usize] as f32 } else { 0.0 }
}
#[no_mangle]
pub extern "C" fn pp_pointer(x: f32, y: f32) {
    eng().pointer = [x as f64, y as f64];
}
#[no_mangle]
pub extern "C" fn pp_poke(x: f32, y: f32, strength: f32) {
    eng().poke(x as f64, y as f64, strength as f64);
}
#[no_mangle]
pub extern "C" fn pp_auto(flags: u32) {
    eng().auto = flags;
}
#[no_mangle]
pub extern "C" fn pp_snap() {
    eng().snap();
}
#[no_mangle]
pub extern "C" fn pp_step(dt: f32) {
    eng().step(dt as f64);
}
/// 一顆質點這一幀的差距（測試、除錯用）：axis 0 是 x、1 是 y；i 是 MAX_SWAYS 時是頭的果凍
#[no_mangle]
pub extern "C" fn pp_sway_d(i: u32, axis: u32) -> f32 {
    let e = eng();
    let a = if axis == 0 { 0 } else { 1 };
    if (i as usize) < e.sway_count {
        e.sways[i as usize].d[a] as f32
    } else if i as usize == MAX_SWAYS {
        e.head_sway.d[a] as f32
    } else {
        0.0
    }
}

#[cfg(target_arch = "wasm32")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    core::arch::wasm32::unreachable()
}
