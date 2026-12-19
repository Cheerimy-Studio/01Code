//! 右下角信息提示（toast）。
//!
//! 统一替换散落在各面板底部的状态文字：同一时间最多显示 3 条，从右下角
//! 向上堆叠（新的在最下、旧的往上推）。圆角卡片 + 柔和投影，左侧语义色
//! 竖条与图标徽标，标题 + 正文两行；底色 75% 不透明、外圈深色细边框。
//! 颜色与停留时长按重要程度分档：
//!   - Plain  提示（琥珀）3s
//!   - Info   进行中（蓝）3s
//!   - Success 完成（绿）3s
//!   - Error  出错了（红）4.5s
//!
//! 队列放在全局静态里：面板回调、`PluginsState` 方法、后台线程都能投喂，
//! 绘制统一在 App::update 末尾调用 [`show`]，与页面无关，切页后依然可见。

use crate::{icons, theme as t, widgets};
use eframe::egui::{self, Align2, Color32, Id, Pos2, Rect, Rounding, Sense, Stroke, Vec2};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// 提示级别：决定颜色、图标与停留时长。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// 提示：中性（琥珀）
    Plain,
    /// 进行中：信息（蓝）
    Info,
    /// 完成：成功（绿）
    Success,
    /// 出错了：错误（红）
    Error,
}

/// 一张提示卡的全部配色与图标。集中在这里，四种风格一眼可对照。
struct Skin {
    accent: Color32,  // 左侧竖条 + 图标描色
    bg: Color32,      // 卡片底色（75% 不透明）
    border: Color32,  // 外圈深色细边框
    title: Color32,   // 语义标题色
    body: Color32,    // 正文色
    icon_bg: Color32, // 图标徽标底色
    icon: fn(&egui::Painter, Pos2, f32, Color32),
}

impl Kind {
    /// 停留时长（秒）：错误更重要，多留一会儿。
    fn secs(self) -> f32 {
        match self {
            Kind::Plain | Kind::Info | Kind::Success => 3.0,
            Kind::Error => 4.5,
        }
    }

    /// 语义标题——让提示有出处、有轻重，而不是冷冰冰的一句话。
    fn title(self) -> &'static str {
        match self {
            Kind::Plain => "提示",
            Kind::Info => "进行中",
            Kind::Success => "完成",
            Kind::Error => "出错了",
        }
    }

    fn skin(self) -> Skin {
        let bg = |r, g, b| Color32::from_rgba_unmultiplied(r, g, b, 191); // 0.75 * 255
        match self {
            Kind::Plain => Skin {
                accent: t::ACCENT,
                bg: bg(0xFF, 0xFD, 0xF8),
                border: Color32::from_rgb(0xD9, 0xC9, 0xA8),
                title: t::ACCENT_INK,
                body: t::TEXT2,
                icon_bg: t::ACCENT_SOFT,
                icon: icons::sparkle,
            },
            Kind::Info => Skin {
                accent: t::SKY,
                bg: bg(0xF4, 0xF7, 0xFF),
                border: Color32::from_rgb(0xB9, 0xC8, 0xF0),
                title: t::SKY_BUBBLE_TX,
                body: t::TEXT2,
                icon_bg: Color32::from_rgb(0xE4, 0xEB, 0xFD),
                icon: icons::clock,
            },
            Kind::Success => Skin {
                accent: t::GRN,
                bg: bg(0xF2, 0xFB, 0xF7),
                border: Color32::from_rgb(0xA7, 0xE3, 0xC8),
                title: t::GRN_CHIP_TX,
                body: t::TEXT2,
                icon_bg: t::GRN_CHIP_BG,
                icon: icons::check,
            },
            Kind::Error => Skin {
                accent: t::DEL_TX,
                bg: bg(0xFE, 0xF3, 0xF3),
                border: Color32::from_rgb(0xE8, 0xBE, 0xBE),
                title: t::DEL_TX,
                body: t::TEXT2,
                icon_bg: Color32::from_rgb(0xFB, 0xE1, 0xE1),
                icon: icons::warning,
            },
        }
    }
}

pub struct Toast {
    pub text: String,
    pub kind: Kind,
    born: Instant,
    secs: f32,
}

/// 全局队列：只保留最近 3 条。
static TOASTS: Mutex<Vec<Toast>> = Mutex::new(Vec::new());

fn lock() -> std::sync::MutexGuard<'static, Vec<Toast>> {
    TOASTS.lock().unwrap_or_else(|e| e.into_inner())
}

/// 投喂一条提示。完全相同的文案在 1 秒内重复出现时只刷新、不新增，
/// 避免同一操作被连点刷出 3 条一模一样的卡。
pub fn push(text: impl Into<String>, kind: Kind) {
    let text = text.into();
    let now = Instant::now();
    let mut q = lock();
    if let Some(last) = q.last_mut() {
        if last.text == text && now.duration_since(last.born) < Duration::from_secs(1) {
            last.born = now;
            return;
        }
    }
    q.push(Toast {
        text,
        kind,
        born: now,
        secs: kind.secs(),
    });
    while q.len() > 3 {
        q.remove(0);
    }
}

pub fn plain(text: impl Into<String>) {
    push(text, Kind::Plain);
}
pub fn info(text: impl Into<String>) {
    push(text, Kind::Info);
}
pub fn success(text: impl Into<String>) {
    push(text, Kind::Success);
}
pub fn error(text: impl Into<String>) {
    push(text, Kind::Error);
}

/// 在 `App::update` 末尾调用：右下角绘制，向上堆叠，到期自动消失。
pub fn show(ctx: &egui::Context) {
    let now = Instant::now();
    {
        let mut q = lock();
        q.retain(|t| now.duration_since(t.born).as_secs_f32() < t.secs);
        if q.is_empty() {
            return;
        }
    }
    // 快照：队列顺序是旧→新，绘制时从下往上排，最新的贴右下角。
    // 同时带上 age / secs 供入场、淡出动画使用。
    let items: Vec<(String, Kind, f32, f32)> = lock()
        .iter()
        .map(|t| {
            let age = now.duration_since(t.born).as_secs_f32();
            (t.text.clone(), t.kind, age, t.secs)
        })
        .collect();

    const WIDTH: f32 = 320.0;
    const H: f32 = 62.0;
    const GAP: f32 = 9.0;

    egui::Area::new(Id::new("c01-toast-layer"))
        .anchor(Align2::RIGHT_BOTTOM, Vec2::new(-18.0, -16.0))
        .interactable(false)
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            ui.set_width(WIDTH);
            // 从下往上：先画旧的（在上），最后画新的（贴底）。
            for (text, kind, age, secs) in &items {
                // 入场：220ms 淡入 + 上浮；出场：最后 14% 寿命淡出。
                let t_in = (age / 0.22).clamp(0.0, 1.0);
                let ease = 1.0 - (1.0 - t_in).powi(3);
                let life = (1.0 - age / secs).clamp(0.0, 1.0);
                let alpha = t_in.min((life / 0.14).clamp(0.0, 1.0));
                let slide = (1.0 - ease) * 10.0;

                let (rect, _) = ui.allocate_exact_size(Vec2::new(WIDTH, H), Sense::hover());
                let rect = rect.translate(Vec2::new(0.0, slide));
                paint_card(ui, rect, *kind, text, alpha);
                ui.add_space(GAP);
            }
        });
    // 有入场/淡出动画时保持刷新，动画结束后降到低频省电。
    ctx.request_repaint_after(Duration::from_millis(50));
}

/// 画一张提示卡：投影 → 圆角底 → 左色条 → 图标徽标 → 标题/正文 → 外框。
fn paint_card(ui: &mut egui::Ui, rect: Rect, kind: Kind, text: &str, alpha: f32) {
    let p = ui.painter_at(rect);
    let s = kind.skin();

    // 柔和投影：远层淡、近层深，圆角贴合卡片。
    p.rect_filled(
        rect.translate(Vec2::new(0.0, 5.0)).shrink(5.0),
        Rounding::same(6.0),
        Color32::from_black_alpha((8.0 * alpha) as u8),
    );
    p.rect_filled(
        rect.translate(Vec2::new(0.0, 2.0)).shrink(2.0),
        Rounding::same(8.0),
        Color32::from_black_alpha((16.0 * alpha) as u8),
    );

    // 卡片底：圆角 + 75% 不透明填色。
    p.rect_filled(rect, Rounding::same(10.0), s.bg.gamma_multiply(alpha));

    // 左侧语义色竖条：内缩贴合圆角，上下留白。
    let bar = Rect::from_min_max(
        Pos2::new(rect.min.x + 3.0, rect.min.y + 11.0),
        Pos2::new(rect.min.x + 6.0, rect.max.y - 11.0),
    );
    p.rect_filled(bar, Rounding::same(1.5), s.accent.gamma_multiply(alpha));

    // 图标徽标：浅色圆底 + 语义图标。
    let ic = Pos2::new(rect.min.x + 34.0, rect.center().y);
    p.circle_filled(ic, 14.0, s.icon_bg.gamma_multiply(alpha));
    (s.icon)(&p, ic, 15.0, s.accent.gamma_multiply(alpha));

    // 文字区：标题（语义，粗）+ 正文（内容，常规），共用同一左边线。
    let tx = rect.min.x + 58.0;
    let title_cy = rect.min.y + 23.0;
    let body_cy = rect.min.y + 43.0;
    widgets::draw_text_centered_y(
        &p,
        tx,
        title_cy,
        kind.title(),
        t::bold(12.5),
        s.title.gamma_multiply(alpha),
    );
    // 正文过长时尾部省略，走同一绘制函数，避免省略版与正常版行高不一致。
    let body_font = widgets::Txt::Label.font();
    let body = widgets::ellipsize_tail(&p, text, &body_font, rect.width() - 58.0 - 12.0);
    widgets::draw_text_centered_y(
        &p,
        tx,
        body_cy,
        &body,
        body_font,
        s.body.gamma_multiply(alpha),
    );

    // 外圈深色细边框：内缩 0.5px 与全站卡片一致，避免顶边被切。
    p.rect_stroke(
        rect.shrink(0.5),
        Rounding::same(9.5),
        Stroke::new(1.0_f32, s.border.gamma_multiply(alpha)),
    );
}
