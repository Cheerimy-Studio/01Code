//! 原生小图标 — 全部矢量绘制,无字体/图片依赖
#![allow(dead_code)]

use eframe::egui::{Color32, Painter, Pos2, Rect, Rounding, Shape, Stroke, Vec2};

/// 所有图标统一的垂直微调（逻辑像素）。
///
/// 保持 0：每个图标函数自身已把「墨迹重心」校准到传入点，
/// 需要微调时改这里一处即可，不要在各调用点手工加偏移。
const ICON_DY: f32 = 0.0;

/// 各图标自身的「墨迹 bbox 中心 − 绘制基准」修正量（单位：s）。
///
/// 约定：`pub fn icon(p, c, s, color)` 画完后，墨迹包围盒的垂直中心必须落在 c 上。
/// 圆形/对称图形天然满足，不需要修正；只有形状本身上下不对称的（搜索手柄、刷新箭头、
/// 铅笔斜身、盾牌上宽下尖、警告三角底边重）才在这里补一个量化值，
/// 这样所有调用点只传几何中心，永不出现「这个图标高一点」。
fn ink_fix(name: &str) -> f32 {
    match name {
        "search" => 0.03,   // 手柄在右下，bbox 偏上
        "refresh" => 0.03,  // 缺口箭头在上
        "pencil" => 0.03,   // 笔尾向上
        "shield" => 0.02,   // 上宽下尖，视觉重心偏上
        "warning" => -0.10, // 尖顶 + 宽底，视觉重心偏下
        _ => 0.0,
    }
}

pub fn folder(p: &Painter, c: Pos2, s: f32, color: Color32) {
    let c = c + Vec2::new(0.0, ICON_DY);
    let w = s * 0.92;
    let h = s * 0.68;
    // 页签占掉上方 s*0.16，主体下移 s*0.08 后整体墨迹范围是 ±0.42s，关于 c 对称
    let r = Rect::from_center_size(c + Vec2::new(0.0, s * 0.08), Vec2::new(w, h));
    let stroke = Stroke::new(1.5_f32, color);
    p.add(Shape::rect_stroke(r, Rounding::same(2.5), stroke));
    let tab_top = r.top() - s * 0.16;
    let tab_right = r.left() + w * 0.42;
    p.add(Shape::line_segment(
        [
            Pos2::new(r.left() + 1.0, r.top()),
            Pos2::new(r.left() + 1.0, tab_top),
        ],
        stroke,
    ));
    p.add(Shape::line_segment(
        [
            Pos2::new(r.left() + 1.0, tab_top),
            Pos2::new(tab_right, tab_top),
        ],
        stroke,
    ));
    p.add(Shape::line_segment(
        [Pos2::new(tab_right, tab_top), Pos2::new(tab_right, r.top())],
        stroke,
    ));
}

pub fn search(p: &Painter, c: Pos2, s: f32, color: Color32) {
    let c = c + Vec2::new(0.0, ICON_DY + s * ink_fix("search"));
    let r = s * 0.32;
    let cc = Pos2::new(c.x - s * 0.12, c.y - s * 0.12);
    p.add(Shape::circle_stroke(cc, r, Stroke::new(1.6_f32, color)));
    p.add(Shape::line_segment(
        [
            Pos2::new(cc.x + r * 0.72, cc.y + r * 0.72),
            Pos2::new(c.x + s * 0.38, c.y + s * 0.38),
        ],
        Stroke::new(1.6_f32, color),
    ));
}

pub fn grid4(p: &Painter, c: Pos2, s: f32, color: Color32) {
    let c = c + Vec2::new(0.0, ICON_DY);
    let cell = s * 0.36;
    let gap = s * 0.14;
    for dx in [-1.0f32, 1.0] {
        for dy in [-1.0f32, 1.0] {
            let cc = Pos2::new(c.x + dx * (cell + gap) * 0.5, c.y + dy * (cell + gap) * 0.5);
            let r = Rect::from_center_size(cc, Vec2::splat(cell));
            p.add(Shape::rect_filled(r, Rounding::same(1.5), color));
        }
    }
}

pub fn clock(p: &Painter, c: Pos2, s: f32, color: Color32) {
    let c = c + Vec2::new(0.0, ICON_DY);
    p.add(Shape::circle_stroke(
        c,
        s * 0.42,
        Stroke::new(1.6_f32, color),
    ));
    p.add(Shape::line_segment(
        [c, Pos2::new(c.x, c.y - s * 0.26)],
        Stroke::new(1.5_f32, color),
    ));
    p.add(Shape::line_segment(
        [c, Pos2::new(c.x + s * 0.2, c.y + s * 0.08)],
        Stroke::new(1.5_f32, color),
    ));
}

pub fn gear(p: &Painter, c: Pos2, s: f32, color: Color32) {
    let c = c + Vec2::new(0.0, ICON_DY);
    p.add(Shape::circle_stroke(
        c,
        s * 0.26,
        Stroke::new(1.6_f32, color),
    ));
    for k in 0..8u32 {
        let a = k as f32 * std::f32::consts::TAU / 8.0;
        let (dx, dy) = (a.cos(), a.sin());
        p.add(Shape::line_segment(
            [
                Pos2::new(c.x + dx * s * 0.31, c.y + dy * s * 0.31),
                Pos2::new(c.x + dx * s * 0.44, c.y + dy * s * 0.44),
            ],
            Stroke::new(1.5_f32, color),
        ));
    }
    p.add(Shape::circle_filled(c, s * 0.08, color));
}

pub fn plus(p: &Painter, c: Pos2, s: f32, color: Color32) {
    let c = c + Vec2::new(0.0, ICON_DY);
    p.add(Shape::line_segment(
        [Pos2::new(c.x - s * 0.4, c.y), Pos2::new(c.x + s * 0.4, c.y)],
        Stroke::new(1.8_f32, color),
    ));
    p.add(Shape::line_segment(
        [Pos2::new(c.x, c.y - s * 0.4), Pos2::new(c.x, c.y + s * 0.4)],
        Stroke::new(1.8_f32, color),
    ));
}

/// 返回箭头 — 页面左上角导航
pub fn arrow_left(p: &Painter, c: Pos2, s: f32, color: Color32) {
    let c = c + Vec2::new(0.0, ICON_DY);
    let st = Stroke::new(1.7_f32, color);
    let d = s * 0.34;
    p.add(Shape::line_segment(
        [Pos2::new(c.x + d, c.y), Pos2::new(c.x - d, c.y)],
        st,
    ));
    p.add(Shape::line_segment(
        [
            Pos2::new(c.x - d, c.y),
            Pos2::new(c.x - d * 0.15, c.y - d * 0.78),
        ],
        st,
    ));
    p.add(Shape::line_segment(
        [
            Pos2::new(c.x - d, c.y),
            Pos2::new(c.x - d * 0.15, c.y + d * 0.78),
        ],
        st,
    ));
}

pub fn close(p: &Painter, c: Pos2, s: f32, color: Color32) {
    let c = c + Vec2::new(0.0, ICON_DY);
    let d = s * 0.32;
    let stroke = Stroke::new(1.7_f32, color);
    p.add(Shape::line_segment(
        [Pos2::new(c.x - d, c.y - d), Pos2::new(c.x + d, c.y + d)],
        stroke,
    ));
    p.add(Shape::line_segment(
        [Pos2::new(c.x + d, c.y - d), Pos2::new(c.x - d, c.y + d)],
        stroke,
    ));
}

/// 四角星/菱形 — 工具调用行图标
pub fn sparkle(p: &Painter, c: Pos2, s: f32, color: Color32) {
    let c = c + Vec2::new(0.0, ICON_DY);
    let r = s * 0.42;
    let pts = vec![
        Pos2::new(c.x, c.y - r),
        Pos2::new(c.x + r * 0.62, c.y - r * 0.62),
        Pos2::new(c.x + r, c.y),
        Pos2::new(c.x + r * 0.62, c.y + r * 0.62),
        Pos2::new(c.x, c.y + r),
        Pos2::new(c.x - r * 0.62, c.y + r * 0.62),
        Pos2::new(c.x - r, c.y),
        Pos2::new(c.x - r * 0.62, c.y - r * 0.62),
    ];
    p.add(Shape::convex_polygon(pts, color, Stroke::NONE));
}

/// 终端 — shell/命令工具
pub fn terminal(p: &Painter, c: Pos2, s: f32, color: Color32) {
    let c = c + Vec2::new(0.0, ICON_DY);
    let r = Rect::from_center_size(c, Vec2::new(s, s * 0.8));
    p.add(Shape::rect_stroke(
        r,
        Rounding::same(3.0),
        Stroke::new(1.3_f32, color),
    ));
    p.add(Shape::line(
        vec![
            Pos2::new(r.left() + s * 0.2, r.center().y - s * 0.13),
            Pos2::new(r.left() + s * 0.36, r.center().y),
            Pos2::new(r.left() + s * 0.2, r.center().y + s * 0.13),
        ],
        Stroke::new(1.3_f32, color),
    ));
    p.add(Shape::line_segment(
        [
            Pos2::new(r.right() - s * 0.34, r.center().y + s * 0.16),
            Pos2::new(r.right() - s * 0.16, r.center().y + s * 0.16),
        ],
        Stroke::new(1.3_f32, color),
    ));
}

/// 地球 — 网页 / 浏览器工具
pub fn globe(p: &Painter, c: Pos2, s: f32, color: Color32) {
    let c = c + Vec2::new(0.0, ICON_DY);
    let st = Stroke::new(1.3_f32, color);
    p.add(Shape::circle_stroke(c, s * 0.4, st));
    p.add(Shape::line_segment(
        [Pos2::new(c.x - s * 0.4, c.y), Pos2::new(c.x + s * 0.4, c.y)],
        st,
    ));
    p.add(Shape::line_segment(
        [Pos2::new(c.x, c.y - s * 0.4), Pos2::new(c.x, c.y + s * 0.4)],
        st,
    ));
    // 两条纵向弧线用折线近似，避免额外的曲线资源
    for dir in [-1.0f32, 1.0] {
        let pts = vec![
            Pos2::new(c.x + dir * s * 0.18, c.y - s * 0.36),
            Pos2::new(c.x + dir * s * 0.28, c.y),
            Pos2::new(c.x + dir * s * 0.18, c.y + s * 0.36),
        ];
        p.add(Shape::line(pts, Stroke::new(1.1_f32, color)));
    }
}

/// 盾牌 — 普通/受限访问
pub fn shield(p: &Painter, c: Pos2, s: f32, color: Color32) {
    let c = c + Vec2::new(0.0, ICON_DY + s * ink_fix("shield"));
    let st = Stroke::new(1.3_f32, color);
    let pts = vec![
        Pos2::new(c.x, c.y - s * 0.38),
        Pos2::new(c.x + s * 0.32, c.y - s * 0.22),
        Pos2::new(c.x + s * 0.28, c.y + s * 0.14),
        Pos2::new(c.x, c.y + s * 0.38),
        Pos2::new(c.x - s * 0.28, c.y + s * 0.14),
        Pos2::new(c.x - s * 0.32, c.y - s * 0.22),
    ];
    p.add(Shape::convex_polygon(pts, Color32::TRANSPARENT, st));
}

/// 警告三角 — 有风险的访问模式
pub fn warning(p: &Painter, c: Pos2, s: f32, color: Color32) {
    let c = c + Vec2::new(0.0, ICON_DY + s * ink_fix("warning"));
    let st = Stroke::new(1.3_f32, color);
    let pts = vec![
        Pos2::new(c.x, c.y - s * 0.4),
        Pos2::new(c.x + s * 0.4, c.y + s * 0.32),
        Pos2::new(c.x - s * 0.4, c.y + s * 0.32),
    ];
    p.add(Shape::convex_polygon(pts, Color32::TRANSPARENT, st));
    p.add(Shape::line_segment(
        [
            Pos2::new(c.x, c.y - s * 0.1),
            Pos2::new(c.x, c.y + s * 0.12),
        ],
        st,
    ));
    p.add(Shape::circle_filled(
        Pos2::new(c.x, c.y + s * 0.23),
        s * 0.045,
        color,
    ));
}

/// 对勾 — 工具完成
pub fn check(p: &Painter, c: Pos2, s: f32, color: Color32) {
    let c = c + Vec2::new(0.0, ICON_DY);
    let st = Stroke::new(1.6_f32, color);
    // 对勾的墨迹上下不对称（上端较短），把锚点下移一点点让墨迹重心落在 c 上，
    // 这样与同一行的文字共用 c 时才是「看起来同一条中线」。
    let c = c + Vec2::new(0.0, s * 0.06);
    p.add(Shape::line_segment(
        [
            Pos2::new(c.x - s * 0.34, c.y + s * 0.02),
            Pos2::new(c.x - s * 0.08, c.y + s * 0.28),
        ],
        st,
    ));
    p.add(Shape::line_segment(
        [
            Pos2::new(c.x - s * 0.08, c.y + s * 0.28),
            Pos2::new(c.x + s * 0.36, c.y - s * 0.3),
        ],
        st,
    ));
}

/// 复制图标(双矩形)
pub fn copy(p: &Painter, c: Pos2, s: f32, color: Color32) {
    let c = c + Vec2::new(0.0, ICON_DY);
    let w = s * 0.48;
    let back = Rect::from_min_size(Pos2::new(c.x - s * 0.36, c.y - s * 0.36), Vec2::new(w, w));
    let front = Rect::from_min_size(Pos2::new(c.x - s * 0.12, c.y - s * 0.12), Vec2::new(w, w));
    p.add(Shape::rect_stroke(
        back,
        Rounding::same(1.8),
        Stroke::new(1.3_f32, color),
    ));
    p.add(Shape::rect_stroke(
        front,
        Rounding::same(1.8),
        Stroke::new(1.3_f32, color),
    ));
}

/// 三点更多
/// 下拉箭头
pub fn chevron_down(p: &Painter, c: Pos2, s: f32, color: Color32) {
    let c = c + Vec2::new(0.0, ICON_DY);
    let w = s * 0.34;
    p.add(Shape::line_segment(
        [
            Pos2::new(c.x - w, c.y - w * 0.5),
            Pos2::new(c.x, c.y + w * 0.5),
        ],
        Stroke::new(1.4_f32, color),
    ));
    p.add(Shape::line_segment(
        [
            Pos2::new(c.x, c.y + w * 0.5),
            Pos2::new(c.x + w, c.y - w * 0.5),
        ],
        Stroke::new(1.4_f32, color),
    ));
}

/// 刷新 — 圆形箭头
pub fn refresh(p: &Painter, c: Pos2, s: f32, color: Color32) {
    let c = c + Vec2::new(0.0, ICON_DY + s * ink_fix("refresh"));
    let st = Stroke::new(1.5_f32, color);
    p.add(Shape::circle_stroke(c, s * 0.36, st));
    p.add(Shape::line_segment(
        [
            Pos2::new(c.x + s * 0.18, c.y - s * 0.42),
            Pos2::new(c.x + s * 0.4, c.y - s * 0.24),
        ],
        st,
    ));
    p.add(Shape::line_segment(
        [
            Pos2::new(c.x + s * 0.4, c.y - s * 0.24),
            Pos2::new(c.x + s * 0.22, c.y - s * 0.08),
        ],
        st,
    ));
}

/// 上拉箭头 — 展开的工具详情
pub fn chevron_up(p: &Painter, c: Pos2, s: f32, color: Color32) {
    let c = c + Vec2::new(0.0, ICON_DY);
    let w = s * 0.34;
    p.add(Shape::line_segment(
        [
            Pos2::new(c.x - w, c.y + w * 0.5),
            Pos2::new(c.x, c.y - w * 0.5),
        ],
        Stroke::new(1.4_f32, color),
    ));
    p.add(Shape::line_segment(
        [
            Pos2::new(c.x, c.y - w * 0.5),
            Pos2::new(c.x + w, c.y + w * 0.5),
        ],
        Stroke::new(1.4_f32, color),
    ));
}

/// 用户头像(头 + 肩)
pub fn user(p: &Painter, c: Pos2, s: f32, color: Color32) {
    let c = c + Vec2::new(0.0, ICON_DY);
    p.add(Shape::circle_stroke(
        Pos2::new(c.x, c.y - s * 0.16),
        s * 0.2,
        Stroke::new(1.4_f32, color),
    ));
    let mut pts = Vec::new();
    for i in 0..=12 {
        let t = i as f32 / 12.0;
        let x = c.x + (t * 2.0 - 1.0) * s * 0.36;
        let y = c.y + s * 0.36 - (1.0 - (t * 2.0 - 1.0).powi(2)) * s * 0.19;
        pts.push(Pos2::new(x, y));
    }
    p.add(Shape::line(pts, Stroke::new(1.4_f32, color)));
}

/// 会话状态点
pub fn status_dot(p: &Painter, c: Pos2, color: Color32) {
    p.add(Shape::circle_filled(c, 3.2, color));
}

/// 方停止块（生成中 = 打断）
pub fn stop(p: &Painter, c: Pos2, s: f32, color: Color32) {
    let c = c + Vec2::new(0.0, ICON_DY);
    let r = Rect::from_center_size(c, Vec2::splat(s * 0.62));
    p.add(Shape::rect_filled(r, Rounding::same(s * 0.12), color));
}

/// 纸飞机风格的上箭头（发送）
pub fn send(p: &Painter, c: Pos2, s: f32, color: Color32) {
    let c = c + Vec2::new(0.0, ICON_DY);
    let st = Stroke::new(1.9_f32, color);
    p.add(Shape::line_segment(
        [
            Pos2::new(c.x, c.y + s * 0.42),
            Pos2::new(c.x, c.y - s * 0.42),
        ],
        st,
    ));
    p.add(Shape::line(
        vec![
            Pos2::new(c.x - s * 0.34, c.y - s * 0.08),
            Pos2::new(c.x, c.y - s * 0.44),
            Pos2::new(c.x + s * 0.34, c.y - s * 0.08),
        ],
        st,
    ));
}

/// 铅笔 — 重命名。笔身斜放在 45°，笔尖在左下、笔尾在右上，
/// 右下角一道短横线当作纸面（与截图里那种「笔 + 底线」的画法一致）。
/// 笔画统一用描边而非实心块：11px 下细长的实心块会糊成一根棍。
pub fn pencil(p: &Painter, c: Pos2, s: f32, color: Color32) {
    let c = c + Vec2::new(0.0, ICON_DY + s * ink_fix("pencil"));
    let k = std::f32::consts::FRAC_1_SQRT_2;
    let d = Vec2::new(k, -k); // 笔身方向：向右上
    let n = Vec2::new(k, k); // 笔身法线
    let stroke = Stroke::new(1.4_f32, color);
    let tip = c + Vec2::new(-s * 0.34, s * 0.30);
    let len = s * 0.98;
    let w = s * 0.115;
    let a = tip + n * w;
    let b = a + d * len;
    let c2 = tip - n * w;
    let d2 = c2 + d * len;
    // 笔身两条长边
    p.add(Shape::line_segment([a, b], stroke));
    p.add(Shape::line_segment([c2, d2], stroke));
    // 笔尾封口
    p.add(Shape::line_segment([b, d2], stroke));
    // 笔尖：两条边收拢成一点
    p.add(Shape::line_segment([a, tip], stroke));
    p.add(Shape::line_segment([c2, tip], stroke));
    // 纸面底线：从笔尾下方往右，与水平线平行
    let ly = c.y + s * 0.40;
    p.add(Shape::line_segment(
        [Pos2::new(c.x - s * 0.02, ly), Pos2::new(c.x + s * 0.40, ly)],
        stroke,
    ));
}

/// 垃圾桶 — 删除
pub fn trash(p: &Painter, c: Pos2, s: f32, color: Color32) {
    let c = c + Vec2::new(0.0, ICON_DY);
    let stroke = Stroke::new(1.5_f32, color);
    let w = s * 0.52;
    let top = c.y - s * 0.28;
    let bottom = c.y + s * 0.4;
    p.add(Shape::line_segment(
        [
            Pos2::new(c.x - w * 0.75, top),
            Pos2::new(c.x + w * 0.75, top),
        ],
        stroke,
    ));
    p.add(Shape::line_segment(
        [
            Pos2::new(c.x - w * 0.22, top),
            Pos2::new(c.x - w * 0.22, top - s * 0.14),
        ],
        stroke,
    ));
    p.add(Shape::line_segment(
        [
            Pos2::new(c.x + w * 0.22, top),
            Pos2::new(c.x + w * 0.22, top - s * 0.14),
        ],
        stroke,
    ));
    p.add(Shape::line_segment(
        [
            Pos2::new(c.x - w * 0.22, top - s * 0.14),
            Pos2::new(c.x + w * 0.22, top - s * 0.14),
        ],
        stroke,
    ));
    // 桶身：上宽下窄
    p.add(Shape::line_segment(
        [
            Pos2::new(c.x - w * 0.6, top),
            Pos2::new(c.x - w * 0.46, bottom),
        ],
        stroke,
    ));
    p.add(Shape::line_segment(
        [
            Pos2::new(c.x + w * 0.6, top),
            Pos2::new(c.x + w * 0.46, bottom),
        ],
        stroke,
    ));
    p.add(Shape::line_segment(
        [
            Pos2::new(c.x - w * 0.46, bottom),
            Pos2::new(c.x + w * 0.46, bottom),
        ],
        stroke,
    ));
}
