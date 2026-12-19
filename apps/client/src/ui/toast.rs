//! 右下角信息提示（toast）。
//!
//! 统一替换散落在各面板底部的状态文字：同一时间最多显示 3 条，从右下角
//! 向上堆叠（新的在最下、旧的往上推）。方形卡、深色细边框、75% 不透明
//! 填色；颜色与停留时长按重要程度分档：
//!   - Plain  普通白（中性提示）3s
//!   - Info   蓝色（进行中/信息）3s
//!   - Success 绿色（成功）3s
//!   - Error  红色（错误）4.5s
//!
//! 队列放在全局静态里：面板回调、`PluginsState` 方法、后台线程都能投喂，
//! 绘制统一在 App::update 末尾调用 [`show`]，与页面无关，切页后依然可见。

use crate::{theme as t, widgets};
use eframe::egui::{self, Align2, Color32, Id, Rect, Rounding, Sense, Stroke, Vec2};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// 提示级别：决定颜色与停留时长。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// 普通白：中性提示
    Plain,
    /// 蓝：信息 / 进行中
    Info,
    /// 绿：成功
    Success,
    /// 红：错误
    Error,
}

impl Kind {
    /// 停留时长（秒）：错误更重要，多留一会儿。
    fn secs(self) -> f32 {
        match self {
            Kind::Plain | Kind::Info | Kind::Success => 3.0,
            Kind::Error => 4.5,
        }
    }

    /// (底色, 边框, 文字)。底色 75% 不透明、方形、深色外框。
    fn palette(self) -> (Color32, Color32, Color32) {
        let a = 191u8; // 0.75 * 255，预乘/非预乘由 fill 决定，这里用非预乘
        let bg = |r, g, b| Color32::from_rgba_unmultiplied(r, g, b, a);
        match self {
            Kind::Plain => (
                bg(0xFF, 0xFF, 0xFF),
                Color32::from_rgb(0x8A, 0x84, 0x78),
                t::TEXT,
            ),
            Kind::Info => (
                bg(0xEA, 0xF0, 0xFF),
                Color32::from_rgb(0x1E, 0x3A, 0x8A),
                Color32::from_rgb(0x1E, 0x3A, 0x8A),
            ),
            Kind::Success => (
                bg(0xE8, 0xFC, 0xF4),
                Color32::from_rgb(0x04, 0x78, 0x57),
                Color32::from_rgb(0x04, 0x78, 0x57),
            ),
            Kind::Error => (
                bg(0xFE, 0xEE, 0xEE),
                Color32::from_rgb(0x8E, 0x16, 0x16),
                Color32::from_rgb(0x8E, 0x16, 0x16),
            ),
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
    let items: Vec<(String, Kind, f32)> = lock()
        .iter()
        .map(|t| {
            let age = now.duration_since(t.born).as_secs_f32();
            (t.text.clone(), t.kind, (1.0 - age / t.secs).clamp(0.0, 1.0))
        })
        .collect();

    const WIDTH: f32 = 268.0;
    const H: f32 = 38.0;
    const GAP: f32 = 7.0;

    egui::Area::new(Id::new("c01-toast-layer"))
        .anchor(Align2::RIGHT_BOTTOM, Vec2::new(-16.0, -14.0))
        .interactable(false)
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            ui.set_width(WIDTH);
            // 从下往上：先画旧的（在上），最后画新的（贴底）。
            // 末尾 0.4s 用透明度做淡出，避免突然消失。
            for (text, kind, life) in &items {
                let fade = (life * 6.0).min(1.0);
                let (bg, border, fg) = kind.palette();
                let bg = bg.gamma_multiply(fade);
                let border = border.gamma_multiply(fade);
                let fg = fg.gamma_multiply(fade);
                let (rect, _) = ui.allocate_exact_size(Vec2::new(WIDTH, H), Sense::hover());
                paint_card(ui, rect, text, bg, border, fg);
                ui.add_space(GAP);
            }
        });
    ctx.request_repaint_after(Duration::from_millis(120));
}

fn paint_card(
    ui: &mut egui::Ui,
    rect: Rect,
    text: &str,
    bg: Color32,
    border: Color32,
    fg: Color32,
) {
    let p = ui.painter_at(rect);
    // 方形卡 + 深色小边框；描边内缩 0.5px 与全站卡片一致，避免顶边被切。
    p.rect(
        rect.shrink(0.5),
        Rounding::ZERO,
        bg,
        Stroke::new(1.0_f32, border),
    );
    widgets::txt_in(
        &p,
        rect.shrink2(Vec2::new(12.0, 0.0)),
        text,
        widgets::Txt::Label,
        fg,
        widgets::TextAlign::Left,
    );
}
