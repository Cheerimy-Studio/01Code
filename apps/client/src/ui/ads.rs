use crate::{
    icons,
    model::{Model, Page},
    theme as t,
};
use eframe::egui::{
    self, Align2, Color32, Pos2, Rect, RichText, Rounding, Sense, Shape, Stroke, TextureHandle,
    Vec2,
};

use crate::widgets::Txt;

fn parse_hex(raw: &str) -> Option<Color32> {
    let s = raw.trim().trim_start_matches('#');
    if s.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(s, 16).ok()?;
    Some(Color32::from_rgb(
        ((v >> 16) & 0xff) as u8,
        ((v >> 8) & 0xff) as u8,
        (v & 0xff) as u8,
    ))
}

fn accent_of(ad: &crate::ads::Ad) -> Color32 {
    parse_hex(&ad.accent).unwrap_or(t::ACCENT)
}

fn soft(accent: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), alpha)
}

/// 顶部主色短线：两端留白，避免盖住窗口圆角。
fn accent_rule(p: &egui::Painter, rect: Rect, accent: Color32) {
    let y = rect.center().y;
    let r = Rect::from_min_max(
        Pos2::new(rect.left() + 14.0, y - 2.0),
        Pos2::new(rect.right() - 14.0, y + 2.0),
    );
    p.rect_filled(r, Rounding::same(2.0), accent);
}

fn badge_text(ad: &crate::ads::Ad) -> &str {
    let s = ad.badge.trim();
    if s.is_empty() {
        "推荐"
    } else {
        s
    }
}

fn cta_text(ad: &crate::ads::Ad) -> &str {
    if ad.url.trim().is_empty() {
        "知道了"
    } else {
        let s = ad.cta.trim();
        if s.is_empty() {
            "了解详情"
        } else {
            s
        }
    }
}

fn open_url(ad: &crate::ads::Ad) -> bool {
    if ad.url.trim().is_empty() {
        return true;
    }
    if let Ok(url) = reqwest::Url::parse(ad.url.trim()) {
        if matches!(url.scheme(), "http" | "https") {
            let _ = open::that(url.as_str());
            return true;
        }
    }
    false
}

fn close_button(ui: &mut egui::Ui) -> bool {
    ui.add(
        egui::Button::new(RichText::new("×").size(Txt::Title.size()).color(t::FAINT))
            .frame(false)
            .min_size(Vec2::new(24.0, 24.0)),
    )
    .clicked()
}

fn cta_button(ui: &mut egui::Ui, ad: &crate::ads::Ad, accent: Color32, width: f32) -> bool {
    ui.add_sized(
        [width, 38.0],
        egui::Button::new(
            RichText::new(cta_text(ad))
                .size(Txt::Body.size())
                .color(Color32::WHITE),
        )
        .fill(accent)
        .rounding(10.0),
    )
    .clicked()
}

fn image_height(ad: &crate::ads::Ad) -> f32 {
    let base = match ad.image_ratio.as_str() {
        "square" => 190.0,
        "banner" => 96.0,
        _ => 170.0,
    };
    if ad.layout == "compact" {
        base * 0.62
    } else {
        base
    }
}

/// 以 cover 方式裁剪图片，填满指定尺寸且不拉伸。
fn cover_image(ui: &mut egui::Ui, tex: &TextureHandle, width: f32, height: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let [tw, th] = tex.size();
    let tw = tw.max(1) as f32;
    let th = th.max(1) as f32;
    let scale = (width / tw).max(height / th);
    let uv_w = (width / (tw * scale)).clamp(0.0, 1.0);
    let uv_h = (height / (th * scale)).clamp(0.0, 1.0);
    let u0 = (1.0 - uv_w) * 0.5;
    let v0 = (1.0 - uv_h) * 0.5;
    let uv = Rect::from_min_max(Pos2::new(u0, v0), Pos2::new(1.0 - u0, 1.0 - v0));
    crate::widgets::clip_at(ui, rect).image(tex.id(), rect, uv, Color32::WHITE);
    crate::widgets::stroke_rect(&crate::widgets::clip_at(ui, rect), rect, 9.0, t::BORDER);
}

fn from_label(ui: &mut egui::Ui) {
    let (r, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
    icons::sparkle(&crate::widgets::clip_at(ui, r), r.center(), 12.0, t::FAINT);
    ui.label(
        RichText::new("来自言灵中转")
            .size(Txt::Badge.size())
            .color(t::FAINT),
    );
}

/// 居中弹窗：保留品牌感，同时把正文和按钮层级拉开。
pub fn show_modal(ctx: &egui::Context, model: &mut Model) {
    let Some(ad) = model.ads.current.clone() else {
        model.modal = None;
        return;
    };
    if ad.placement != "modal" {
        model.modal = None;
        return;
    }
    model.ads.mark_shown();
    let image = model.ads.image_texture(&ad);
    let screen = ctx.screen_rect().size();
    let width = (screen.x - 80.0).clamp(320.0, 560.0);
    let mut open = true;
    let mut close = false;
    let accent = accent_of(&ad);
    let accent_soft = soft(accent, 22);
    egui::Window::new("ad-window")
        .open(&mut open)
        .title_bar(false)
        .frame(
            egui::Frame::window(&ctx.style())
                .fill(t::WHITE)
                .rounding(20.0)
                .shadow(egui::epaint::Shadow {
                    offset: Vec2::new(0.0, 14.0),
                    blur: 40.0,
                    spread: 0.0,
                    color: Color32::from_rgba_unmultiplied(15, 23, 42, 44),
                })
                .inner_margin(0.0),
        )
        .collapsible(false)
        .resizable(false)
        .default_width(width)
        .max_width(width)
        .max_height((screen.y - 120.0).max(240.0))
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .constrain_to(ctx.screen_rect())
        .show(ctx, |ui| {
            let anim =
                ui.ctx()
                    .animate_value_with_time(egui::Id::new(("ad-anim", &ad.id)), 1.0, 0.22);
            ui.set_opacity(anim.clamp(0.0, 1.0));
            let (bar, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 14.0), Sense::hover());
            accent_rule(&crate::widgets::clip_at(ui, bar), bar, accent);
            egui::Frame::none()
                .inner_margin(egui::Margin::symmetric(22.0, 16.0))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let font = Txt::Micro.font();
                        let badge = badge_text(&ad);
                        let w = ui
                            .painter()
                            .layout_no_wrap(badge.to_string(), font.clone(), accent)
                            .size()
                            .x
                            + 20.0;
                        let (r, _) = ui.allocate_exact_size(Vec2::new(w, 22.0), Sense::hover());
                        let p = crate::widgets::clip_at(ui, r);
                        p.add(Shape::rect_filled(r, Rounding::same(11.0), accent_soft));
                        crate::widgets::text_in_rect(
                            &p,
                            r,
                            badge,
                            font,
                            accent,
                            crate::widgets::TextAlign::Center,
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if close_button(ui) {
                                close = true;
                            }
                        });
                    });
                    if ad.layout != "text" {
                        if let Some(tex) = &image {
                            ui.add_space(8.0);
                            ui.vertical_centered(|ui| {
                                ui.add(
                                    egui::Image::new(tex)
                                        .max_width(ui.available_width())
                                        .max_height(image_height(&ad))
                                        .rounding(10.0),
                                );
                            });
                        }
                    }
                    ui.add_space(10.0);
                    ui.label(
                        RichText::new(if ad.title.trim().is_empty() {
                            "来自言灵中转"
                        } else {
                            ad.title.trim()
                        })
                        .size(Txt::Display.size())
                        .color(t::TEXT)
                        .strong(),
                    );
                    if !ad.body.trim().is_empty() {
                        ui.add_space(8.0);
                        egui::ScrollArea::vertical()
                            .id_source(("ad-body", &ad.id))
                            .max_height(230.0)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(ad.body.trim())
                                        .size(Txt::Section.size())
                                        .color(t::TEXT2),
                                );
                            });
                    }
                    ui.add_space(16.0);
                    ui.horizontal(|ui| {
                        if cta_button(ui, &ad, accent, 160.0) {
                            model.ads.report_click();
                            if open_url(&ad) {
                                close = true;
                            }
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            from_label(ui);
                        });
                    });
                });
        });
    ctx.move_to_top(egui::LayerId::new(
        egui::Order::Middle,
        egui::Id::new("ad-window"),
    ));
    if close || !open || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        model.ads.dismiss();
        model.modal = None;
    }
}

/// 右下角卡片：不遮挡对话，适合轻量提醒。自动收起由服务端 dismiss_secs 控制。
pub fn show_corner(ctx: &egui::Context, model: &mut Model) {
    if model.page != Page::Chat || model.is_busy() || model.modal.is_some() {
        return;
    }
    let Some(ad) = model.ads.current.clone() else {
        return;
    };
    if ad.placement != "corner" {
        return;
    }
    if model.ads.should_auto_close() {
        model.ads.close();
        return;
    }
    model.ads.mark_shown();
    let image = model.ads.image_texture(&ad);
    let accent = accent_of(&ad);
    let accent_soft = soft(accent, 22);
    let mut close = false;
    let screen = ctx.screen_rect();
    let width = screen.width().min(360.0) - 32.0;
    egui::Area::new(egui::Id::new(("ad-corner", &ad.id)))
        .order(egui::Order::Foreground)
        .anchor(Align2::RIGHT_BOTTOM, Vec2::new(-18.0, -14.0))
        .show(ctx, |ui| {
            let anim = ui.ctx().animate_value_with_time(
                egui::Id::new(("ad-corner-anim", &ad.id)),
                1.0,
                0.20,
            );
            ui.set_opacity(anim.clamp(0.0, 1.0));
            egui::Frame::window(&ctx.style())
                .fill(t::WHITE)
                .rounding(14.0)
                .shadow(egui::epaint::Shadow {
                    offset: Vec2::new(0.0, 10.0),
                    blur: 30.0,
                    spread: 0.0,
                    color: Color32::from_rgba_unmultiplied(15, 23, 42, 38),
                })
                .inner_margin(0.0)
                .show(ui, |ui| {
                    ui.set_width(width.max(280.0));
                    let (bar, _) = ui
                        .allocate_exact_size(Vec2::new(ui.available_width(), 11.0), Sense::hover());
                    accent_rule(&crate::widgets::clip_at(ui, bar), bar, accent);
                    egui::Frame::none()
                        .inner_margin(egui::Margin::symmetric(16.0, 12.0))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                let font = Txt::Micro.font();
                                let badge = badge_text(&ad);
                                let w = ui
                                    .painter()
                                    .layout_no_wrap(badge.to_string(), font.clone(), accent)
                                    .size()
                                    .x
                                    + 18.0;
                                let (r, _) =
                                    ui.allocate_exact_size(Vec2::new(w, 20.0), Sense::hover());
                                let p = crate::widgets::clip_at(ui, r);
                                p.add(Shape::rect_filled(r, Rounding::same(10.0), accent_soft));
                                crate::widgets::text_in_rect(
                                    &p,
                                    r,
                                    badge,
                                    font,
                                    accent,
                                    crate::widgets::TextAlign::Center,
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if close_button(ui) {
                                            close = true;
                                        }
                                    },
                                );
                            });
                            if ad.layout != "text" {
                                if let Some(tex) = &image {
                                    ui.add_space(6.0);
                                    let w = ui.available_width();
                                    cover_image(ui, tex, w, (image_height(&ad) * 0.56).min(112.0));
                                }
                            }
                            ui.add_space(7.0);
                            ui.label(
                                RichText::new(ad.title.trim())
                                    .size(Txt::Title.size())
                                    .color(t::TEXT)
                                    .strong(),
                            );
                            if !ad.body.trim().is_empty() {
                                ui.add_space(4.0);
                                let body: String = ad.body.trim().chars().take(180).collect();
                                ui.label(
                                    RichText::new(body)
                                        .size(Txt::Caption.size())
                                        .color(t::TEXT2),
                                );
                            }
                            ui.add_space(10.0);
                            ui.horizontal(|ui| {
                                if cta_button(ui, &ad, accent, 116.0) {
                                    model.ads.report_click();
                                    if open_url(&ad) {
                                        close = true;
                                    }
                                }
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    from_label,
                                );
                            });
                        });
                });
        });
    if close {
        model.ads.dismiss();
    }
}

/// 对话内广告：inline 放在会话末尾，tool 由 chat.rs 插在最后一个工具调用下方。
/// 返回 (是否关闭, 是否点击 CTA)，由调用方统一更新 AdsState（避免借用冲突）。
pub fn draw_inline(
    ui: &mut egui::Ui,
    ad: &crate::ads::Ad,
    image: Option<&TextureHandle>,
) -> (bool, bool) {
    let accent = accent_of(ad);
    let accent_soft = soft(accent, 20);
    let mut close = false;
    let mut cta_clicked = false;
    let card = egui::Frame::none()
        .fill(t::WHITE)
        .stroke(Stroke::new(1.0_f32, t::BORDER))
        .rounding(Rounding::same(11.0))
        .inner_margin(egui::Margin::symmetric(16.0, 11.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let font = Txt::Badge.font();
                let badge = badge_text(ad);
                let w = ui
                    .painter()
                    .layout_no_wrap(badge.to_string(), font.clone(), accent)
                    .size()
                    .x
                    + 16.0;
                let (r, _) = ui.allocate_exact_size(Vec2::new(w, 19.0), Sense::hover());
                let p = crate::widgets::clip_at(ui, r);
                p.add(Shape::rect_filled(r, Rounding::same(9.0), accent_soft));
                crate::widgets::text_in_rect(
                    &p,
                    r,
                    badge,
                    font,
                    accent,
                    crate::widgets::TextAlign::Center,
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new(ad.title.trim())
                        .size(Txt::Body.size())
                        .color(t::TEXT)
                        .strong(),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if close_button(ui) {
                        close = true;
                    }
                });
            });
            if ad.layout != "text" {
                if let Some(tex) = image {
                    ui.add_space(4.0);
                    let w = ui.available_width();
                    cover_image(ui, tex, w, (image_height(ad) * 0.48).min(86.0));
                }
            }
            if !ad.body.trim().is_empty() {
                ui.add_space(3.0);
                let body: String = ad.body.trim().chars().take(220).collect();
                ui.label(
                    RichText::new(body)
                        .size(Txt::Caption.size())
                        .color(t::TEXT2),
                );
            }
            ui.add_space(7.0);
            ui.horizontal(|ui| {
                let label = cta_text(ad);
                let resp = ui.add(
                    egui::Button::new(RichText::new(label).size(Txt::Caption.size()).color(accent))
                        .frame(false),
                );
                if resp.clicked() {
                    cta_clicked = true;
                    if open_url(ad) {
                        close = true;
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    from_label(ui);
                });
            });
        });
    // 左侧主色条：在卡片内沿补一条 3px 的强调线
    let r = card.response.rect;
    let bar = Rect::from_min_max(
        Pos2::new(r.left() + 1.0, r.top() + 9.0),
        Pos2::new(r.left() + 4.0, r.bottom() - 9.0),
    );
    ui.painter().rect_filled(bar, Rounding::same(2.0), accent);
    ui.add_space(5.0);
    (close, cta_clicked)
}
