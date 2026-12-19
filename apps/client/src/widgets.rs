//! 通用绘制组件:芯片 / 头像 / 上下文仪表 / 原生小图标
#![allow(dead_code)]

use eframe::egui::{
    self, Color32, FontFamily, FontId, Painter, Pos2, Rect, Rounding, Sense, Shape, Stroke, Ui,
    Vec2,
};
use std::cell::RefCell;
use std::collections::HashMap;

use crate::theme as t;

#[derive(Clone, Copy)]
pub enum Chip {
    Sky,
    Green,
    Plain,
    /// 蓝色描边（白底 + 天蓝边框与文字），用于「API Key」这类能力标记
    BlueOutline,
}

impl Chip {
    /// 胶囊配色（底 / 边 / 字）。自绘场景与 `chip()` 共用这一份，
    /// 避免两处各写一套色值对不上。
    pub fn colors(self) -> (Color32, Color32, Color32) {
        match self {
            Chip::Sky => (t::SKY_CHIP_BG, t::SKY_CHIP_BR, t::SKY_CHIP_TX),
            Chip::Green => (t::GRN_CHIP_BG, t::GRN_CHIP_BR, t::GRN_CHIP_TX),
            Chip::Plain => (t::PANEL, t::BORDER, t::MUTED),
            Chip::BlueOutline => (t::WHITE, t::SKY, t::SKY),
        }
    }
}

pub fn chip(ui: &mut Ui, text: &str, kind: Chip) {
    let (bg, br, tx) = kind.colors();
    // 自绘而不是 Frame + label：egui 的 label 行高随字号变，
    // Frame 的 margin 又额外撑高，胶囊比同排标题高出 1~2px，
    // 于是「新会话 + 默认工作区」这类组合总有一个显得偏上。
    let style = PillStyle::new(Txt::Caption.font(), bg, tx)
        .border(br)
        .height(20.0);
    let w = PillStyle::width_for(ui.painter(), text, &style);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, style.height), Sense::hover());
    PillStyle::paint(&ui.painter_at(rect), rect, text, &style);
}

// ─────────── 垂直居中：全站唯一基准 ───────────
//
// 全站只有两种东西要垂直居中：**文字**和**矢量图标**。
// 过去每个卡片/行/chip 各写一段「rect.center().y - gal.size().y * 0.5 + 补偿」，
// 补偿量还按语种、字号、甚至具体控件分别试出来，于是永远有地方高一点低一点。
//
// 现在的规则只有两条，任何绘制都必须遵守：
//   1. 文字：一律用 `text_in_rect` / `text_at`，基准是「视觉中线」`mid_of(rect, font)`；
//   2. 图标：一律用 `icon_at`，基准是 rect 的几何中心；图标函数自身保证
//      「传入的点 = 墨迹重心」（见 icons 模块内的 `ink_shift` 约定）。
//
// 文字与图标因此共用同一个几何中心，不可能再出现一行里图标和文字差 1~2px。

// ─────────── 光学居中：读真实字形墨迹，不再靠系数猜 ───────────
//
// 浏览器里不会遇到「徽标比标题低半格」，原因是它按字体度量给每一行同一个
// 行盒基线：同一字号下，CJK、拉丁大写、数字的墨迹天然落在同一条中线上。
// egui 只给 galley 的行盒高度，不直接暴露 ascent/descent，过去我们用
// `-0.06 × 字号` 这个经验系数去猜「墨迹中心比行盒中心低多少」——字号一变、
// 字体一换就偏。
//
// egui 的 galley 里每个 glyph 都带 `uv_rect`（真实字形位图在纹理里的偏移
// 与尺寸，单位 pt）。下面直接从参考字 `国H` 的 glyph 计算真实墨迹中心，
// 并按 (字体族, 字号, 缩放) 缓存；所有文字共用同一个参考墨迹中心 →
// 同一行里的标题、徽标、CJK、拉丁永远共用同一条视觉中线。
//
// 用固定参考字而不是每段文字自己的墨迹：后者会让带下伸部（g/p/y）的
// 文字基线比不带的高，同一列表里重的名字反而上下跳。

thread_local! {
    /// (字体族, 字号 bits, pixels_per_point bits) → 参考字墨迹中心距 galley 顶的偏移
    static REF_INK_CENTER: RefCell<HashMap<(FontFamily, u32, u32), f32>> =
        RefCell::new(HashMap::new());
}

/// 参考字：一个常用汉字 + 一个大写拉丁字母。两族墨迹并集的重心就是
/// 中文与西文混排时的视觉中线。
const OPTICAL_REF: &str = "国H";

/// galley 内所有可见字形的真实墨迹包围盒（相对 galley 左上角）。
/// 空白、换行和缺失字形（uv_rect 为空）不参与计算。
fn ink_bounds(gal: &egui::Galley) -> Option<Rect> {
    let mut b = Rect::NOTHING;
    for row in &gal.rows {
        for g in &row.glyphs {
            if g.chr.is_whitespace() || g.uv_rect.is_nothing() {
                continue;
            }
            let min = g.pos + g.uv_rect.offset;
            let r = Rect::from_min_size(min, g.uv_rect.size);
            if r.is_finite() && r.width() > 0.0 && r.height() > 0.0 {
                b = b.union(r);
            }
        }
    }
    (b.is_finite() && b.height() > 0.0).then_some(b)
}

/// 参考字的墨迹中心相对 galley 顶部的距离（pt）。失败时回落到经验值。
fn ref_ink_center(p: &Painter, font: &FontId, gal_h: f32) -> f32 {
    let ppp = p.ctx().pixels_per_point();
    let key = (font.family.clone(), font.size.to_bits(), ppp.to_bits());
    if let Some(v) = REF_INK_CENTER.with(|c| c.borrow().get(&key).copied()) {
        return v;
    }
    let gal = p.layout_no_wrap(OPTICAL_REF.to_string(), font.clone(), Color32::WHITE);
    let center = ink_bounds(&gal)
        .map(|b| b.center().y)
        .filter(|v| v.is_finite() && *v > 0.0 && *v < gal_h.max(1.0) * 2.0)
        .unwrap_or(gal.size().y * 0.5 - text_optical_dy("", font.size));
    REF_INK_CENTER.with(|c| {
        c.borrow_mut().insert(key, center);
    });
    center
}

/// 把一段文字以 `cy` 为视觉中线画出来时，galley 顶边应放在 `cy - 该值`。
fn optical_center_from_top(p: &Painter, font: &FontId, gal_h: f32) -> f32 {
    ref_ink_center(p, font, gal_h)
}

/// 经验回退：没有 Painter 可量测时（如 `mid_of`）用字号估的墨迹上移量。
/// 实际绘制全部走 `ref_ink_center` 的真实字形度量，不再使用这个系数。
pub fn text_optical_dy(_text: &str, size: f32) -> f32 {
    -(size * 0.06).clamp(0.6, 1.8)
}

/// 文字层级。全站字号只从这里取，调用方不再写 `FontId::proportional(13.0)`
/// 这类魔法数字——字号一变，对齐补偿（按字号算）和视觉层级会一起跟着变。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Txt {
    /// 24  页面级大标题（首页问候）
    Display,
    /// 15  视图标题（会话名）
    Title,
    /// 13.5 卡片/区块标题
    Section,
    /// 13  正文、列表主文本
    Body,
    /// 12  按钮、标签
    Label,
    /// 11.5 说明文字、胶囊
    Caption,
    /// 10.5 次要信息（路径、计数）
    Micro,
    /// 9.5 徽章
    Badge,
    /// 等宽（路径、命令、端点）
    Mono,
    /// 30  大号等宽（设备码、验证码）
    Huge,
}

impl Txt {
    pub fn size(self) -> f32 {
        match self {
            Txt::Display => 24.0,
            Txt::Title => 15.0,
            Txt::Section => 13.5,
            Txt::Body => 13.0,
            Txt::Label => 12.0,
            Txt::Caption => 11.5,
            Txt::Micro => 10.5,
            Txt::Badge => 9.5,
            Txt::Mono => 10.5,
            Txt::Huge => 30.0,
        }
    }
    pub fn font(self) -> FontId {
        match self {
            Txt::Mono | Txt::Huge => FontId::monospace(self.size()),
            _ => FontId::proportional(self.size()),
        }
    }
    /// 反查：给已经拿到 FontId 的旧代码一个可读的层级名。
    pub fn from_size(size: f32) -> Txt {
        match size {
            s if s >= 20.0 => Txt::Display,
            s if s >= 14.4 => Txt::Title,
            s if s >= 13.2 => Txt::Section,
            s if s >= 12.6 => Txt::Body,
            s if s >= 11.8 => Txt::Label,
            s if s >= 11.0 => Txt::Caption,
            s if s >= 10.0 => Txt::Micro,
            _ => Txt::Badge,
        }
    }
}

/// 左对齐画一段文字，`cy` 是视觉中线（已含光学补偿）。
pub fn txt(p: &Painter, x: f32, cy: f32, s: &str, kind: Txt, color: Color32) -> f32 {
    draw_text_centered_y(p, x, cy, s, kind.font(), color)
}

/// 在 rect 内按 `align` 画一段文字（垂直已居中）。
pub fn txt_in(
    p: &Painter,
    rect: Rect,
    s: &str,
    kind: Txt,
    color: Color32,
    align: TextAlign,
) -> f32 {
    text_in_rect(p, rect, s, kind.font(), color, align)
}

/// 以 `cx` 为水平中心画一段文字（垂直按视觉中线）。
pub fn txt_center(p: &Painter, cx: f32, cy: f32, s: &str, kind: Txt, color: Color32) {
    let font = kind.font();
    let w = p
        .layout_no_wrap(s.to_string(), font.clone(), color)
        .size()
        .x;
    draw_text_centered_y(p, cx - w * 0.5, cy, s, font, color);
}

/// 右对齐到 `x_right`。
pub fn txt_right(p: &Painter, x_right: f32, cy: f32, s: &str, kind: Txt, color: Color32) -> f32 {
    let font = kind.font();
    let w = p
        .layout_no_wrap(s.to_string(), font.clone(), color)
        .size()
        .x;
    draw_text_centered_y(p, x_right - w, cy, s, font, color);
    w
}

/// 按宽度做尾部省略（保留前缀，用于模型名、路径这类「前面才是重点」的文本）。
/// 返回可直接交给 `draw_text_centered_y` 的字符串——和普通文字走同一套绘制，
/// 不会出现「省略版本比正常版本高 1px」。
pub fn ellipsize_tail(p: &Painter, text: &str, font: &FontId, max_w: f32) -> String {
    let w = |s: &str| {
        p.layout_no_wrap(s.to_string(), font.clone(), Color32::WHITE)
            .size()
            .x
    };
    if w(text) <= max_w {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut keep = chars.len();
    while keep > 1 {
        let head: String = chars[..keep].iter().collect();
        let cand = format!("{head}…");
        if w(&cand) <= max_w {
            return cand;
        }
        keep -= 1;
    }
    "…".to_string()
}

/// 单行省略版。
pub fn txt_clipped(p: &Painter, x: f32, cy: f32, s: &str, kind: Txt, color: Color32, max_w: f32) {
    draw_text_centered_clipped(p, x, cy, s, kind.font(), color, max_w);
}

/// 一条「行」的视觉中线：文字的墨迹会落在这条线上居中。
pub fn mid_of(rect: Rect, size: f32) -> f32 {
    rect.center().y + text_optical_dy("", size)
}

/// 以 `cy` 为视觉中线画单行文字，左对齐到 `x`，返回文字宽度。
pub fn draw_text_centered_y(
    p: &Painter,
    x: f32,
    cy: f32,
    text: &str,
    font: FontId,
    color: Color32,
) -> f32 {
    let gal = p.layout_no_wrap(text.to_string(), font.clone(), color);
    let w = gal.size().x;
    let y = cy - optical_center_from_top(p, &font, gal.size().y);
    p.galley(Pos2::new(x, y), gal, color);
    w
}

/// 文字在 rect 内垂直居中（左/右/居中由 `align` 决定），返回文字宽度。
pub fn text_in_rect(
    p: &Painter,
    rect: Rect,
    text: &str,
    font: FontId,
    color: Color32,
    align: TextAlign,
) -> f32 {
    let gal = p.layout_no_wrap(text.to_string(), font.clone(), color);
    let w = gal.size().x;
    let x = match align {
        TextAlign::Left => rect.left(),
        TextAlign::Right => rect.right() - w,
        TextAlign::Center => rect.center().x - w * 0.5,
    };
    let y = rect.center().y - optical_center_from_top(p, &font, gal.size().y);
    p.galley(Pos2::new(x, y), gal, color);
    w
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

/// 矢量图标在 rect 内居中。图标函数自身保证「锚点 = 墨迹重心」，
/// 所以这里直接用几何中心，不再叠加任何偏移。
pub fn icon_in_rect(
    p: &Painter,
    rect: Rect,
    icon: fn(&Painter, Pos2, f32, Color32),
    size: f32,
    color: Color32,
) {
    icon(p, rect.center(), size, color);
}

/// 胶囊：背景 + 单行文字一体绘制。宽度由调用方给定或按文字自动算。
///
/// 关键点是「背景矩形」和「文字」用同一个 rect 算中线，
/// 而不是像以前那样背景 allocate 一个、文字再摆另一个 y。
pub struct PillStyle {
    pub bg: Color32,
    pub border: Option<Color32>,
    pub fg: Color32,
    pub font: FontId,
    pub pad_x: f32,
    pub height: f32,
    /// 自定义圆角；None = 用高度的一半（胶囊）
    pub rounding: Option<f32>,
}

impl PillStyle {
    pub fn new(font: FontId, bg: Color32, fg: Color32) -> Self {
        Self {
            bg,
            border: None,
            fg,
            font,
            pad_x: 9.0,
            height: 20.0,
            rounding: None,
        }
    }
    pub fn rounding(mut self, v: f32) -> Self {
        self.rounding = Some(v);
        self
    }
    pub fn border(mut self, c: Color32) -> Self {
        self.border = Some(c);
        self
    }
    pub fn pad_x(mut self, v: f32) -> Self {
        self.pad_x = v;
        self
    }
    pub fn height(mut self, v: f32) -> Self {
        self.height = v;
        self
    }
    /// 只要宽度，不画。
    pub fn width_for(p: &Painter, text: &str, style: &PillStyle) -> f32 {
        let w = p
            .layout_no_wrap(text.to_string(), style.font.clone(), style.fg)
            .size()
            .x;
        (w + style.pad_x * 2.0).ceil()
    }
    /// 在 rect 内画胶囊。
    ///
    /// 描边必须内缩半个像素：egui 的 stroke 以 rect 边界为中心向两侧各铺 0.5px，
    /// 若直接用原始 rect，最外半圈会落在控件分配区域之外而被裁掉，
    /// 表现为「带边框的标签顶部/边缘缺一条线」。背景仍用原始 rect，
    /// 这样多个 pill 紧挨时不会露出缝隙。
    /// 圆角优先用调用方设置的 `style.rounding`，未设置才退回胶囊（高度的一半）。
    pub fn paint(p: &Painter, rect: Rect, text: &str, style: &PillStyle) {
        let rounding = style.rounding.unwrap_or_else(|| rect.height() * 0.5);
        p.add(Shape::rect_filled(rect, Rounding::same(rounding), style.bg));
        if let Some(br) = style.border {
            // 内缩 0.5px 让整条描边落在 rect 内；圆角同步减小，避免描边和背景圆角错位
            p.add(Shape::rect_stroke(
                rect.shrink(0.5),
                Rounding::same((rounding - 0.5).max(0.0)),
                Stroke::new(1.0_f32, br),
            ));
        }
        text_in_rect(
            p,
            rect,
            text,
            style.font.clone(),
            style.fg,
            TextAlign::Center,
        );
    }
}

/// 与 `draw_text_centered_y` 同样的垂直居中，但限制最大宽度，
/// 超出用「…」省略（交给 egui 排版引擎，避免硬裁剪切在半个字上）。
pub fn draw_text_centered_clipped(
    p: &Painter,
    x: f32,
    cy: f32,
    text: &str,
    font: FontId,
    color: Color32,
    max_w: f32,
) {
    let mut job = egui::text::LayoutJob::single_section(
        text.to_string(),
        egui::TextFormat {
            font_id: font,
            color,
            ..Default::default()
        },
    );
    job.wrap.max_width = max_w.max(12.0);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    job.wrap.overflow_character = Some('…');
    let (font, gal) = {
        let font = job
            .sections
            .first()
            .map(|s| s.format.font_id.clone())
            .unwrap_or_else(|| FontId::proportional(12.0));
        let gal = p.layout_job(job);
        (font, gal)
    };
    let y = cy - optical_center_from_top(p, &font, gal.size().y);
    p.galley(Pos2::new(x, y), gal, color);
}

/// 统一的圆角描边：描边以 rect 边界为中心向两侧铺 0.5px，若直接用原始 rect，
/// 外圈半像素会被 `painter_at(rect)` 裁掉（表现为边框缺一条/变细）。
/// 所有自绘描边都走这里：内缩 0.5px，圆角同步减 0.5。
pub fn stroke_rect(p: &Painter, rect: Rect, rounding: f32, color: Color32) {
    stroke_rect_w(p, rect, rounding, 1.0, color);
}

/// 同 `stroke_rect`，可指定线宽（线宽 w 时内缩 w/2）。
pub fn stroke_rect_w(p: &Painter, rect: Rect, rounding: f32, width: f32, color: Color32) {
    let inset = (width * 0.5).max(0.0);
    p.add(Shape::rect_stroke(
        rect.shrink(inset),
        Rounding::same((rounding - inset).max(0.0)),
        Stroke::new(width, color),
    ));
}

/// 在 `rect` 内铺满底色并描边（带填充的卡片/输入框），描边同样内缩半个线宽。
pub fn filled_stroke_rect(
    p: &Painter,
    rect: Rect,
    rounding: f32,
    fill: Color32,
    width: f32,
    color: Color32,
) {
    p.add(Shape::rect_filled(rect, Rounding::same(rounding), fill));
    stroke_rect_w(p, rect, rounding, width, color);
}

pub fn lerp(a: Color32, b: Color32, k: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * k) as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

/// 天蓝→浅绿 渐变圆角块(条带模拟,零依赖原生绘制)
pub fn gradient_rect(p: &Painter, rect: Rect, rounding: f32) {
    let steps = 10;
    let h = rect.height() / steps as f32;
    for i in 0..steps {
        let c = lerp(
            Color32::from_rgb(0x38, 0xBD, 0xF8),
            Color32::from_rgb(0x34, 0xD3, 0x99),
            i as f32 / (steps - 1) as f32,
        );
        let y0 = rect.top() + i as f32 * h;
        let r = if i == 0 || i == steps - 1 {
            rounding
        } else {
            0.0
        };
        p.add(Shape::rect_filled(
            Rect::from_min_max(
                Pos2::new(rect.left(), y0),
                Pos2::new(rect.right(), y0 + h + 0.5),
            ),
            Rounding::same(r),
            c,
        ));
    }
}

pub fn avatar(ui: &mut Ui, label: &str, ai: bool) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::hover());
    let p = ui.painter();
    let (fill, fg) = if ai {
        (None, Color32::WHITE)
    } else {
        (Some(t::CODE_BG), t::TEXT2)
    };
    match fill {
        None => gradient_rect(p, rect, 8.0),
        Some(c) => {
            p.add(Shape::rect_filled(rect, Rounding::same(8.0), c));
        }
    }
    txt_in(p, rect, label, Txt::Caption, fg, TextAlign::Center);
}

pub fn meter(ui: &mut Ui, frac: f32) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 6.0), Sense::hover());
    let p = ui.painter();
    p.add(Shape::rect_filled(rect, Rounding::same(3.0), t::BORDER));
    if frac > 0.0 {
        let fill = Rect::from_min_size(rect.min, Vec2::new(rect.width() * frac.min(1.0), 6.0));
        gradient_rect(p, fill, 3.0);
    }
}

pub fn icon_check(p: &Painter, c: Pos2, s: f32, color: Color32) {
    let p1 = Pos2::new(c.x - s * 0.55, c.y + s * 0.05);
    let p2 = Pos2::new(c.x - s * 0.10, c.y + s * 0.42);
    let p3 = Pos2::new(c.x + s * 0.55, c.y - s * 0.40);
    p.add(Shape::line(vec![p1, p2, p3], Stroke::new(2.4_f32, color)));
}

pub fn icon_x(p: &Painter, c: Pos2, s: f32, color: Color32) {
    let d = s * 0.4;
    p.add(Shape::line_segment(
        [Pos2::new(c.x - d, c.y - d), Pos2::new(c.x + d, c.y + d)],
        Stroke::new(2.4_f32, color),
    ));
    p.add(Shape::line_segment(
        [Pos2::new(c.x + d, c.y - d), Pos2::new(c.x - d, c.y + d)],
        Stroke::new(2.4_f32, color),
    ));
}

pub fn icon_circle(p: &Painter, c: Pos2, s: f32, color: Color32) {
    p.add(Shape::circle_stroke(
        c,
        s * 0.42,
        Stroke::new(1.8_f32, color),
    ));
}

#[cfg(test)]
mod tests {
    use super::text_optical_dy;

    #[test]
    fn optical_lift_is_uniform_for_cjk_and_latin() {
        // 实测所有字体的「墨迹中心 − 行盒中心」都在 +1.5px 左右，
        // 与是否含中文无关；按语种分别补偿会让中文额外上提一档，
        // 反而造成「中文偏高、英文偏正」（回归：多处文字不居中）。
        // 补偿只跟字号有关：与文字内容无关，且随字号线性增长
        let lift = text_optical_dy("普通模式", 12.0);
        assert!((lift + 0.72).abs() < 0.01, "12px 应为 -0.72，实际 {lift}");
        assert_eq!(text_optical_dy("glm-4.7-flash", 12.0), lift);
        assert_eq!(text_optical_dy("最高", 12.0), lift);
        assert!(text_optical_dy("", 24.0) < lift, "大字号补偿更大");
        assert!(text_optical_dy("", 6.0) > -0.8, "极小字号有下限");
    }
}
