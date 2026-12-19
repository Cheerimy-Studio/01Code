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
//!
//! 堆叠完全自己算：每张卡的位置由「槽位」决定（0 = 贴底，向上递增），
//! 不依赖 egui 的逐项布局。槽位用指数平滑追踪目标值 → 新提示滑入、
//! 旧的被顶上、第 4 条挤出时旧卡淡出而不是瞬间消失；所有绘制用 Area 的
//! 父 painter，动画位移与投影不会被单卡裁剪吃掉。

use crate::{theme as t, widgets};
use eframe::egui::{self, Align2, Color32, Id, Painter, Pos2, Rect, Rounding, Sense, Stroke, Vec2};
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
    icon: crate::icons::Icon,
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
                icon: crate::icons::Icon::Sparkle,
            },
            Kind::Info => Skin {
                accent: t::SKY,
                bg: bg(0xF4, 0xF7, 0xFF),
                border: Color32::from_rgb(0xB9, 0xC8, 0xF0),
                title: t::SKY_BUBBLE_TX,
                body: t::TEXT2,
                icon_bg: Color32::from_rgb(0xE4, 0xEB, 0xFD),
                icon: crate::icons::Icon::Clock,
            },
            Kind::Success => Skin {
                accent: t::GRN,
                bg: bg(0xF2, 0xFB, 0xF7),
                border: Color32::from_rgb(0xA7, 0xE3, 0xC8),
                title: t::GRN_CHIP_TX,
                body: t::TEXT2,
                icon_bg: t::GRN_CHIP_BG,
                icon: crate::icons::Icon::Check,
            },
            Kind::Error => Skin {
                accent: t::DEL_TX,
                bg: bg(0xFE, 0xF3, 0xF3),
                border: Color32::from_rgb(0xE8, 0xBE, 0xBE),
                title: t::DEL_TX,
                body: t::TEXT2,
                icon_bg: Color32::from_rgb(0xFB, 0xE1, 0xE1),
                icon: crate::icons::Icon::Warning,
            },
        }
    }
}

/// 卡片与相邻卡片的几何常量。
const WIDTH: f32 = 320.0;
const HEIGHT: f32 = 62.0;
const GAP: f32 = 9.0;
const SLOT_STEP: f32 = HEIGHT + GAP;
/// 同一时间最多显示 3 条。
const MAX_VISIBLE: usize = 3;
/// 槽位总数 = 3 条在显 + 1 条离场淡出，保证溢出时旧卡有地方淡出而不被裁掉。
const MAX_SLOTS: usize = 4;
/// 入场动画时长（淡入 + 上浮）。
const ENTER_SECS: f32 = 0.22;
/// 自然到期前的淡出时长。
const FADE_SECS: f32 = 0.32;
/// 被挤出（超过 3 条）时的离场淡出时长。
const LEAVE_SECS: f32 = 0.16;

pub struct Toast {
    pub text: String,
    pub kind: Kind,
    /// 入场动画起点（去重刷新不重置，避免闪一下）。
    born: Instant,
    /// 寿命计时起点（同文案去重时刷新）。
    ttl_start: Instant,
    secs: f32,
    /// 超过 3 条被挤出时记录离场时刻，淡出后再移除。
    leaving: Option<Instant>,
    /// 当前槽位（0 = 贴底，向上递增），用于平滑重排。
    slot: Option<f32>,
}

/// 全局队列：最多 4 条（3 在显 + 1 淡出）。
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
    // 去重不只看队尾：队尾可能正好是刚进入离场淡出的旧卡，此时同一文案
    // 仍应刷新仍在显示 / 刚到期的那一条，而不是又叠一张新卡。
    if let Some(hit) = q
        .iter_mut()
        .rev()
        .find(|t| t.text == text && t.leaving.is_none())
    {
        if now.saturating_duration_since(hit.ttl_start) < Duration::from_secs(1) {
            hit.ttl_start = now;
            hit.kind = kind;
            hit.secs = kind.secs();
            return;
        }
    }
    q.push(Toast {
        text,
        kind,
        born: now,
        ttl_start: now,
        secs: kind.secs(),
        leaving: None,
        slot: None,
    });
    // 超出的最旧一条转入离场（淡出后移除），而不是直接从列表里消失。
    while q.iter().filter(|t| t.leaving.is_none()).count() > MAX_VISIBLE {
        let Some(i) = q.iter().position(|t| t.leaving.is_none()) else {
            break;
        };
        q[i].leaving = Some(now);
    }
    // 硬上限：极端高频投喂时先清掉离场项，保持总槽位不溢出。
    while q.len() > MAX_SLOTS {
        let victim = q.iter().position(|t| t.leaving.is_some()).unwrap_or(0);
        q.remove(victim);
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
    let dt = ctx.input(|i| i.stable_dt).clamp(0.0, 0.05);

    // 一次加锁内完成：清理 → 推进槽位 → 生成快照，避免两次加锁之间的竞态。
    let mut animating = false;
    let items: Vec<(String, Kind, f32, f32)> = {
        let mut q = lock();
        q.retain(|t| {
            if let Some(lv) = t.leaving {
                now.saturating_duration_since(lv).as_secs_f32() < LEAVE_SECS
            } else {
                now.saturating_duration_since(t.ttl_start).as_secs_f32() < t.secs
            }
        });
        let n = q.len();
        for (i, t) in q.iter_mut().enumerate() {
            // 目标是「旧的最上、最新贴底」：Vec 顺序旧→新，槽位 n-1-i。
            let target = (n - 1 - i) as f32;
            // 新卡从略低于目标槽位的位置滑入。
            let cur = *t.slot.get_or_insert(target - 0.30);
            let k = 1.0 - (-dt * 22.0).exp();
            let next = cur + (target - cur) * k;
            t.slot = Some(next);
            if (target - next).abs() > 0.002 {
                animating = true;
            }
            if now.saturating_duration_since(t.born).as_secs_f32() < ENTER_SECS {
                animating = true;
            }
            if t.leaving.is_some() {
                animating = true;
            } else {
                let left = t.secs - now.saturating_duration_since(t.ttl_start).as_secs_f32();
                if left < FADE_SECS {
                    animating = true;
                }
            }
        }
        q.iter()
            .map(|t| {
                let age = now.saturating_duration_since(t.born).as_secs_f32();
                let enter = (age / ENTER_SECS).clamp(0.0, 1.0);
                let ease = 1.0 - (1.0 - enter).powi(3);
                let life = (1.0
                    - now.saturating_duration_since(t.ttl_start).as_secs_f32() / t.secs.max(0.050))
                .clamp(0.0, 1.0);
                let fade = if let Some(lv) = t.leaving {
                    (1.0 - now.saturating_duration_since(lv).as_secs_f32() / LEAVE_SECS)
                        .clamp(0.0, 1.0)
                } else {
                    (life * t.secs / FADE_SECS).clamp(0.0, 1.0)
                };
                (
                    t.text.clone(),
                    t.kind,
                    ease.min(fade),
                    t.slot.unwrap_or(0.0),
                )
            })
            .collect()
    };
    if items.is_empty() {
        return;
    }

    // 固定 MAX_SLOTS 个槽位的高度，锚在右下角；卡片从容器底边往上排，
    // 位置完全由槽位决定，和 egui 的布局间距无关。
    const TOTAL_H: f32 = MAX_SLOTS as f32 * HEIGHT + (MAX_SLOTS as f32 - 1.0) * GAP;

    egui::Area::new(Id::new("c01-toast-layer"))
        .anchor(Align2::RIGHT_BOTTOM, Vec2::new(-18.0, -16.0))
        .interactable(false)
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            ui.set_width(WIDTH);
            let (area_rect, _) = ui.allocate_exact_size(Vec2::new(WIDTH, TOTAL_H), Sense::hover());
            // 用 Area 的父 painter：动画位移 / 投影不会被单张卡的分配区裁剪。
            let p = ui.painter();
            for (text, kind, alpha, slot) in &items {
                if *alpha <= 0.002 {
                    continue;
                }
                let top = area_rect.bottom() - HEIGHT - slot * SLOT_STEP;
                let rect =
                    Rect::from_min_size(Pos2::new(area_rect.left(), top), Vec2::new(WIDTH, HEIGHT));
                paint_card(p, rect, *kind, text, *alpha);
            }
        });

    ctx.request_repaint_after(Duration::from_millis(if animating { 16 } else { 60 }));
}

/// 画一张提示卡：投影 → 圆角底 → 左色条 → 图标徽标 → 标题/正文 → 外框。
fn paint_card(p: &Painter, rect: Rect, kind: Kind, text: &str, alpha: f32) {
    let s = kind.skin();
    let shade = |base: f32| -> u8 { (base * alpha).round().clamp(0.0, 255.0) as u8 };
    let tint = |c: Color32| c.gamma_multiply(alpha);

    // 柔和投影：远层淡、近层深，圆角贴合卡片。
    p.rect_filled(
        rect.translate(Vec2::new(0.0, 5.0)).shrink(5.0),
        Rounding::same(6.0),
        Color32::from_black_alpha(shade(8.0)),
    );
    p.rect_filled(
        rect.translate(Vec2::new(0.0, 2.0)).shrink(2.0),
        Rounding::same(8.0),
        Color32::from_black_alpha(shade(16.0)),
    );

    // 卡片底：圆角 + 75% 不透明填色。
    p.rect_filled(rect, Rounding::same(10.0), tint(s.bg));

    // 左侧语义色竖条：内缩贴合圆角，上下留白。
    let bar = Rect::from_min_max(
        Pos2::new(rect.min.x + 3.0, rect.min.y + 11.0),
        Pos2::new(rect.min.x + 6.0, rect.max.y - 11.0),
    );
    p.rect_filled(bar, Rounding::same(1.5), tint(s.accent));

    // 图标徽标：浅色圆底 + 语义图标。
    let ic = Pos2::new(rect.min.x + 34.0, rect.center().y);
    p.circle_filled(ic, 14.0, tint(s.icon_bg));
    crate::icons::paint_icon(p, s.icon, ic, 15.0, tint(s.accent));

    // 文字区：标题（语义，粗）+ 正文（内容，常规），共用同一左边线。
    let tx = rect.min.x + 58.0;
    let title_cy = rect.min.y + 23.0;
    let body_cy = rect.min.y + 43.0;
    widgets::draw_text_centered_y(p, tx, title_cy, kind.title(), t::bold(12.5), tint(s.title));
    // 正文过长时尾部省略，走同一绘制函数，避免省略版与正常版行高不一致。
    let body_font = widgets::Txt::Label.font();
    let body = widgets::ellipsize_tail(p, text, &body_font, rect.width() - 58.0 - 12.0);
    widgets::draw_text_centered_y(p, tx, body_cy, &body, body_font, tint(s.body));

    // 外圈深色细边框：内缩 0.5px 与全站卡片一致，避免顶边被切。
    p.rect_stroke(
        rect.shrink(0.5),
        Rounding::same(9.5),
        Stroke::new(1.0_f32, tint(s.border)),
    );
}
