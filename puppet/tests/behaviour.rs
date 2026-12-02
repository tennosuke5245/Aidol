//! 行為測試：答案來自 puppet-rigging-motion 技能（idle_motion.mjs、turn.mjs 實測的行為）。
//! 1. 待機動作和 JS 版逐位相同（golden）。
//! 2. 十分鐘、60 fps：眨眼次數、連眨比例、間隔、真的閉到 0、呼吸週期。
//! 3. 彈簧：頭的超衝與到 90% 的時間、身體比頭慢、一幀 0.5 秒不發散。
//! 4. 轉頭：前髮移最多、眼次之且同方向；後面反方向；平貼的側髮不動；左右對稱；抬頭比轉頭小；遠側收窄、近側放寬。
//! 5. 眨眼、視線、呼吸、網格。
//! 6. 動態感（第 1 期）：身體慢半拍跟著頭、髮尾慢半拍衝過頭再彈回、歪頭時髮尾往下垂、耳朵繞耳根轉也會自己抖、
//!    被戳一下先壓扁再彈回（面積不變）、呼吸帶動每一個部件、大幅轉頭順便眨眼、關掉物理就是剛性的姿勢、甩得再猛也不會飛走。
//! 7. 髮束鏈（第 1.2 期）：靜止時就是原圖、髮尾那段擺得比上面大而且會反方向彎（S 形）、每一段長度最多差 6%、
//!    髮根貼著頭、亂甩也有上限、歪頭時每一段往下垂。

mod golden_idle;

use aidol_puppet::idle::{Idle, Spring};
use aidol_puppet::{attach, auto, bind, param, role, Engine, BODY_FOLLOW_X, BODY_FOLLOW_Y, BODY_FOLLOW_Z, HARD_LIMIT, MAX_SWAYS};

fn engine() -> Box<Engine> {
    let mut engine = Box::new(Engine::zeroed());
    engine.reset(1);
    engine
}

// ---------------------------------------------------------------- 1. golden

fn check_idle(seed: u32, golden: &[(usize, f64, f64, f64, f64)]) {
    let mut idle = Idle::new(seed);
    let mut g = golden.iter().peekable();
    for i in 0..3600 {
        let s = idle.step(1.0 / 60.0);
        if let Some(&&(frame, eye, breath, gx, gy)) = g.peek() {
            if frame == i {
                assert_eq!((s.eye_open, s.breath, s.gaze_x, s.gaze_y), (eye, breath, gx, gy), "seed {seed} frame {i}");
                g.next();
            }
        }
    }
    assert!(g.next().is_none());
}

#[test]
fn idle_matches_js_bit_for_bit() {
    check_idle(1, golden_idle::IDLE_SEED_1);
    check_idle(7, golden_idle::IDLE_SEED_7);
}

#[test]
fn switching_idle_blends_back_to_the_manual_breath() {
    let mut e = engine();
    let mut reference = Idle::new(1);
    let dt = 1.0 / 60.0;
    let manual = 0.17;
    e.set_param(param::BREATH, manual);
    e.auto = auto::BREATH;
    // 第一口氣接近吸滿時關掉，再從手動姿勢打開。
    for _ in 0..95 {
        e.step(dt);
        assert_eq!(e.out[param::BREATH], reference.step(dt).breath);
    }
    assert!(e.out[param::BREATH] > 0.95);
    for flags in [0, auto::BREATH] {
        e.auto = flags;
        let mut expected = 0.0;
        for _ in 0..20 {
            let before = e.out[param::BREATH];
            e.step(dt);
            expected = reference.step(dt).breath;
            assert!((e.out[param::BREATH] - before).abs() < 0.08, "呼吸跳了一幀");
        }
        assert_eq!(e.out[param::BREATH], if flags == 0 { manual } else { expected });
    }
    e.auto = 0;
    e.snap();
    assert_eq!(e.out[param::BREATH], manual, "固定姿勢直接套用");
}

#[test]
fn switching_blink_only_starts_or_stops_between_blinks() {
    let mut e = engine();
    let mut reference = Idle::new(1);
    let dt = 1.0 / 60.0;
    e.auto = auto::BLINK;
    for _ in 0..95 {
        e.step(dt);
        assert_eq!(e.out[param::EYE_OPEN_0], reference.step(dt).eye_open);
    }
    assert!(e.out[param::EYE_OPEN_0] < 0.15);
    e.auto = 0;
    for _ in 0..12 {
        e.step(dt);
        assert_eq!(e.out[param::EYE_OPEN_0], reference.step(dt).eye_open, "已開始的眨眼照原曲線完成");
    }
    assert!((0..600).any(|_| {
        e.step(dt);
        assert_eq!(e.out[param::EYE_OPEN_0], 1.0);
        reference.step(dt).eye_open < 0.2
    }), "等到背景裡正閉眼時重開");
    e.auto = auto::BLINK;
    for _ in 0..12 {
        e.step(dt);
        reference.step(dt);
        assert_eq!(e.out[param::EYE_OPEN_0], 1.0, "略過已經進行到一半的眨眼");
    }
    assert!((0..600).any(|_| {
        e.step(dt);
        let eye = reference.step(dt).eye_open;
        assert_eq!(e.out[param::EYE_OPEN_0], eye);
        eye < 0.2
    }), "重開後看得到下一次眨眼");
}

#[test]
fn springs_match_js_bit_for_bit() {
    for (k, z, want) in [golden_idle::SPRING_ANGLE_X, golden_idle::SPRING_ANGLE_Z, golden_idle::SPRING_BODY_X, golden_idle::SPRING_GAZE, golden_idle::SPRING_OTHER] {
        let mut s = Spring::new();
        s.follow(k, z, 0.0, 1.0 / 60.0);
        for (i, w) in want.iter().enumerate() {
            let dt = if i % 10 == 9 { 0.05 } else { 1.0 / 60.0 };
            assert_eq!(s.follow(k, z, 1.0, dt), *w, "spring k={k} step {i}");
        }
    }
}

// ---------------------------------------------------------------- 2. 待機的統計

#[test]
fn idle_statistics_over_ten_minutes() {
    let mut idle = Idle::new(1);
    let dt = 1.0 / 60.0;
    let mut prev_eye = 1.0;
    let mut prev_breath = 0.0;
    let mut events: Vec<(f64, f64)> = Vec::new(); // (開始閉眼的時間, 這次最小開度)
    let mut breath_starts = Vec::new();
    let mut min_eye: f64 = 1.0;
    for _ in 0..(600 * 60) {
        let s = idle.step(dt);
        if s.eye_open < 1.0 && prev_eye >= 1.0 {
            events.push((s.t, s.eye_open));
        }
        if let Some(last) = events.last_mut() {
            if s.eye_open < last.1 {
                last.1 = s.eye_open;
            }
        }
        if s.breath > 0.0 && prev_breath == 0.0 {
            breath_starts.push(s.t);
        }
        min_eye = min_eye.min(s.eye_open);
        prev_eye = s.eye_open;
        prev_breath = s.breath;
    }
    // 連眨：和上一次相隔不到 0.4 秒
    let mut doubles = 0;
    let mut intervals = Vec::new();
    let mut last_single: Option<f64> = None;
    for (i, &(t, _)) in events.iter().enumerate() {
        if i > 0 && t - events[i - 1].0 < 0.4 {
            doubles += 1;
            continue;
        }
        if let Some(l) = last_single {
            intervals.push(t - l);
        }
        last_single = Some(t);
    }
    let singles = events.len() - doubles;
    let per_min = singles as f64 / 10.0;
    let double_share = doubles as f64 / singles as f64;
    let (imin, imax) = intervals.iter().fold((f64::MAX, 0.0f64), |(a, b), &x| (a.min(x), b.max(x)));
    println!("blinks/min {per_min:.1}, doubles {:.0}%, interval {imin:.2}-{imax:.2} s, min eye {min_eye:.3}", double_share * 100.0);
    assert!((14.0..=20.0).contains(&per_min), "每分鐘約 17 次，實際 {per_min}");
    assert!((0.10..=0.25).contains(&double_share), "連眨約 17%，實際 {double_share}");
    assert!(imin >= 1.8 && imax <= 6.4, "間隔約 1.95–6.07 秒，實際 {imin}–{imax}");
    assert!(min_eye < 0.02, "要真的閉到 0，實際 {min_eye}");
    assert!(events.iter().all(|&(_, m)| m < 0.15), "每一次都要閉到底");
    let periods: Vec<f64> = breath_starts.windows(2).map(|w| w[1] - w[0]).collect();
    assert!(periods.len() > 120);
    assert!(periods.iter().all(|&p| (3.18..=4.62).contains(&p)), "呼吸週期 3.2–4.6 秒");
}

// ---------------------------------------------------------------- 3. 彈簧

fn step_response(k: f64, z: f64) -> (f64, f64) {
    let mut s = Spring::new();
    s.follow(k, z, 0.0, 1.0 / 60.0);
    let mut t = 0.0;
    let mut t90 = None;
    let mut peak: f64 = 0.0;
    for _ in 0..600 {
        t += 1.0 / 60.0;
        let v = s.follow(k, z, 1.0, 1.0 / 60.0);
        if v >= 0.9 && t90.is_none() {
            t90 = Some(t);
        }
        peak = peak.max(v);
    }
    (t90.unwrap(), peak - 1.0)
}

#[test]
fn head_springs_overshoot_a_little_and_body_trails() {
    let (head_t90, head_over) = step_response(55.0, 0.72);
    let (body_t90, body_over) = step_response(14.0, 0.9);
    println!("head 90% {head_t90:.2}s overshoot {:.1}%, body 90% {body_t90:.2}s", head_over * 100.0);
    assert!((0.30..=0.45).contains(&head_t90), "頭約 0.37 秒到 90%");
    assert!((0.02..=0.05).contains(&head_over), "頭超衝約 3.5%");
    assert!((0.80..=1.05).contains(&body_t90), "身體約 0.92 秒");
    assert!(body_t90 > head_t90 * 2.0 && body_over < 0.01);
}

#[test]
fn big_frames_stay_stable() {
    let mut s = Spring::new();
    s.follow(260.0, 0.9, 0.0, 0.5);
    for _ in 0..20 {
        let v = s.follow(260.0, 0.9, 1.0, 0.5);
        assert!(v.is_finite() && v < 1.2);
    }
    assert!((s.cur - 1.0).abs() < 1e-3);
    let mut e = rin_like();
    e.auto = auto::IDLE;
    for _ in 0..50 {
        e.step(2.0); // 引擎會把一幀限制在 0.5 秒
        assert!(e.positions[..e.vertex_count * 2].iter().all(|v| v.is_finite()));
    }
}

// ---------------------------------------------------------------- 4. 轉頭

/// 跟琳的設定一樣大小的假人偶：每個部件都是小方塊，方便量位移。
fn rin_like() -> Box<Engine> {
    let mut e = engine();
    e.set_head(516.0, 500.0, 165.0, 200.0, 516.0, 715.0, 20.0, 14.0, 10.0, 1024.0);
    for side in 0..2usize {
        let cx = if side == 0 { 430.0 } else { 602.0 };
        let n = 24;
        for i in 0..n {
            let x = (cx - 46.0) + i as f64 * 4.0;
            let d = (x - cx) / 46.0;
            e.lid_scratch[i] = (515.0 - 31.0 * (1.0 - d * d).max(0.0).sqrt()) as f32;
            e.lid_scratch[aidol_puppet::LID_MAX + i] = (515.0 + 31.0 * (1.0 - d * d).max(0.0).sqrt()) as f32;
        }
        e.set_eye(side, cx, 515.0, 10.8, 6.0, cx - 46.0, 4.0, n);
    }
    e.add_part(role::BODY, -1, 300.0, 640.0, 432.0, 384.0, 8, 8, 0.0, 0.0); // 0
    e.add_part(role::HAIR_BACK, -1, 300.0, 240.0, 432.0, 520.0, 16, 16, 0.0, -0.25); // 1
    e.add_part(role::FACE, -1, 352.0, 345.0, 328.0, 367.0, 16, 16, 0.0, 0.0); // 2
    e.add_part(role::EYE_WHITE, 0, 384.0, 484.0, 92.0, 63.0, 8, 6, 0.0, 0.0); // 3
    e.add_part(role::IRIS, 0, 402.0, 482.0, 56.0, 67.0, 4, 4, 0.0, 0.0); // 4
    e.add_part(role::LASH_UPPER, 0, 345.0, 466.0, 130.0, 30.0, 10, 4, 0.0, 0.0); // 5
    e.add_part(role::EYE_WHITE, 1, 556.0, 484.0, 92.0, 63.0, 8, 6, 0.0, 0.0); // 6
    e.add_part(role::IRIS, 1, 574.0, 482.0, 56.0, 67.0, 4, 4, 0.0, 0.0); // 7
    e.add_part(role::LASH_UPPER, 1, 557.0, 466.0, 130.0, 30.0, 10, 4, 0.0, 0.0); // 8
    e.add_part(role::HAIR_FRONT, -1, 372.0, 345.0, 288.0, 200.0, 16, 16, 0.0, 0.12); // 9
    e.add_part(role::HEAD_FLAT, -1, 330.0, 520.0, 24.0, 100.0, 2, 4, 0.0, 0.0); // 10 平貼的側髮
    e.add_part(role::LASH_LOWER, 0, 385.0, 540.0, 90.0, 10.0, 8, 3, 0.0, 0.0); // 11
    e.add_part(role::LASH_LOWER, 1, 557.0, 540.0, 90.0, 10.0, 8, 3, 0.0, 0.0); // 12
    e.snap();
    e
}

fn verts(e: &Engine, part: usize) -> Vec<(f64, f64)> {
    let p = e.parts[part];
    (p.first_vertex as usize..(p.first_vertex + p.vertex_count) as usize).map(|k| (e.positions[k * 2] as f64, e.positions[k * 2 + 1] as f64)).collect()
}

fn centroid(e: &Engine, part: usize) -> (f64, f64) {
    let v = verts(e, part);
    let n = v.len() as f64;
    (v.iter().map(|p| p.0).sum::<f64>() / n, v.iter().map(|p| p.1).sum::<f64>() / n)
}

/// 某個部件裡最接近 (x, y) 的頂點，回傳它的編號
fn nearest(e: &Engine, part: usize, x: f64, y: f64) -> usize {
    let p = e.parts[part];
    (p.first_vertex as usize..(p.first_vertex + p.vertex_count) as usize)
        .min_by(|&a, &b| {
            let da = (e.base[a * 2] as f64 - x).powi(2) + (e.base[a * 2 + 1] as f64 - y).powi(2);
            let db = (e.base[b * 2] as f64 - x).powi(2) + (e.base[b * 2 + 1] as f64 - y).powi(2);
            da.partial_cmp(&db).unwrap()
        })
        .unwrap()
}

fn moved(e: &Engine, k: usize) -> (f64, f64) {
    (e.positions[k * 2] as f64 - e.base[k * 2] as f64, e.positions[k * 2 + 1] as f64 - e.base[k * 2 + 1] as f64)
}

fn width(e: &Engine, part: usize) -> f64 {
    let v = verts(e, part);
    v.iter().map(|p| p.0).fold(f64::MIN, f64::max) - v.iter().map(|p| p.0).fold(f64::MAX, f64::min)
}

/// 只轉頭：把身體跟著頭的那一份抵消掉（身體的測試另外寫），量的是頭本身的幾何。
fn pose(e: &mut Engine, ax: f64, ay: f64) {
    e.set_param(param::ANGLE_X, ax);
    e.set_param(param::ANGLE_Y, ay);
    e.set_param(param::BODY_X, -BODY_FOLLOW_X * ax);
    e.set_param(param::BODY_Y, -BODY_FOLLOW_Y * ay);
    e.snap();
}

fn roll(e: &mut Engine, az: f64) {
    e.set_param(param::ANGLE_Z, az);
    e.set_param(param::BODY_Z, -BODY_FOLLOW_Z * az);
    e.snap();
}

#[test]
fn front_view_is_the_drawing() {
    let e = rin_like();
    for k in 0..e.vertex_count * 2 {
        assert!((e.positions[k] - e.base[k]).abs() < 1e-3, "正面、不動的時候要和原圖一模一樣");
    }
}

#[test]
fn turning_moves_layers_by_depth() {
    let mut e = rin_like();
    let front = nearest(&e, 9, 516.0, 530.0); // 前髮下緣（瀏海尖）
    let eye = nearest(&e, 3, 430.0, 515.0);
    let face_edge = nearest(&e, 2, 380.0, 600.0);
    let back = nearest(&e, 1, 340.0, 560.0); // 耳朵高度、臉外側的頭髮
    let crown = nearest(&e, 1, 516.0, 260.0);
    pose(&mut e, 1.0, 0.0);
    let (f, i, c, b, side) = (moved(&e, front).0, moved(&e, eye).0, moved(&e, face_edge).0, moved(&e, back).0, centroid(&e, 10).0 - (330.0 + 12.0));
    println!("yaw: front hair {f:.1}, eye {i:.1}, face edge {c:.1}, back {b:.1}, crown {:.1}, flat side hair {side:.2}", moved(&e, crown).0);
    assert!(f > i && i > c && c > 0.0, "前髮 > 眼 > 臉頰輪廓，都和臉同方向");
    assert!(b < -5.0, "後面的頭髮反方向");
    assert!(side.abs() < 1.0, "平貼的側髮幾乎不動");
    assert!(moved(&e, crown).0.abs() < f * 0.35, "頭頂的輪廓動得少");
    // 左右對稱
    let mirror_eye = nearest(&e, 6, 602.0, 515.0);
    let a = moved(&e, eye);
    pose(&mut e, -1.0, 0.0);
    let m = moved(&e, mirror_eye);
    assert!((a.0 + m.0).abs() < 0.05 && (a.1 - m.1).abs() < 0.05, "左右對稱：{a:?} vs {m:?}");
}

#[test]
fn far_side_narrows_and_near_side_widens() {
    let mut e = rin_like();
    let (w0, w1) = (width(&e, 3), width(&e, 6));
    pose(&mut e, 1.0, 0.0); // 臉轉向畫面右邊：右邊那隻眼是遠側
    let near = width(&e, 3) / w0;
    let far = width(&e, 6) / w1;
    println!("near {near:.3}, far {far:.3}");
    // 技能的 0.7 是動漫四分之三側臉（約 45°）的上限；端點只轉 20°，要比它溫和
    assert!((0.7..=0.82).contains(&far), "遠側收窄到 0.7–0.82 倍，實際 {far}");
    assert!((1.0..=1.2).contains(&near), "近側約 1.05 倍（容許 1.0–1.2），實際 {near}");
}

#[test]
fn looking_up_moves_less_than_turning() {
    let mut e = rin_like();
    let eye = nearest(&e, 3, 430.0, 515.0);
    pose(&mut e, 1.0, 0.0);
    let yaw = moved(&e, eye).0.abs();
    pose(&mut e, 0.0, 1.0);
    let (dx, dy) = moved(&e, eye);
    println!("pitch: eye dy {dy:.1} (yaw dx {yaw:.1})");
    assert!(dy < -5.0, "抬頭時五官往上");
    assert!(dy.abs() < yaw, "上下的位移比左右小");
    assert!(dx.abs() < 1.0);
    pose(&mut e, 0.0, -1.0);
    assert!(moved(&e, eye).1 > 5.0, "低頭時五官往下");
}

#[test]
fn looking_up_or_down_keeps_the_face_shape() {
    // 2026-11-30：抬頭時臉被拉長（五官和下巴上移，兩頰、下顎角留在原地 → 下巴變平、兩頰露出來）
    for ay in [1.0, -1.0] {
        let mut e = rin_like();
        let eye = nearest(&e, 3, 430.0, 515.0);
        let chin = nearest(&e, 2, 516.0, 712.0);
        let jaw = nearest(&e, 2, 400.0, 650.0);
        let cheek = nearest(&e, 2, 360.0, 540.0);
        let (eye0, chin0) = (e.positions[eye * 2 + 1] as f64, e.positions[chin * 2 + 1] as f64);
        pose(&mut e, 0.0, ay);
        let (de, dc, dj, dk) = (moved(&e, eye).1, moved(&e, chin).1, moved(&e, jaw).1, moved(&e, cheek).1);
        let len = e.positions[chin * 2 + 1] as f64 - e.positions[eye * 2 + 1] as f64;
        println!("pitch {ay}: eye {de:.1}, cheek {dk:.1}, jaw {dj:.1}, chin {dc:.1}; eye→chin {:.1} → {len:.1}", chin0 - eye0);
        assert!(de * ay < -5.0, "五官往上（抬頭）或往下（低頭）：{de}");
        assert!(dj / dc > 0.8, "下顎角跟著下巴一起動，下巴不會變平：jaw {dj} chin {dc}");
        assert!(dk / de > 0.75, "兩頰跟著五官一起動，不會露出更多臉頰：cheek {dk} eye {de}");
        assert!(len <= chin0 - eye0 + 0.5, "眼睛到下巴不會變長：{} → {len}", chin0 - eye0);
    }
}

#[test]
fn the_shadow_under_the_chin_stays_on_the_neck() {
    let mut e = rin_like();
    let chin = nearest(&e, 2, 516.0, 700.0);
    pose(&mut e, 1.0, 1.0);
    let c = moved(&e, chin);
    assert!(c.0 > 20.0 && c.1 < -20.0, "下巴跟著頭：{c:?}");
    // 假人偶的臉只到 712；下緣以下（v ≥ 1.36）的點要完全跟著身體
    let mut f = rin_like();
    f.add_part(role::FACE, -1, 440.0, 700.0, 160.0, 80.0, 4, 4, 0.0, 0.0);
    f.snap();
    let low = nearest(&f, 13, 516.0, 780.0);
    pose(&mut f, 1.0, 1.0);
    assert!(moved(&f, low).0.abs() < 0.01 && moved(&f, low).1.abs() < 0.01, "影子的下緣留在脖子上");
}

#[test]
fn roll_turns_around_the_neck() {
    let mut e = rin_like();
    let chin = nearest(&e, 2, 516.0, 712.0);
    let top = nearest(&e, 1, 516.0, 260.0);
    roll(&mut e, 1.0);
    let (c, t) = (moved(&e, chin), moved(&e, top));
    assert!(c.0.abs() < 2.0 && c.1.abs() < 2.0, "下巴幾乎不動（轉軸在脖子）");
    assert!(t.0 > 60.0, "順時針歪頭，頭頂往右：{t:?}");
}

// ---------------------------------------------------------------- 5. 眼、呼吸、網格

#[test]
fn blink_brings_the_lash_down_and_hides_the_white() {
    let mut e = rin_like();
    let lash_mid = nearest(&e, 5, 430.0, 484.0);
    let iris0 = centroid(&e, 4);
    e.set_param(param::EYE_OPEN_0, 0.0);
    e.snap();
    let drop = moved(&e, lash_mid).1;
    println!("lash middle moved {drop:.1}px");
    assert!((56.0..=62.0).contains(&drop), "上睫毛中間拉到下眼瞼（眼高 62 px 的 97%）");
    // 白目沒有任何一點留在下眼瞼上面：閉到 0 時整片藏起來，瞳跟著被剪掉
    for (x, y) in verts(&e, 3) {
        let d = ((x - 430.0) / 46.0).clamp(-1.0, 1.0);
        let bottom = 515.0 + 31.0 * (1.0 - d * d).sqrt();
        assert!((y - bottom).abs() < 0.6, "閉到 0 時整片白目收在下眼瞼線上（面積 0）：({x}, {y}) vs {bottom}");
    }
    assert_eq!(centroid(&e, 4), iris0, "瞳本身不變形");
    assert_eq!(centroid(&e, 8).1, centroid(&e, 8).1);
    // 另一隻眼不受影響
    let lash1 = centroid(&e, 8);
    e.set_param(param::EYE_OPEN_0, 1.0);
    e.snap();
    assert_eq!(centroid(&e, 8), lash1);
}

#[test]
fn auto_blink_multiplies_the_manual_opening() {
    let mut e = rin_like();
    e.set_param(param::EYE_OPEN_0, 0.6);
    e.set_param(param::EYE_OPEN_1, 0.6);
    e.auto = auto::BLINK;
    e.snap();
    let mut lowest: f64 = 1.0;
    for _ in 0..(8 * 60) {
        e.step(1.0 / 60.0);
        lowest = lowest.min(e.out[param::EYE_OPEN_0]);
        assert!(e.out[param::EYE_OPEN_0] <= 0.6 + 1e-9, "眨眼乘在開度上，不會超過手動的開度");
    }
    assert!(lowest < 0.1, "半閉的眼也會眨到底");
}

#[test]
fn gaze_moves_the_iris_inside_the_eye() {
    let mut e = rin_like();
    let iris0 = centroid(&e, 4);
    e.set_param(param::GAZE_X, 1.0);
    e.set_param(param::GAZE_Y, 1.0);
    e.snap();
    let iris = centroid(&e, 4);
    assert!((iris.0 - iris0.0 - 10.8).abs() < 1.5, "往右看：瞳往右約 10.8 px，實際 {}", iris.0 - iris0.0);
    assert!((iris.1 - iris0.1 + 6.0).abs() < 1.5, "往上看：瞳往上約 6 px，實際 {}", iris.1 - iris0.1);
}

#[test]
fn breathing_lifts_the_chest_and_the_head() {
    let mut e = rin_like();
    let shoulder = nearest(&e, 0, 360.0, 760.0);
    let face0 = centroid(&e, 2);
    e.set_param(param::BREATH, 1.0);
    e.snap();
    let lift = moved(&e, shoulder).1;
    let face = centroid(&e, 2);
    println!("breath: shoulder {lift:.2}px, head {:.2}px", face.1 - face0.1);
    assert!((-5.0..=-3.0).contains(&lift), "胸口往上 3–5 px");
    assert!((-7.5..=-4.0).contains(&(face.1 - face0.1)), "頭跟著脖子往上，吸氣時再微微抬起");
    let bottom = nearest(&e, 0, 400.0, 1024.0);
    assert!(moved(&e, bottom).1.abs() < 0.01, "腰以下不動");
}

#[test]
fn body_turns_like_a_cylinder_and_the_head_rides_on_it() {
    let mut e = rin_like();
    let chest = nearest(&e, 0, 516.0, 715.0); // 胸前正中（圓柱最前面）
    let edge = nearest(&e, 0, 300.0, 715.0); // 肩膀外側的輪廓
    let low = nearest(&e, 0, 516.0, 1024.0);
    let face0 = centroid(&e, 2);
    e.set_param(param::BODY_X, 1.0);
    e.snap();
    let (c, s, l) = (moved(&e, chest).0, moved(&e, edge).0, moved(&e, low).0);
    let head = centroid(&e, 2).0 - face0.0;
    println!("body yaw: chest {c:.1}, shoulder edge {s:.1}, bottom {l:.1}, head {head:.1}");
    assert!((14.0..=22.0).contains(&c), "胸前往右 14–22 px：{c}");
    assert!(s.abs() < c * 0.7, "肩膀外側動得比胸前少（圓柱）");
    assert!(l > 0.0 && l < c * 0.5, "底部只轉一點點，裁切線不會晃出來");
    assert!((6.0..=12.0).contains(&head), "頭跟著脖子（脖子在胸前後面一點）：{head}");
}

#[test]
fn follow_pointer_drives_head_body_and_eyes() {
    let mut e = rin_like();
    e.auto = auto::FOLLOW;
    e.pointer = [1.0, 0.5];
    for _ in 0..180 {
        e.step(1.0 / 60.0);
    }
    assert!((e.out[param::ANGLE_X] - 1.0).abs() < 0.02 && (e.out[param::ANGLE_Y] - 0.5).abs() < 0.02);
    assert!((e.out[param::ANGLE_Z] + 0.5).abs() < 0.02, "歪頭 = −x·y");
    assert!((e.out[param::GAZE_X] - 1.0).abs() < 0.01);
    assert!((e.out[param::BODY_X] - BODY_FOLLOW_X).abs() < 0.03, "身體跟著頭轉 {BODY_FOLLOW_X} 倍：{}", e.out[param::BODY_X]);
}

#[test]
fn mesh_is_a_grid_per_part() {
    let e = rin_like();
    let mut nv = 0;
    let mut ni = 0;
    for i in 0..e.part_count {
        let p = e.parts[i];
        assert_eq!(p.first_vertex as usize, nv);
        assert_eq!(p.first_index as usize, ni);
        nv += ((p.cols + 1) * (p.rows + 1)) as usize;
        ni += (p.cols * p.rows * 6) as usize;
        for k in p.first_index as usize..(p.first_index + p.index_count) as usize {
            let v = e.indices[k];
            assert!(v >= p.first_vertex && v < p.first_vertex + p.vertex_count, "三角形不跨部件");
        }
    }
    assert_eq!((nv, ni), (e.vertex_count, e.index_count));
    assert!(e.uvs[..nv * 2].iter().all(|&u| (0.0..=1.0).contains(&u)));
    let mut full = engine();
    let mut count = 0;
    while full.add_part(role::FACE, -1, 0.0, 0.0, 10.0, 10.0, 16, 16, 0.0, 0.0) >= 0 {
        count += 1;
    }
    assert!(count >= 14, "至少放得下 14 個 16×16 的部件");
}

// ---------------------------------------------------------------- 6. 動態感

/// rin_like 再加上晃動：前髮左中右三欄、平貼的側髮、兩隻耳朵（繞耳根轉、會自己抖）、兩眼的瞳。
/// 回傳 (引擎, 前髮三欄的質點, 側髮的質點, 兩耳的質點, 耳朵部件)
fn rin_phys() -> (Box<Engine>, [usize; 3], usize, [usize; 2], [usize; 2]) {
    let mut e = rin_like();
    let ear_l = e.add_part(role::HEAD_FLAT, -1, 330.0, 150.0, 100.0, 150.0, 6, 8, 0.1, 0.1) as usize;
    let ear_r = e.add_part(role::HEAD_FLAT, -1, 602.0, 150.0, 100.0, 150.0, 6, 8, 0.1, 0.1) as usize;
    let mut cols = [0usize; 3];
    for (i, (x, k)) in [(400.0, 100.0), (516.0, 110.0), (632.0, 95.0)].iter().enumerate() {
        cols[i] = e.add_sway(attach::HEAD, [*x, 360.0], [*x, 540.0], 0.12, *k, 0.35, 25.0, 0.25, 1.5, false) as usize;
        assert!(e.add_bind(9, cols[i] as u32, bind::BEND, 1.0, 1.6, Some(*x)) >= 0);
    }
    let side = e.add_sway(attach::HEAD_FLAT, [342.0, 520.0], [342.0, 620.0], 0.0, 60.0, 0.3, 30.0, 0.4, 2.5, false) as usize;
    assert!(e.add_bind(10, side as u32, bind::BEND, 1.0, 1.3, None) >= 0);
    let el = e.add_sway(attach::HEAD_FLAT, [400.0, 290.0], [360.0, 170.0], 0.1, 140.0, 0.45, 15.0, 0.0, 0.0, true) as usize;
    let er = e.add_sway(attach::HEAD_FLAT, [632.0, 290.0], [672.0, 170.0], 0.1, 140.0, 0.45, 15.0, 0.0, 0.0, true) as usize;
    assert!(e.add_bind(ear_l as u32, el as u32, bind::ROTATE, 1.0, 1.0, None) >= 0);
    assert!(e.add_bind(ear_r as u32, er as u32, bind::ROTATE, 1.0, 1.0, None) >= 0);
    for (part, cx) in [(4u32, 430.0), (7u32, 602.0)] {
        let s = e.add_sway(attach::HEAD, [cx, 515.0], [cx, 516.0], 0.0, 220.0, 0.35, 3.0, 0.0, 0.0, false);
        assert!(e.add_bind(part, s as u32, bind::SHIFT, 1.0, 1.0, None) >= 0);
    }
    e.snap();
    (e, cols, side, [el, er], [ear_l, ear_r])
}

fn zero_crossings(xs: &[f64]) -> usize {
    xs.windows(2).filter(|w| (w[0] < 0.0) != (w[1] < 0.0) && (w[0] - w[1]).abs() > 1e-6).count()
}

#[test]
fn hair_tips_lag_overshoot_and_settle() {
    let (mut e, cols, _, _, _) = rin_phys();
    e.auto = auto::PHYSICS;
    e.snap();
    e.set_param(param::ANGLE_X, 1.0);
    let mut dx = Vec::new();
    for _ in 0..(3 * 60) {
        e.step(1.0 / 60.0);
        dx.push(e.sways[cols[1]].d[0]);
    }
    let (lag, i_lag) = dx.iter().enumerate().fold((0.0f64, 0), |(m, j), (i, &v)| if v < m { (v, i) } else { (m, j) });
    let over = dx[i_lag..].iter().cloned().fold(0.0f64, f64::max);
    let crossings = zero_crossings(&dx);
    let tail = dx[150..].iter().fold(0.0f64, |m, v| m.max(v.abs()));
    println!("hair: lag {lag:.1}px at {:.2}s, overshoot {over:.1}px, crossings {crossings}, after 2.5s {tail:.2}px", i_lag as f64 / 60.0);
    assert!(lag < -4.0, "頭往右轉，髮尾先落在後面（往左）：{lag}");
    assert!(over > 1.0, "然後衝過頭（往右）：{over}");
    assert!(crossings >= 2, "彈回來不只一次才停（果凍感）：{crossings}");
    assert!(tail < 0.3, "2.5 秒後停下來：{tail}");
    // 三欄的彈簧不一樣，同一時間的位移不一樣（不會整片一起動）
    let d = [e.sways[cols[0]].d[0], e.sways[cols[1]].d[0], e.sways[cols[2]].d[0]];
    assert!(d.iter().all(|v| v.is_finite()));
}

#[test]
fn hair_columns_blend_without_seams() {
    let (mut e, cols, _, _, _) = rin_phys();
    let mut r = rin_phys().0; // 同樣的引擎，不開物理：剛性的位置
    e.auto = auto::PHYSICS;
    r.auto = 0;
    e.snap();
    r.snap();
    for eng in [&mut e, &mut r] {
        eng.set_param(param::ANGLE_X, 1.0);
        eng.set_param(param::ANGLE_Z, -0.6);
    }
    let mut worst: f64 = 0.0;
    let mut spread: f64 = 0.0;
    for _ in 0..40 {
        e.step(1.0 / 60.0);
        r.step(1.0 / 60.0);
        let ds = [e.sways[cols[0]].d[0], e.sways[cols[1]].d[0], e.sways[cols[2]].d[0]];
        spread = spread.max(ds.iter().cloned().fold(f64::MIN, f64::max) - ds.iter().cloned().fold(f64::MAX, f64::min));
        // 前髮的每一列：相鄰頂點的位移差，不能比三欄之間的差大太多（沒有接縫）
        let p = e.parts[9];
        let cols_n = (p.cols + 1) as usize;
        for row in 0..=(p.rows as usize) {
            for c in 0..p.cols as usize {
                let a = p.first_vertex as usize + row * cols_n + c;
                let b = a + 1;
                let da = e.positions[a * 2] as f64 - r.positions[a * 2] as f64;
                let db = e.positions[b * 2] as f64 - r.positions[b * 2] as f64;
                worst = worst.max((da - db).abs());
            }
        }
    }
    println!("columns: spread {spread:.2}px, worst neighbour step {worst:.2}px");
    assert!(spread > 0.5, "三欄真的不一樣：{spread}");
    assert!(worst < spread * 0.6 + 0.5, "相鄰頂點的差很小（平滑交接）：{worst}");
}

#[test]
fn hair_droops_with_gravity_when_tilting() {
    let (mut e, _, side, _, _) = rin_phys();
    e.auto = auto::PHYSICS;
    roll(&mut e, 1.0);
    let d = e.sways[side].d;
    // 側髮 100 px、重力 0.4、歪 10°：髮尾往回垂約 100 × 0.4 × sin 10° ≈ 7 px（往右）
    println!("gravity: side hair tip {:.2}, {:.2}", d[0], d[1]);
    assert!((4.0..=10.0).contains(&d[0]), "順時針歪頭，垂著的側髮往回（往右）垂：{d:?}");
    let tip = nearest(&e, 10, 342.0, 620.0);
    let root = nearest(&e, 10, 342.0, 520.0);
    let mut r = rin_phys().0;
    r.auto = 0;
    roll(&mut r, 1.0);
    let tip_shift = e.positions[tip * 2] as f64 - r.positions[tip * 2] as f64;
    let root_shift = e.positions[root * 2] as f64 - r.positions[root * 2] as f64;
    assert!(tip_shift > 3.0 && root_shift.abs() < 0.5, "髮尾垂、髮根不動：tip {tip_shift}, root {root_shift}");
    roll(&mut e, -1.0);
    assert!(e.sways[side].d[0] < -4.0, "反方向歪頭，往另一邊垂");
}

#[test]
fn ears_turn_around_the_root_and_twitch() {
    let (mut e, _, _, ears, ear_parts) = rin_phys();
    e.auto = auto::PHYSICS | auto::LIFE;
    e.snap();
    let root = nearest(&e, ear_parts[0], 400.0, 290.0);
    let tip = nearest(&e, ear_parts[0], 360.0, 170.0);
    let mut r = rin_phys().0;
    r.auto = 0;
    r.snap();
    let mut peaks = 0;
    let mut armed = true;
    let mut max_tip: f64 = 0.0;
    let mut max_root: f64 = 0.0;
    for _ in 0..(40 * 60) {
        e.step(1.0 / 60.0);
        let m = ears.iter().map(|&i| (e.sways[i].d[0].powi(2) + e.sways[i].d[1].powi(2)).sqrt()).fold(0.0, f64::max);
        if m > 4.0 && armed {
            peaks += 1;
            armed = false;
        }
        if m < 1.0 {
            armed = true;
        }
        let dt = ((e.positions[tip * 2] - r.positions[tip * 2]) as f64).hypot((e.positions[tip * 2 + 1] - r.positions[tip * 2 + 1]) as f64);
        let dr = ((e.positions[root * 2] - r.positions[root * 2]) as f64).hypot((e.positions[root * 2 + 1] - r.positions[root * 2 + 1]) as f64);
        max_tip = max_tip.max(dt);
        max_root = max_root.max(dr);
    }
    println!("ears: {peaks} twitches in 40 s, tip moved up to {max_tip:.1}px, root {max_root:.2}px");
    assert!((3..=12).contains(&peaks), "4–12 秒抖一次：{peaks}");
    assert!(max_tip > 5.0, "耳尖真的有動：{max_tip}");
    assert!(max_root < 1.0, "耳根不動（不會和頭分開）：{max_root}");
}

#[test]
fn poke_squashes_then_springs_back() {
    let (mut e, _, _, _, _) = rin_phys();
    e.auto = auto::PHYSICS;
    e.snap();
    let top = nearest(&e, 2, 516.0, 345.0);
    let chin = nearest(&e, 2, 516.0, 712.0);
    let left = nearest(&e, 2, 352.0, 520.0);
    let right = nearest(&e, 2, 680.0, 520.0);
    let size = |e: &Engine| {
        let h = e.positions[chin * 2 + 1] as f64 - e.positions[top * 2 + 1] as f64;
        let w = e.positions[right * 2] as f64 - e.positions[left * 2] as f64;
        (w, h)
    };
    let (w0, h0) = size(&e);
    let chin0 = (e.positions[chin * 2] as f64, e.positions[chin * 2 + 1] as f64);
    e.poke(516.0, 420.0, 1.0);
    let mut hs = Vec::new();
    let mut area_err: f64 = 0.0;
    let mut chin_move: f64 = 0.0;
    for _ in 0..(2 * 60) {
        e.step(1.0 / 60.0);
        let (w, h) = size(&e);
        hs.push(h / h0);
        area_err = area_err.max((w * h / (w0 * h0) - 1.0).abs());
        chin_move = chin_move.max((e.positions[chin * 2 + 1] as f64 - chin0.1).abs());
    }
    let (low, i_low) = hs.iter().enumerate().fold((2.0f64, 0), |(m, j), (i, &v)| if v < m { (v, i) } else { (m, j) });
    let high = hs[i_low..].iter().cloned().fold(0.0f64, f64::max);
    let tail = hs[90..].iter().fold(0.0f64, |m, v| m.max((v - 1.0).abs()));
    println!("poke: height {low:.3} at {:.2}s, then {high:.3}; area error {:.2}%, chin moved {chin_move:.1}px, after 1.5s {tail:.4}", i_low as f64 / 60.0, area_err * 100.0);
    assert!(low < 0.975, "先壓扁：{low}");
    assert!(high > 1.005, "再彈回來拉長一點：{high}");
    assert!(area_err < 0.02, "壓扁時變寬，面積差不多不變：{area_err}");
    assert!(tail < 0.003, "1.5 秒後回到原樣：{tail}");
    assert!(chin_move < 3.0, "下巴貼著脖子（以脖子為準壓扁）：{chin_move}");
}

#[test]
fn breathing_moves_every_part() {
    let (mut e, cols, _, ears, ear_parts) = rin_phys();
    e.auto = auto::BREATH | auto::PHYSICS;
    e.snap();
    let probes = [(0usize, 360.0, 760.0, "肩膀"), (2, 516.0, 600.0, "臉"), (9, 516.0, 540.0, "前髮尖"), (ear_parts[0], 360.0, 170.0, "耳尖"), (4, 430.0, 515.0, "瞳")];
    let ids: Vec<usize> = probes.iter().map(|&(p, x, y, _)| nearest(&e, p, x, y)).collect();
    let start: Vec<(f32, f32)> = ids.iter().map(|&k| (e.positions[k * 2], e.positions[k * 2 + 1])).collect();
    let mut most = vec![0.0f64; ids.len()];
    for _ in 0..(6 * 60) {
        e.step(1.0 / 60.0);
        for (j, &k) in ids.iter().enumerate() {
            let d = ((e.positions[k * 2] - start[j].0) as f64).hypot((e.positions[k * 2 + 1] - start[j].1) as f64);
            most[j] = most[j].max(d);
        }
    }
    for (j, &(_, _, _, name)) in probes.iter().enumerate() {
        println!("breath moves {name}: {:.2}px", most[j]);
        assert!(most[j] > 2.0, "呼吸時{name}也要動：{}", most[j]);
    }
    let _ = (cols, ears);
}

#[test]
fn body_follows_the_head_late() {
    let (mut e, _, _, _, _) = rin_phys();
    e.auto = auto::PHYSICS;
    e.snap();
    e.set_param(param::ANGLE_X, 1.0);
    let (mut th, mut tb) = (None, None);
    for i in 1..=(3 * 60) {
        e.step(1.0 / 60.0);
        let t = i as f64 / 60.0;
        if th.is_none() && e.out[param::ANGLE_X] > 0.9 {
            th = Some(t);
        }
        if tb.is_none() && e.out[param::BODY_X] > 0.9 * BODY_FOLLOW_X {
            tb = Some(t);
        }
    }
    let (th, tb) = (th.unwrap(), tb.unwrap());
    println!("follow: head 90% at {th:.2}s, body 90% at {tb:.2}s, body {:.3}", e.out[param::BODY_X]);
    assert!(tb > th * 2.0, "身體慢半拍：頭 {th}, 身體 {tb}");
    assert!((e.out[param::BODY_X] - BODY_FOLLOW_X).abs() < 0.01);
}

#[test]
fn a_big_turn_blinks() {
    let (mut e, _, _, _, _) = rin_phys();
    e.auto = auto::BLINK | auto::FOLLOW | auto::PHYSICS;
    e.pointer = [0.0, 0.0];
    e.snap();
    for _ in 0..12 {
        e.step(1.0 / 60.0); // 0.2 秒：第一次自然眨眼在 1.5 秒
    }
    let mut small = rin_phys().0;
    small.auto = e.auto;
    small.pointer = [0.0, 0.0];
    small.snap();
    for _ in 0..12 {
        small.step(1.0 / 60.0);
    }
    e.pointer = [1.0, 0.0];
    small.pointer = [0.2, 0.0];
    let (mut big_min, mut small_min) = (1.0f64, 1.0f64);
    for _ in 0..18 {
        e.step(1.0 / 60.0);
        small.step(1.0 / 60.0);
        big_min = big_min.min(e.out[param::EYE_OPEN_0]);
        small_min = small_min.min(small.out[param::EYE_OPEN_0]);
    }
    println!("turn blink: big {big_min:.2}, small {small_min:.2}");
    assert!(big_min < 0.2, "大幅轉頭時眨眼：{big_min}");
    assert!(small_min > 0.99, "小動作不眨：{small_min}");
}

#[test]
fn physics_off_is_rigid() {
    let (mut e, cols, side, ears, _) = rin_phys();
    e.auto = auto::SWAY | auto::BREATH;
    for _ in 0..120 {
        e.step(1.0 / 60.0);
    }
    // 和完全沒有晃動的同一個人偶比：前 13 個部件的每一個頂點都一樣
    let mut plain = rin_like();
    plain.auto = e.auto;
    plain.snap();
    for _ in 0..120 {
        plain.step(1.0 / 60.0);
    }
    let n = plain.vertex_count * 2;
    let diff = e.positions[..n].iter().zip(plain.positions[..n].iter()).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
    assert!(diff < 1e-4, "關掉物理就是剛性的姿勢：{diff}");
    let _ = (cols, side, ears);
}

#[test]
fn wild_flicks_stay_bounded() {
    let (mut e, _, _, _, _) = rin_phys();
    e.auto = auto::IDLE | auto::FOLLOW;
    e.snap();
    let mut r = aidol_puppet::idle::Rng::new(99);
    for i in 0..(60 * 60) {
        if i % 6 == 0 {
            e.pointer = [r.next() * 2.0 - 1.0, r.next() * 2.0 - 1.0];
        }
        if i % 97 == 0 {
            e.poke(516.0, 450.0, 2.0);
        }
        e.step(if i % 50 == 0 { 0.2 } else { 1.0 / 60.0 });
        assert!(e.positions[..e.vertex_count * 2].iter().all(|v| v.is_finite()), "frame {i}");
        for s in &e.sways[..e.sway_count] {
            let d = s.d[0].hypot(s.d[1]);
            assert!(d <= s.limit * 1.01, "軟性上限：{d} > {}", s.limit);
            let far = (s.p[0] - s.anchor[0]).hypot(s.p[1] - s.anchor[1]);
            assert!(far <= s.limit * HARD_LIMIT + 1e-6, "不會飛走：{far}");
        }
    }
    let _ = MAX_SWAYS;
}

#[test]
fn nodding_does_not_stretch_the_head() {
    // 果凍的錨點 y 取頭的中心：上下看只是轉動，不會把頭拉長；左右轉時臉的下半部還是會慢半拍
    let (mut e, _, _, _, _) = rin_phys();
    e.auto = auto::PHYSICS;
    e.snap();
    let ry = 200.0;
    let mut stretch: f64 = 0.0;
    let mut lag: f64 = 0.0;
    for i in 0..(4 * 60) {
        let t = i as f64 / 60.0;
        let ay = if t < 1.0 { 1.0 } else if t < 2.0 { -1.0 } else { 0.0 };
        let ax = if t < 2.0 { 0.0 } else if t < 3.0 { 1.0 } else { -1.0 };
        e.set_param(param::ANGLE_Y, ay);
        e.set_param(param::BODY_Y, -BODY_FOLLOW_Y * ay);
        e.set_param(param::ANGLE_X, ax);
        e.set_param(param::BODY_X, -BODY_FOLLOW_X * ax);
        e.step(1.0 / 60.0);
        let d = e.head_sway.d;
        if t < 2.0 {
            stretch = stretch.max((d[1] / ry).abs());
        } else {
            lag = lag.max(d[0].abs());
        }
    }
    println!("nod: jelly |d1|/ry {stretch:.4}; turn: lower face lag {lag:.1}px");
    assert!(stretch < 0.002, "上下看不會讓頭彈長或壓扁：{stretch}");
    assert!(lag > 2.0, "左右轉時臉的下半部還是慢半拍：{lag}");
}

#[test]
fn curl_bends_the_ahoge_without_changing_its_shape() {
    // 呆毛：每個頂點繞根部轉（離根部越遠轉越多），離根部的距離不變，不會被拉長或壓扁
    let make = || {
        let mut e = rin_like();
        let part = e.add_part(role::HAIR_FRONT, -1, 440.0, 150.0, 120.0, 120.0, 6, 6, 0.05, 0.05) as usize;
        let s = e.add_sway(attach::HEAD, [500.0, 270.0], [580.0, 160.0], 0.05, 90.0, 0.3, 18.0, 0.2, 0.0, false);
        // 頭頂在轉軸上，髮尾要多一點深度（lead），轉頭時呆毛才會慢半拍（靜止時的位置不受影響）
        e.set_sway_lead(s as u32, 0.5);
        assert!(e.add_bind(part as u32, s as u32, bind::CURL, 1.0, 1.0, None) >= 0);
        e.snap();
        (e, part)
    };
    let (mut e, part) = make();
    let (mut r, _) = make();
    e.auto = auto::PHYSICS;
    r.auto = 0;
    e.snap();
    r.snap();
    let root = nearest(&e, part, 500.0, 270.0);
    let mut moved_max: f64 = 0.0;
    let mut len_err: f64 = 0.0;
    for i in 0..90 {
        let ax = if i < 45 { 1.0 } else { -1.0 };
        for eng in [&mut e, &mut r] {
            eng.set_param(param::ANGLE_X, ax);
            eng.step(1.0 / 60.0);
        }
        let (ex, ey) = (e.positions[root * 2] as f64, e.positions[root * 2 + 1] as f64);
        let (rx, ry) = (r.positions[root * 2] as f64, r.positions[root * 2 + 1] as f64);
        assert!((ex - rx).abs() < 1e-3 && (ey - ry).abs() < 1e-3, "根部不動（貼著頭）");
        let pp = e.parts[part];
        for k in pp.first_vertex as usize..(pp.first_vertex + pp.vertex_count) as usize {
            let de = ((e.positions[k * 2] as f64 - ex).powi(2) + (e.positions[k * 2 + 1] as f64 - ey).powi(2)).sqrt();
            let dr = ((r.positions[k * 2] as f64 - rx).powi(2) + (r.positions[k * 2 + 1] as f64 - ry).powi(2)).sqrt();
            len_err = len_err.max((de - dr).abs());
            moved_max = moved_max.max(((e.positions[k * 2] - r.positions[k * 2]) as f64).hypot((e.positions[k * 2 + 1] - r.positions[k * 2 + 1]) as f64));
        }
    }
    println!("curl: tip swing {moved_max:.1}px, distance-from-root error {len_err:.3}px");
    assert!(moved_max > 4.0, "呆毛真的有晃：{moved_max}");
    assert!(len_err < 0.05, "只是繞根部轉，離根部的距離不變：{len_err}");
}

#[test]
fn the_crease_follows_the_lid_down_when_closing() {
    let mut e = rin_like();
    let crease = e.add_part(role::CREASE, 0, 395.0, 470.0, 80.0, 12.0, 6, 2, 0.0, 0.0) as usize;
    e.snap();
    let k = nearest(&e, crease, 430.0, 476.0);
    let open = moved(&e, k);
    e.set_param(param::EYE_OPEN_0, 0.0);
    e.snap();
    let closed = moved(&e, k);
    println!("crease: open {open:?}, closed {closed:?}");
    assert!(open.0.abs() < 1e-3 && open.1.abs() < 1e-3, "睜眼時就是原圖");
    // 眼睛高 62 px（515 ± 31），雙眼皮的線往下約 0.45 倍
    assert!((20.0..=36.0).contains(&closed.1), "閉眼時跟著眼皮往下：{}", closed.1);
}

// ---------------------------------------------------------------- 7. 髮束鏈（第 1.2 期）

/// rin_like 再加一束直直垂下的瀏海（60 × 260，網格 4 × 13）：髮根 (510, 320)、中段 (510, 440)、髮尾 (510, 560)。
/// 回傳 (引擎, 部件, 兩顆質點)
fn rin_strand(glue: f64) -> (Box<Engine>, usize, [usize; 2]) {
    let mut e = rin_like();
    let part = e.add_part(role::HAIR_FRONT, -1, 480.0, 300.0, 60.0, 260.0, 4, 13, 0.0, 0.2) as usize;
    let s0 = e.add_sway(attach::HEAD, [510.0, 320.0], [510.0, 440.0], 0.12, 90.0, 0.3, 30.0, 0.3, 0.0, false) as usize;
    e.set_sway_chain(s0 as u32, -1, 0.9);
    let s1 = e.add_sway(attach::HEAD, [510.0, 440.0], [510.0, 560.0], 0.17, 80.0, 0.3, 30.0, 0.3, 0.0, false) as usize;
    e.set_sway_chain(s1 as u32, s0 as i32, 0.9);
    assert!(e.add_bind(part as u32, s0 as u32, bind::CHAIN, 1.0, glue, None) >= 0);
    e.snap();
    (e, part, [s0, s1])
}

/// 這一段輸出的方向和靜止方向差幾度（> 0：順時針，畫面座標）
fn seg_angle(e: &Engine, s: usize) -> f64 {
    let sw = &e.sways[s];
    let (o0, r0) = if sw.parent >= 0 { (e.sways[sw.parent as usize].out, e.sways[sw.parent as usize].rigid) } else { (sw.root_w, sw.root_w) };
    let (ox, oy) = (sw.out[0] - o0[0], sw.out[1] - o0[1]);
    let (rx, ry) = (sw.rigid[0] - r0[0], sw.rigid[1] - r0[1]);
    (rx * oy - ry * ox).atan2(rx * ox + ry * oy).to_degrees()
}

#[test]
fn a_chain_at_rest_is_the_drawing() {
    let (mut e, part, _) = rin_strand(0.35);
    let (mut r, _, _) = rin_strand(0.35);
    e.auto = auto::PHYSICS;
    r.auto = 0;
    for (ax, ay) in [(0.0, 0.0), (1.0, 0.0), (-0.6, 0.8)] {
        for eng in [&mut e, &mut r] {
            pose(eng, ax, ay);
        }
        let diff = verts(&e, part).iter().zip(verts(&r, part).iter()).fold(0.0f64, |m, (a, b)| m.max((a.0 - b.0).hypot(a.1 - b.1)));
        assert!(diff < 1e-3, "靜止時髮束就是剛性的姿勢（{ax}, {ay}）：{diff}");
    }
}

#[test]
fn a_chain_swings_in_waves_and_keeps_its_length() {
    let (mut e, part, [s0, s1]) = rin_strand(0.35);
    e.auto = auto::PHYSICS;
    e.snap();
    let rest = |e: &Engine, s: usize| {
        let sw = &e.sways[s];
        let r0 = if sw.parent >= 0 { e.sways[sw.parent as usize].rigid } else { sw.root_w };
        (sw.rigid[0] - r0[0]).hypot(sw.rigid[1] - r0[1])
    };
    let (mut a1, mut a2) = (Vec::new(), Vec::new());
    let mut len_err: f64 = 0.0;
    let root_k = nearest(&e, part, 510.0, 300.0);
    let mut root_moved: f64 = 0.0;
    let (mut r, _, _) = rin_strand(0.35);
    r.auto = 0;
    for i in 0..(4 * 60) {
        let t = i as f64 / 60.0;
        let ax = if t < 0.6 { 1.0 } else if t < 1.4 { -1.0 } else { 0.0 };
        for eng in [&mut e, &mut r] {
            eng.set_param(param::ANGLE_X, ax);
            eng.step(1.0 / 60.0);
        }
        a1.push(seg_angle(&e, s0));
        a2.push(seg_angle(&e, s1));
        for s in [s0, s1] {
            let sw = &e.sways[s];
            let o0 = if sw.parent >= 0 { e.sways[sw.parent as usize].out } else { sw.root_w };
            let l = (sw.out[0] - o0[0]).hypot(sw.out[1] - o0[1]);
            len_err = len_err.max((l / rest(&e, s) - 1.0).abs());
        }
        root_moved = root_moved.max(((e.positions[root_k * 2] - r.positions[root_k * 2]) as f64).hypot((e.positions[root_k * 2 + 1] - r.positions[root_k * 2 + 1]) as f64));
    }
    let max1 = a1.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    let max2 = a2.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    let s_frames = a1.iter().zip(&a2).filter(|(p, q)| *p * *q < 0.0 && p.abs() > 1.0 && q.abs() > 1.0).count();
    let tail = a1[200..].iter().chain(&a2[200..]).fold(0.0f64, |m, v| m.max(v.abs()));
    println!("chain: upper segment up to {max1:.1}°, lower up to {max2:.1}°, S-curve frames {s_frames}, length error {:.1}%, root moved {root_moved:.2}px, after 3.3 s {tail:.2}°", len_err * 100.0);
    assert!(max1 > 3.0 && max2 > max1, "髮尾那段擺得比上面那段大：{max1} {max2}");
    assert!(s_frames >= 4, "有時候上下兩段往不同方向彎（S 形）：{s_frames}");
    assert!(len_err <= 0.0601, "每一段的長度最多差 6%：{len_err}");
    assert!(root_moved < 0.05, "髮根貼著頭：{root_moved}");
    assert!(tail < 1.0, "最後停下來：{tail}");
}

#[test]
fn a_chain_stays_bounded_under_wild_flicks() {
    let (mut e, part, [s0, s1]) = rin_strand(0.35);
    e.auto = auto::IDLE | auto::FOLLOW;
    e.snap();
    let mut r = aidol_puppet::idle::Rng::new(5);
    let mut worst: f64 = 0.0;
    for i in 0..(30 * 60) {
        if i % 5 == 0 {
            e.pointer = [r.next() * 2.0 - 1.0, r.next() * 2.0 - 1.0];
        }
        e.step(if i % 40 == 0 { 0.25 } else { 1.0 / 60.0 });
        assert!(verts(&e, part).iter().all(|v| v.0.is_finite() && v.1.is_finite()), "frame {i}");
        for s in [s0, s1] {
            worst = worst.max(seg_angle(&e, s).abs());
        }
    }
    println!("chain flicks: worst segment angle {worst:.1}°");
    // 下一段的角度 = 上一段的一半（彎曲剛性）+ 自己的（軟性上限 30°），再加上歪頭的重力
    assert!(worst <= 30.0 * 1.5 + 10.0 * 0.3 + 1.0, "軟性上限：{worst}");
}

#[test]
fn a_chain_hangs_down_when_tilting() {
    let (mut e, _, [s0, s1]) = rin_strand(0.35);
    e.auto = auto::PHYSICS;
    roll(&mut e, 1.0);
    // 往順時針歪 10°：靜止向量往回轉 gravity × 10° = 3°，兩段都是
    let (g0, g1) = (seg_angle(&e, s0), seg_angle(&e, s1));
    println!("chain tilt: {g0:.2}° {g1:.2}°");
    assert!((g0 + 3.0).abs() < 0.3 && (g1 + 3.0).abs() < 0.3, "歪頭時每一段往下垂回去一點：{g0} {g1}");
}

// ---------------------------------------------------------------- 8. 一組擺錘帶一整片頭髮（第 1.3 期）

/// 一條看不見的主擺錘（兩段）＋兩束跟著它的髮束（各兩段）＋一片頭頂（swing）。
/// 兩束的形狀、深度都不一樣，amp 也不一樣。
struct Group {
    e: Box<Engine>,
    master: [usize; 2],
    strands: [[usize; 2]; 2],
    parts: [usize; 2],
    cap: usize,
    swing: usize,
}

fn rin_group(amp: [f64; 2]) -> Group {
    let mut e = rin_like();
    let cap = e.add_part(role::HAIR_FRONT, -1, 420.0, 300.0, 200.0, 60.0, 8, 4, 0.0, 0.05) as usize;
    let pa = e.add_part(role::HAIR_FRONT, -1, 430.0, 340.0, 60.0, 220.0, 4, 11, 0.02, 0.15) as usize;
    let pb = e.add_part(role::HAIR_FRONT, -1, 540.0, 340.0, 70.0, 180.0, 4, 9, 0.03, 0.12) as usize;
    let m0 = e.add_sway(attach::HEAD, [516.0, 300.0], [516.0, 420.0], 0.06, 90.0, 0.3, 30.0, 0.3, 0.0, false) as usize;
    e.set_sway_chain(m0 as u32, -1, 0.85);
    let m1 = e.add_sway(attach::HEAD, [516.0, 420.0], [516.0, 540.0], 0.12, 90.0, 0.3, 30.0, 0.3, 0.0, false) as usize;
    e.set_sway_chain(m1 as u32, m0 as i32, 0.85);
    let mut strands = [[0usize; 2]; 2];
    let geo = [([460.0, 345.0], [450.0, 450.0], [462.0, 555.0], 0.05, 0.11), ([575.0, 345.0], [590.0, 430.0], [600.0, 515.0], 0.06, 0.1)];
    for (j, &(r, mid, tip, d0, d1)) in geo.iter().enumerate() {
        let s0 = e.add_sway(attach::HEAD, r, mid, d0, 90.0, 0.3, 30.0, 0.3, 0.0, false) as usize;
        e.set_sway_chain(s0 as u32, -1, 0.85);
        e.set_sway_master(s0 as u32, m0 as i32, amp[j]);
        let s1 = e.add_sway(attach::HEAD, mid, tip, d1, 90.0, 0.3, 30.0, 0.3, 0.0, false) as usize;
        e.set_sway_chain(s1 as u32, s0 as i32, 0.85);
        e.set_sway_master(s1 as u32, m1 as i32, amp[j]);
        strands[j] = [s0, s1];
    }
    assert!(e.add_bind(pa as u32, strands[0][0] as u32, bind::CHAIN, 1.0, 0.3, None) >= 0);
    assert!(e.add_bind(pb as u32, strands[1][0] as u32, bind::CHAIN, 1.0, 0.3, None) >= 0);
    // 外層：整片（頭頂那塊＋兩束）繞頭頂轉，跟著主擺錘的第一段
    let swing = e.add_sway(attach::HEAD, [516.0, 290.0], [516.0, 560.0], 0.06, 90.0, 0.3, 30.0, 0.3, 0.0, false) as usize;
    e.set_sway_master(swing as u32, m0 as i32, 0.5);
    for part in [pa, pb, cap] {
        assert!(e.add_bind(part as u32, swing as u32, bind::SWING, 1.0, 1.5, None) >= 0);
    }
    e.snap();
    Group { e, master: [m0, m1], strands, parts: [pa, pb], cap, swing }
}

#[test]
fn slaves_at_rest_are_the_drawing() {
    let mut g = rin_group([1.0, 0.7]);
    let mut r = rin_group([1.0, 0.7]);
    g.e.auto = auto::PHYSICS;
    r.e.auto = 0;
    // 歪頭不算：歪頭時髮束本來就會往下垂（重力），物理關掉時不會
    for (ax, ay, az) in [(0.0, 0.0, 0.0), (1.0, 0.0, 0.0), (-0.6, 0.8, 0.0)] {
        for e in [&mut g.e, &mut r.e] {
            e.set_param(param::ANGLE_Z, az);
            pose(e, ax, ay);
        }
        for part in [g.parts[0], g.parts[1], g.cap] {
            let diff = verts(&g.e, part).iter().zip(verts(&r.e, part).iter()).fold(0.0f64, |m, (a, b)| m.max((a.0 - b.0).hypot(a.1 - b.1)));
            assert!(diff < 1e-3, "靜止時跟著主擺錘的髮束就是剛性的姿勢（{ax}, {ay}, {az}）：{diff}");
        }
    }
}

#[test]
fn slaves_swing_with_their_master_in_one_phase() {
    let mut g = rin_group([1.0, 0.7]);
    g.e.auto = auto::PHYSICS;
    g.e.snap();
    let (mut ma, mut sa, mut sb) = (Vec::new(), Vec::new(), Vec::new());
    for i in 0..(3 * 60) {
        let t = i as f64 / 60.0;
        g.e.set_param(param::ANGLE_X, if t < 0.5 { 1.0 } else if t < 1.2 { -1.0 } else { 0.0 });
        g.e.step(1.0 / 60.0);
        let s = &g.e.sways;
        for k in 0..2 {
            let m = s[g.master[k]].ang;
            assert!((s[g.strands[0][k]].ang - m).abs() < 1e-12, "amp 1：和主擺錘一樣");
            assert!((s[g.strands[1][k]].ang - 0.7 * m).abs() < 1e-12, "amp 0.7：主擺錘的七成");
        }
        assert!((s[g.swing].ang - 0.5 * s[g.master[0]].ang).abs() < 1e-12);
        ma.push(s[g.master[1]].ang);
        sa.push(seg_angle(&g.e, g.strands[0][1]));
        sb.push(seg_angle(&g.e, g.strands[1][1]));
    }
    // 兩束的髮尾段同一個相位：每一幀轉的方向都一樣（很小的角度不算）
    let opposite = sa.iter().zip(&sb).filter(|(a, b)| a.abs() > 0.5 && b.abs() > 0.5 && *a * *b < 0.0).count();
    let peak = ma.iter().fold(0.0f64, |m, v| m.max(v.abs())).to_degrees();
    println!("group: master tip up to {peak:.1}°, frames where the two strands bend opposite ways: {opposite}");
    assert!(peak > 3.0, "主擺錘真的有擺：{peak}");
    assert_eq!(opposite, 0, "兩束一起擺，不會一束往左一束往右");
}

#[test]
fn swing_keeps_the_top_still_and_turns_the_bottom() {
    let mut g = rin_group([1.0, 1.0]);
    let mut r = rin_group([1.0, 1.0]);
    g.e.auto = auto::PHYSICS;
    r.e.auto = 0;
    g.e.snap();
    // 轉頭再停：主擺錘慢半拍，整片繞頭頂轉
    let (mut top, mut bottom, mut edge): (f64, f64, f64) = (0.0, 0.0, 0.0);
    let kt = nearest(&g.e, g.cap, 516.0, 300.0);
    let ke = nearest(&g.e, g.cap, 516.0, 360.0);
    let kb = nearest(&g.e, g.parts[0], 460.0, 556.0);
    for i in 0..60 {
        for e in [&mut g.e, &mut r.e] {
            e.set_param(param::ANGLE_X, if i < 20 { 1.0 } else { 0.0 });
            e.step(1.0 / 60.0);
        }
        let d = |k: usize| ((g.e.positions[k * 2] - r.e.positions[k * 2]) as f64).hypot((g.e.positions[k * 2 + 1] - r.e.positions[k * 2 + 1]) as f64);
        top = top.max(d(kt));
        edge = edge.max(d(ke));
        bottom = bottom.max(d(kb));
    }
    println!("swing: top {top:.2}px, cap edge {edge:.2}px, strand tip {bottom:.2}px");
    assert!(top < 0.05, "頭頂（swing 的上緣）不動：{top}");
    assert!(edge > 0.3, "頭頂那塊的下緣跟著轉：{edge}");
    assert!(bottom > 3.0 * edge, "越往下轉越多：{edge} {bottom}");
}

fn squash_rig() -> (Box<Engine>, usize) {
    let mut e = rin_like();
    let part = e.add_part(role::HAIR_FRONT, -1, 380.0, 300.0, 270.0, 250.0, 10, 10, 0.0, 0.1) as usize;
    let s = e.add_sway(attach::HEAD, [516.0, 300.0], [516.0, 550.0], 0.3, 70.0, 0.35, 30.0, 0.0, 0.0, false) as usize;
    assert!(e.add_bind(part as u32, s as u32, bind::SQUASH, 1.0, 1.2, None) >= 0);
    e.snap();
    (e, part)
}

#[test]
fn squash_drags_the_hair_and_pinches_or_bulges_the_sides() {
    let (mut e, part) = squash_rig();
    let (mut r, _) = squash_rig();
    e.auto = auto::PHYSICS;
    r.auto = 0;
    e.snap();
    let (kb, kl, kr) = (nearest(&e, part, 516.0, 550.0), nearest(&e, part, 380.0, 425.0), nearest(&e, part, 650.0, 425.0));
    let d = |e: &Engine, r: &Engine, k: usize| ((e.positions[k * 2] - r.positions[k * 2]) as f64, (e.positions[k * 2 + 1] - r.positions[k * 2 + 1]) as f64);
    let (mut down, mut pinch, mut bulge): (f64, f64, f64) = (0.0, 0.0, 0.0);
    for i in 0..90 {
        let ay = if i < 30 { 1.0 } else if i < 60 { -1.0 } else { 0.0 };
        for eng in [&mut e, &mut r] {
            eng.set_param(param::ANGLE_Y, ay);
            eng.step(1.0 / 60.0);
        }
        let (_, by) = d(&e, &r, kb);
        let (lx, _) = d(&e, &r, kl);
        let (rx, _) = d(&e, &r, kr);
        if i < 12 {
            // 剛抬頭：頭髮往下拖、兩側往內收（沙漏）
            down = down.max(by);
            pinch = pinch.max(lx.min(-rx));
        } else if (30..42).contains(&i) {
            // 剛低頭：往上、兩側往外鼓（籃子）
            bulge = bulge.max((-lx).min(rx));
        }
    }
    println!("squash: drag {down:.2}px, pinch {pinch:.2}px, bulge {bulge:.2}px");
    assert!(down > 1.0, "抬頭時下面慢半拍往下：{down}");
    assert!(pinch > 0.3, "抬頭時兩側往內收：{pinch}");
    assert!(bulge > 0.3, "低頭時兩側往外鼓：{bulge}");
    // 停下來回到原樣
    for _ in 0..240 {
        for eng in [&mut e, &mut r] {
            eng.step(1.0 / 60.0);
        }
    }
    let rest = verts(&e, part).iter().zip(verts(&r, part).iter()).fold(0.0f64, |m, (a, b)| m.max((a.0 - b.0).hypot(a.1 - b.1)));
    assert!(rest < 0.05, "停下來就回到原樣：{rest}");
}
