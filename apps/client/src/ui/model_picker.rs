use crate::widgets::{ellipsize_tail, PillStyle, Txt};
use crate::{icons, model::Model, settings::ModelMeta, theme as t, widgets};
use eframe::egui::{
    self, Align2, Color32, Pos2, Rect, RichText, Rounding, Sense, Shape, Stroke, Vec2,
};

/// 模型选择器的统一数据集：网关模型与已启用的插件通道。
/// 第三项是分组名，进入新分组时画一条小标题。
fn picker_rows(
    s: &crate::settings::SettingsState,
) -> Vec<(String, Option<ModelMeta>, Option<String>)> {
    let mut out: Vec<(String, Option<ModelMeta>, Option<String>)> = Vec::new();
    if s.key_configured {
        for id in &s.models {
            out.push((
                id.clone(),
                s.model_meta.get(id).cloned(),
                Some("服务模型".into()),
            ));
        }
    }
    for p in crate::plugins::list().into_iter().filter(|p| p.enabled) {
        let domain = p.domain().to_string();
        let Some(prov) = p.provider else { continue };
        for m in prov.models {
            out.push((
                format!("{}/{}", domain, m.id),
                Some(ModelMeta {
                    ctx: m.ctx,
                    free: m.free,
                    ..Default::default()
                }),
                Some(p.name.clone()),
            ));
        }
    }
    out
}

fn price_chip(p: &egui::Painter, right: f32, cy: f32, text: &str, fg: Color32, bg: Color32) -> f32 {
    let style = PillStyle::new(Txt::Badge.font(), bg, fg)
        .pad_x(5.5)
        .height(16.0);
    let w = PillStyle::width_for(p, text, &style);
    let r = Rect::from_center_size(Pos2::new(right - w / 2.0, cy), Vec2::new(w, style.height));
    PillStyle::paint(p, r, text, &style);
    w + 4.0
}

/// 底栏按父布局分配的宽度逐步收起强度和名称，保留同一个可点击入口。
fn picker_button(ui: &mut egui::Ui, current: &str, thinking: &str, open: bool) -> egui::Response {
    const LEFT: f32 = 10.0;
    const ARROW: f32 = 21.0;
    const GAP: f32 = 7.0;
    let font = Txt::Label.font();
    let measure = |text: &str| {
        ui.painter()
            .layout_no_wrap(text.into(), font.clone(), t::TEXT2)
            .size()
            .x
    };
    let available = ui.available_width();
    let name_room = available - LEFT - ARROW;
    let effort = measure(thinking) + GAP;
    let show_effort = name_room >= effort + 60.0;
    let compact = name_room < 36.0;
    let reserved = if show_effort { effort } else { 0.0 };
    let shown = ellipsize_tail(
        ui.painter(),
        current,
        &font,
        (name_room - reserved).min(320.0),
    );
    let width = if compact {
        28.0
    } else {
        (LEFT + measure(&shown) + reserved + ARROW).max(88.0)
    };
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(width.min(available), 28.0), Sense::click());
    let p = widgets::clip_at(ui, rect);
    if response.hovered() || open {
        p.rect_filled(rect, 9.0, t::HOVER);
    }
    if compact {
        icons::grid4(&p, rect.center(), 15.0, t::TEXT2);
    } else {
        let cy = rect.center().y;
        widgets::txt(&p, rect.left() + LEFT, cy, &shown, Txt::Label, t::TEXT2);
        if show_effort {
            widgets::txt_right(&p, rect.right() - ARROW, cy, thinking, Txt::Label, t::MUTED);
        }
        icons::chevron_down(&p, Pos2::new(rect.right() - 13.0, cy), 9.0, t::MUTED);
    }
    if !open && (!show_effort || shown != current) {
        response.on_hover_text(format!("{current} · {thinking}"))
    } else {
        response
    }
}

pub fn model_picker(ui: &mut egui::Ui, model: &mut Model) {
    if model.modal.is_some() {
        model.model_picker_open = false;
        return;
    }
    // 未连接时也不隐藏选择器：插件模型通道不需要网关凭据
    if !model.settings.key_configured && crate::plugins::model_ids().is_empty() {
        model.model_picker_open = false;
        let label = "连接服务";
        let text_w = ui
            .painter()
            .layout_no_wrap(label.into(), Txt::Label.font(), t::TEXT2)
            .size()
            .x;
        let width = (text_w + 40.0)
            .clamp(136.0, 220.0)
            .min(ui.available_width());
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 28.0), Sense::click());
        let p = crate::widgets::clip_at(ui, rect);
        let hover = resp.hovered();
        p.add(Shape::rect_filled(
            rect,
            Rounding::same(15.0),
            if hover { t::HOVER } else { t::WHITE },
        ));
        widgets::stroke_rect(&p, rect, 15.0, t::BORDER);
        let color = if hover { t::ACCENT_DEEP } else { t::TEXT2 };
        let resp = if text_w + 12.0 <= width {
            widgets::txt_center(
                &p,
                rect.center().x,
                rect.center().y,
                label,
                Txt::Label,
                color,
            );
            resp
        } else {
            icons::globe(&p, rect.center(), 15.0, color);
            resp.on_hover_text(label)
        };
        if resp.clicked() {
            model.settings.clear_status();
            model.modal = Some(crate::model::Modal::Settings);
        }
        return;
    }
    if std::mem::take(&mut model.open_model_picker) {
        model.model_picker_open = true;
        open_list(model);
    }
    let s = &model.settings;
    let current = display_name(&s.model).to_owned();
    let open = model.model_picker_open;
    let resp = picker_button(ui, &current, s.thinking_label(), open);
    let rect = resp.rect;
    if resp.clicked() {
        model.model_picker_open = !open;
        model.model_list_open = false;
        if !open && s.key_configured && s.models.is_empty() {
            model.settings.sync_models();
        }
    }

    let anim = ui.ctx().animate_value_with_time(
        egui::Id::new("composer-model-picker-anim"),
        if model.model_picker_open { 1.0 } else { 0.0 },
        0.16,
    );
    if anim <= 0.001 {
        return;
    }
    let screen = ui.ctx().screen_rect();
    let area = egui::Area::new(egui::Id::new("composer-model-picker"))
        .order(egui::Order::Foreground)
        .fixed_pos(rect.right_top() - Vec2::new(0.0, anim * 7.0))
        .pivot(Align2::RIGHT_BOTTOM)
        .constrain(true)
        .show(ui.ctx(), |ui| {
            ui.set_opacity(anim.clamp(0.0, 1.0));
            ui.set_enabled(model.model_picker_open);
            let frame = egui::Frame::popup(ui.style())
                .fill(t::WHITE)
                .stroke(Stroke::new(1.0_f32, t::BORDER))
                .rounding(Rounding::same(18.0))
                .inner_margin(egui::Margin::same(12.0));
            let margin = frame.total_margin().sum();
            let max_height = (rect.top() - screen.top() - margin.y - 16.0).clamp(0.0, 425.0);
            frame.show(ui, |ui| {
                ui.set_width((screen.width() - margin.x - 16.0).clamp(0.0, 350.0));
                ui.spacing_mut().item_spacing.y = 4.0;
                if model.model_list_open {
                    model_list(ui, model, max_height);
                } else {
                    effort_panel(ui, model, &current);
                }
            });
        });
    let popup_rect = area.response.rect.expand(4.0);
    if model.model_picker_open {
        if ui.ctx().input(|i| i.key_pressed(egui::Key::Escape)) {
            if model.model_list_open {
                model.model_list_open = false;
            } else {
                model.model_picker_open = false;
            }
        } else if ui.ctx().input(|i| i.pointer.any_click()) {
            if let Some(pos) = ui.ctx().input(|i| i.pointer.interact_pos()) {
                // 点击弹层和模型入口之外才关闭；滑块/标签/同步按钮不会关闭
                if !popup_rect.contains(pos) && !resp.rect.contains(pos) {
                    model.model_picker_open = false;
                }
            }
        }
    }
    if anim < 0.999 {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(16));
    }
}

fn display_name(id: &str) -> &str {
    if id.is_empty() {
        return "选择模型";
    }
    id.split_once('/').map_or(id, |(_, name)| name)
}

fn open_list(model: &mut Model) {
    model.model_list_open = true;
    model.model_picker_query.clear();
    model.model_picker_cursor = 0;
}

fn details(meta: &ModelMeta) -> String {
    let mut parts = Vec::new();
    if meta.ctx > 0 {
        parts.push(format!("{} 上下文", super::plugins::fmt_ctx_num(meta.ctx)));
    }
    if meta.out > 0 {
        parts.push(format!("{} 输出", super::plugins::fmt_ctx_num(meta.out)));
    }
    if meta.tps > 0 {
        parts.push(format!("约 {} tok/s", meta.tps));
    }
    parts.join(" · ")
}

fn effort_panel(ui: &mut egui::Ui, model: &mut Model, current: &str) {
    let s = &model.settings;
    let (row, change) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 55.0), Sense::click());
    let p = widgets::clip_at(ui, row);
    if change.hovered() {
        p.rect_filled(row, 11.0, t::PANEL);
    }
    let center = row.center();
    p.text(
        center - Vec2::new(0.0, 12.0),
        Align2::CENTER_CENTER,
        s.thinking_label(),
        t::bold(19.0),
        t::ACCENT_DEEP,
    );
    let name = ellipsize_tail(&p, current, &Txt::Label.font(), row.width() - 44.0);
    let bounds = p.text(
        center + Vec2::new(-7.0, 12.0),
        Align2::CENTER_CENTER,
        name,
        Txt::Label.font(),
        t::TEXT2,
    );
    let c = Pos2::new(bounds.right() + 9.0, bounds.center().y);
    p.add(Shape::line(
        vec![
            c + Vec2::new(-2.0, -3.5),
            c + Vec2::new(1.5, 0.0),
            c + Vec2::new(-2.0, 3.5),
        ],
        Stroke::new(1.4_f32, t::MUTED),
    ));
    let eff = crate::config::resolve_thinking(
        &crate::config::cached_thinking_templates(),
        &s.model,
        s.thinking_level as u64,
    );
    let hint = if eff.is_none() {
        Some("此模型自动控制思考强度".to_string())
    } else {
        s.model_meta
            .get(&s.model)
            .map(details)
            .filter(|s| !s.is_empty())
    };
    if let Some(hint) = hint {
        let (line, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 17.0), Sense::hover());
        let hint = ellipsize_tail(ui.painter(), &hint, &Txt::Micro.font(), line.width());
        widgets::txt_center(
            ui.painter(),
            line.center().x,
            line.center().y,
            &hint,
            Txt::Micro,
            t::MUTED,
        );
    }
    if change
        .on_hover_text(format!("选择模型 · {current}"))
        .clicked()
    {
        open_list(model);
    }
    ui.horizontal(|ui| {
        let (r, response) = ui.allocate_exact_size(
            Vec2::new(
                ui.available_width() - 39.0 - ui.spacing().item_spacing.x,
                42.0,
            ),
            Sense::click_and_drag(),
        );
        let track = r.shrink2(Vec2::new(0.0, 2.0));
        let travel = track.shrink2(Vec2::new(19.0, 0.0));
        let level =
            response
                .interact_pointer_pos()
                .map_or(model.settings.thinking_level.min(4), |pos| {
                    (((pos.x - travel.left()) / travel.width()).clamp(0.0, 1.0) * 4.0).round()
                        as usize
                });
        if response.clicked() || response.drag_stopped() {
            model.settings.set_thinking_level(level);
        } else if response.dragged() {
            model.settings.thinking_level = level;
        }
        let p = ui.painter();
        let cy = track.center().y;
        let at = |i: usize| Pos2::new(travel.left() + travel.width() * i as f32 / 4.0, cy);
        let knob = at(level);
        p.rect_filled(track, 19.0, t::HOVER);
        if level != 0 {
            p.rect_filled(
                Rect::from_min_max(track.min, Pos2::new(knob.x + 19.0, track.bottom())),
                19.0,
                t::ACCENT,
            );
        }
        for i in 0..=4 {
            p.circle_filled(at(i), 2.3, if i < level { t::WHITE } else { t::FAINT });
        }
        p.circle_filled(
            knob + Vec2::new(0.0, 1.5),
            17.0,
            Color32::from_black_alpha(24),
        );
        p.circle_filled(knob, 16.5, t::WHITE);
        p.circle_stroke(knob, 16.5, Stroke::new(1.0_f32, t::BORDER));
        let (button, list) = ui.allocate_exact_size(Vec2::splat(39.0), Sense::click());
        ui.painter().circle_filled(
            button.center(),
            19.5,
            if list.hovered() {
                t::ACCENT_SOFT
            } else {
                t::PANEL
            },
        );
        icons::grid4(ui.painter(), button.center(), 16.0, t::ACCENT_INK);
        if list.on_hover_text("浏览全部模型").clicked() {
            open_list(model);
        }
    });
}

fn model_list(ui: &mut egui::Ui, model: &mut Model, max_height: f32) {
    let rows = picker_rows(&model.settings);
    let top = ui.next_widget_position().y;
    ui.horizontal(|ui| {
        let (back, response) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
        icons::arrow_left(ui.painter(), back.center(), 15.0, t::TEXT2);
        if response.on_hover_text("返回思考强度").clicked() {
            model.model_list_open = false;
        }
        ui.label(RichText::new("选择模型").font(t::bold(15.0)).color(t::TEXT));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if model.settings.syncing_models {
                ui.add(egui::Spinner::new().size(14.0));
            } else if model.settings.key_configured {
                let (r, refresh) = ui.allocate_exact_size(Vec2::splat(25.0), Sense::click());
                icons::refresh(ui.painter(), r.center(), 14.0, t::MUTED);
                if refresh.on_hover_text("刷新服务模型").clicked() {
                    model.settings.sync_models();
                }
            }
            ui.label(
                RichText::new(format!("{} 个", rows.len()))
                    .size(Txt::Caption.size())
                    .color(t::MUTED),
            );
        });
    });
    let search = egui::Frame::none()
        .fill(t::PANEL)
        .rounding(10.0)
        .inner_margin(egui::Margin::symmetric(10.0, 6.0))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let (icon, _) = ui.allocate_exact_size(Vec2::splat(15.0), Sense::hover());
                icons::search(ui.painter(), icon.center(), 13.0, t::MUTED);
                ui.add(
                    egui::TextEdit::singleline(&mut model.model_picker_query)
                        .hint_text("搜索模型或提供方")
                        .desired_width(ui.available_width())
                        .frame(false),
                )
            })
            .inner
        })
        .inner;
    let q = model.model_picker_query.trim().to_lowercase();
    if search.changed() {
        model.model_picker_cursor = 0;
    }
    let rows = rows
        .into_iter()
        .filter(|(id, _, group)| {
            q.is_empty()
                || id.to_lowercase().contains(&q)
                || group
                    .as_deref()
                    .unwrap_or_default()
                    .to_lowercase()
                    .contains(&q)
        })
        .collect::<Vec<_>>();
    if rows.is_empty() {
        let msg = if !q.is_empty() {
            "没有匹配的模型"
        } else if model.settings.syncing_models {
            "正在同步模型…"
        } else {
            "暂无可用模型"
        };
        ui.vertical_centered(|ui| {
            ui.add_space(12.0);
            ui.label(msg);
            ui.add_space(12.0);
        });
        return;
    }
    let last = rows.len() - 1;
    model.model_picker_cursor = model.model_picker_cursor.min(last);
    let moved = search.has_focus()
        && ui.input(|i| i.key_pressed(egui::Key::ArrowDown) || i.key_pressed(egui::Key::ArrowUp));
    if moved {
        if ui.input(|i| i.key_pressed(egui::Key::ArrowDown)) {
            model.model_picker_cursor = (model.model_picker_cursor + 1).min(last);
        } else {
            model.model_picker_cursor = model.model_picker_cursor.saturating_sub(1);
        }
    }
    let enter = search.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    // 扣除标题和搜索框的实际高度，适应字体和间距变化。
    let header = ui.next_widget_position().y - top;
    egui::ScrollArea::vertical()
        .max_height((max_height - header).max(32.0))
        .min_scrolled_height(32.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            let mut group = None;
            for (idx, (id, meta, g)) in rows.into_iter().enumerate() {
                if g != group {
                    if let Some(name) = &g {
                        ui.add_space(3.0);
                        let name = ellipsize_tail(
                            ui.painter(),
                            name,
                            &Txt::Caption.font(),
                            ui.available_width() - 16.0,
                        );
                        ui.horizontal(|ui| {
                            ui.add_space(8.0);
                            ui.label(
                                RichText::new(name)
                                    .size(Txt::Caption.size())
                                    .color(t::MUTED),
                            );
                        });
                    }
                    group = g;
                }
                let selected = id == model.settings.model;
                let cursor = model.model_picker_cursor == idx;
                let (r, row) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 36.0), Sense::click());
                if cursor && (moved || search.changed()) {
                    row.scroll_to_me(Some(egui::Align::Center));
                }
                if !ui.is_rect_visible(r) && !(cursor && enter) {
                    continue;
                }
                if selected || row.hovered() || (cursor && search.has_focus()) {
                    ui.painter().rect_filled(
                        r,
                        9.0,
                        if selected { t::ACCENT_SOFT } else { t::PANEL },
                    );
                }
                let p = widgets::clip_at(ui, r);
                let cy = r.center().y;
                let mut right = r.right() - 9.0;
                if selected {
                    icons::check(&p, Pos2::new(right - 7.0, cy), 14.0, t::ACCENT_INK);
                    right -= 22.0;
                }
                let mut tooltip = id.clone();
                if let Some(m) = meta {
                    if m.free && m.paid {
                        right -=
                            price_chip(&p, right, cy, "混合", t::GOLD_CHIP_TX, t::GOLD_CHIP_BG);
                    } else if m.free {
                        right -= price_chip(&p, right, cy, "免费", t::GRN_CHIP_TX, t::GRN_CHIP_BG);
                    } else if m.paid {
                        right -= price_chip(&p, right, cy, "付费", t::MUTED, t::PANEL);
                    }
                    if m.ctx > 0 {
                        right -= widgets::txt_right(
                            &p,
                            right - 3.0,
                            cy,
                            &super::plugins::fmt_ctx_num(m.ctx),
                            Txt::Micro,
                            t::MUTED,
                        ) + 9.0;
                    }
                    let extra = details(&m);
                    if !extra.is_empty() {
                        tooltip.push('\n');
                        tooltip.push_str(&extra);
                    }
                }
                let name = ellipsize_tail(
                    &p,
                    display_name(&id),
                    &Txt::Label.font(),
                    right - r.left() - 15.0,
                );
                widgets::draw_text_centered_y(
                    &p,
                    r.left() + 10.0,
                    cy,
                    &name,
                    Txt::Label.font(),
                    if selected { t::ACCENT_INK } else { t::TEXT },
                );
                if row.on_hover_text(tooltip).clicked() || (cursor && enter) {
                    let old = std::mem::replace(&mut model.settings.model, id.clone());
                    if model.settings.save() {
                        model.ctx_limit = model.settings.context_limit(&id);
                        model.model_name = id;
                        model.model_list_open = false;
                    } else {
                        model.settings.model = old;
                        crate::ui::toast::info(&model.settings.status);
                    }
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picker_button_respects_toolbar_space_for_long_names() {
        let ctx = egui::Context::default();
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                for width in [28.0, 30.0, 66.0, 67.0, 88.0, 128.0, 160.0, 400.0] {
                    let (slot, _) = ui.allocate_exact_size(Vec2::new(width, 28.0), Sense::hover());
                    let mut bar =
                        ui.child_ui(slot, egui::Layout::right_to_left(egui::Align::Center));
                    let button =
                        picker_button(&mut bar, &"长名称/model-v2.0-".repeat(8), "最高", false);
                    assert!(
                        slot.expand(0.01).contains_rect(button.rect),
                        "{width}pt {:?}",
                        button.rect
                    );
                    assert!(button.rect.width() >= 28.0);
                }
            });
        });
    }
}
