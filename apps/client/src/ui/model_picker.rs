use crate::{icons, model::Model, settings::ModelMeta, theme as t, widgets};
use eframe::egui::{
    self, Align2, Color32, FontId, Pos2, Rect, RichText, Rounding, Sense, Shape, Stroke, Vec2,
};

/// 模型选择器的统一数据集：官方网关模型 + 已启用插件的模型通道。
/// 第三项是分组名，进入新分组时画一条小标题。
use crate::widgets::Txt;

fn picker_rows(
    s: &crate::settings::SettingsState,
) -> Vec<(String, Option<ModelMeta>, Option<String>)> {
    let mut out: Vec<(String, Option<ModelMeta>, Option<String>)> = Vec::new();
    if s.key_configured {
        for id in &s.models {
            out.push((id.clone(), s.model_meta.get(id).cloned(), None));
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
    let font = Txt::Badge.font();
    let w = p
        .layout_no_wrap(text.to_string(), font.clone(), fg)
        .size()
        .x
        + 11.0;
    let r = Rect::from_min_max(Pos2::new(right - w, cy - 8.0), Pos2::new(right, cy + 8.0));
    let style = crate::widgets::PillStyle::new(font, bg, fg).rounding(8.0);
    crate::widgets::PillStyle::paint(p, r, text, &style);
    w + 4.0
}

/// 底栏模型名的宽度上限：窗口再宽也不超过它，
/// 免得模型名把输入框挤成一条。实际值取它与可用宽度的较小者。
const NAME_MAX_W: f32 = 320.0;

/// 按「完整名称不超限、超限则省略中段」测宽。
///
/// 之前用 `overflow_character` 让排版引擎在尾部加「…」，遇到
/// `z-ai/glm-4.6v-flash` 这类带连字符的名字会在连字符处断成两截再拼省略号，
/// 宽度还会随字体度量抖动；现在统一在字符级截断，省略号位置固定。
/// 不超限就原样返回，超限才截断——避免为短名字也构造一次 galley。
pub(crate) fn ellipsize_if_needed(
    p: &egui::Painter,
    text: &str,
    font: &FontId,
    max_w: f32,
) -> String {
    let full = p
        .layout_no_wrap(text.to_string(), font.clone(), t::TEXT2)
        .size()
        .x;
    if full <= max_w {
        text.to_string()
    } else {
        ellipsize(text, font, p, max_w)
    }
}

/// 在字符级截断并补「…」，宽度严格不超过 `max_w`。
fn ellipsize(text: &str, font: &FontId, p: &egui::Painter, max_w: f32) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut end = chars.len();
    while end > 0 {
        let mut s: String = chars[..end].iter().collect();
        s.push('…');
        if p.layout_no_wrap(s.clone(), font.clone(), t::TEXT2).size().x <= max_w {
            return s;
        }
        end -= 1;
    }
    "…".to_string()
}

pub fn model_picker(ui: &mut egui::Ui, model: &mut Model) {
    if model.modal.is_some() {
        model.model_picker_open = false;
        return;
    }
    // 未登录时也不隐藏选择器：插件模型通道不需要言灵账号
    if !model.settings.key_configured & crate::plugins::model_ids().is_empty() {
        model.model_picker_open = false;
        let label = concat!("登录", "多模型反代聚合前置网关");
        let font = Txt::Label.font();
        let text_w = ui
            .painter()
            .layout_no_wrap(label.into(), font.clone(), t::TEXT2)
            .size()
            .x;
        let width = (text_w + 40.0).clamp(136.0, 280.0);
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 28.0), Sense::click());
        let p = ui.painter_at(rect);
        let hover = resp.hovered();
        p.add(Shape::rect_filled(
            rect,
            Rounding::same(15.0),
            if hover { t::HOVER } else { t::WHITE },
        ));
        crate::widgets::stroke_rect(&p, rect, 15.0, t::BORDER);
        let color = if hover { t::ACCENT_DEEP } else { t::TEXT2 };
        let w = p
            .layout_no_wrap(label.to_string(), font.clone(), color)
            .size()
            .x;
        widgets::draw_text_centered_y(
            &p,
            rect.center().x - w * 0.5,
            rect.center().y,
            label,
            font,
            color,
        );
        if resp.clicked() {
            model.settings.clear_status();
            model.modal = Some(crate::model::Modal::Settings);
        }
        return;
    }
    if std::mem::take(&mut model.open_model_picker) {
        model.model_picker_open = true;
    }
    let s = &model.settings;
    // 插件模型只显示模型名，避免输入区出现 "zai/glm-4.7-flash" 这种内部命名
    let current = if s.model.is_empty() {
        "选择模型".to_string()
    } else if crate::plugins::is_gateway_model(&s.model) {
        // 网关模型去掉 `aicue/` 定义域，保留 `EAC/` 层级
        crate::plugins::gateway_display_name(&s.model).to_string()
    } else {
        s.model
            .split_once('/')
            .map(|(_, rest)| rest.to_string())
            .unwrap_or_else(|| s.model.clone())
    };
    // 两段用同一字号：混排大小字在 28px 行高里很难真正"对齐"，
    // 统一字号 + 同一基线是最稳的做法，也让「最高」不被当成副标题。
    let font = Txt::Label.font();
    let think_font = Txt::Label.font();
    let thinking = s.thinking_label().to_string();
    // 名称宽度按上限截断后再量：过去按全文宽度算 pill 宽度，
    // 长名字会把输入框的可用宽度一起压缩，或整体被 clamp 到 300 后仍显示「…」。
    let think_w = ui
        .painter()
        .layout_no_wrap(thinking.clone(), think_font.clone(), t::MUTED)
        .size()
        .x;
    // 名称可用宽度 = 当前行剩余空间 − 内边距 / 间隙 / 思考强度 / 箭头区。
    // 以前写死 168 且先截断再量宽，等于「按截断后的文字定宽」，长名永远
    // 显示到「…」为止（EAC/minimax-m3.1-fla… 就是这么来的）。
    // 宽度常量：左内边距 + 名称 + 间隙 + 思考强度 + 箭头区
    const LEFT_PAD: f32 = 10.0;
    const GAP: f32 = 7.0;
    // 箭头本体占 9pt、中心在 right-13，留 21 才不会和「最高」贴死
    const CHEVRON_ZONE: f32 = 21.0;
    let avail = ui.available_width();
    let name_room = (avail - LEFT_PAD - GAP - think_w - CHEVRON_ZONE - 8.0).clamp(60.0, NAME_MAX_W);
    let shown = ellipsize_if_needed(ui.painter(), &current, &font, name_room);
    let text_w = ui
        .painter()
        .layout_no_wrap(shown.clone(), font.clone(), t::TEXT2)
        .size()
        .x;
    // 不设上限：名称本身已经按可用宽度约束，这里再 clamp 只会把
    // 「最高」和箭头挤出去。下限 88 保证极短名字也有可点击面积。
    let width = (LEFT_PAD + text_w + GAP + think_w + CHEVRON_ZONE).max(88.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 28.0), Sense::click());
    let open = model.model_picker_open;
    let hover = resp.hovered() || open;
    let p = ui.painter_at(rect);
    if hover {
        p.add(Shape::rect_filled(rect, Rounding::same(9.0), t::HOVER));
    }
    // 名称贴左，思考强度紧跟其后（固定 7px 间隙），右侧给下拉箭头留 18px
    let name_x = rect.left() + LEFT_PAD;
    let think_x = rect.right() - CHEVRON_ZONE - think_w;
    // 两段文字共用同一条中线：用 galley 实测高度垂直居中，
    // 不用字号乘经验系数推算字形顶（那会让模型名比「最高」低 2~4px）。
    // 超长模型名用「…」省略，不再硬裁剪成半个字。
    // 与右侧「最高」用同一个绘制函数（draw_text_centered_y）：只要走同一套
    // 补偿，两段文字的墨迹中心就必然落在同一条线上。
    // 之前模型名用 clipped 版本，排版 job 的行盒高度与 no_wrap 略有差异，
    // 文字看起来比「最高」高 1px。
    let avail = (think_x - GAP - name_x).max(12.0);
    let shown_name = widgets::ellipsize_tail(&p, &shown, &font, avail);
    widgets::draw_text_centered_y(
        &p,
        name_x,
        rect.center().y,
        &shown_name,
        font.clone(),
        t::TEXT2,
    );
    // 「最高」与下拉箭头共用同一条上移后的中线：两者严格一起动，保证上下居中。
    // 线性箭头与方块字墨迹重心相对同排模型名略低，整体上移 0.3pt 才齐平。
    let right_cy = rect.center().y;
    widgets::draw_text_centered_y(&p, think_x, right_cy, &thinking, font, t::MUTED);
    icons::chevron_down(&p, Pos2::new(rect.right() - 13.0, right_cy), 9.0, t::MUTED);
    if resp.clicked() {
        if s.models.is_empty() && !s.syncing_models {
            model.settings.sync_models();
        }
        // 入口只负责打开；关闭由模型行、外部点击或 Esc 负责
        model.model_picker_open = true;
    }

    let anim = ui.ctx().animate_value_with_time(
        egui::Id::new("composer-model-picker-anim"),
        if model.model_picker_open { 1.0 } else { 0.0 },
        0.16,
    );
    if anim <= 0.001 {
        return;
    }
    let offset = (1.0 - anim) * 8.0;
    let area = egui::Area::new(egui::Id::new("composer-model-picker"))
        .order(egui::Order::Foreground)
        .fixed_pos(resp.rect.right_top() + Vec2::new(0.0, offset))
        .pivot(Align2::RIGHT_BOTTOM)
        .constrain(true)
        .show(ui.ctx(), |ui| {
            ui.set_opacity(anim.clamp(0.0, 1.0));
            egui::Frame::popup(ui.style())
                .fill(t::WHITE)
                .stroke(Stroke::new(1.0_f32, t::BORDER))
                .rounding(Rounding::same(12.0))
                .inner_margin(egui::Margin::same(8.0))
                .show(ui, |ui| {
                    ui.set_width(320.0);
                    ui.add_space(3.0);
                    // 标题区两行：网关名称 + 副标题；API 徽标与右侧数量都对齐第一行中线。
                    // 三处文字与徽标共用 `widgets` 的真实字形墨迹中线，不再出现
                    // 「标题靠上、徽标偏低」的半格错位。
                    let (head, _) = ui
                        .allocate_exact_size(Vec2::new(ui.available_width(), 34.0), Sense::hover());
                    let p = ui.painter_at(head);
                    let tx = head.left() + 8.0;
                    let title_cy = head.top() + 12.0;
                    let sub_cy = head.top() + 27.0;
                    let title_font = t::bold(Txt::Section.size());
                    let title_text = if model.settings.key_configured {
                        t::GATEWAY_NAME
                    } else {
                        "插件模型通道"
                    };
                    // 右侧给「N 个」预留固定宽度，标题过宽时尾部省略
                    let count_reserve = 48.0;
                    let badge_reserve = 44.0;
                    let max_title = (head.width() - 8.0 - badge_reserve - count_reserve).max(60.0);
                    let title_w = p
                        .layout_no_wrap(title_text.into(), title_font.clone(), t::TEXT)
                        .size()
                        .x;
                    let shown_title = if title_w > max_title {
                        // 字符级截断，不依赖裁剪矩形硬切半个字
                        let chars: Vec<char> = title_text.chars().collect();
                        let mut end = chars.len();
                        loop {
                            let mut s: String = chars[..end].iter().collect();
                            if end < chars.len() {
                                s.push('…');
                            }
                            if p.layout_no_wrap(s.clone(), title_font.clone(), t::TEXT)
                                .size()
                                .x
                                <= max_title
                                || end == 0
                            {
                                break s;
                            }
                            end -= 1;
                        }
                    } else {
                        title_text.to_string()
                    };
                    let drawn_w = widgets::draw_text_centered_y(
                        &p,
                        tx,
                        title_cy,
                        &shown_title,
                        title_font,
                        t::TEXT,
                    );
                    // 副标题紧贴名称下方，同左边线；与名称共用光学中线基准
                    widgets::draw_text_centered_y(
                        &p,
                        tx,
                        sub_cy,
                        t::GATEWAY_TAGLINE,
                        Txt::Micro.font(),
                        t::FAINT,
                    );
                    if model.settings.key_configured {
                        // API 徽标：走全站 PillStyle（描边内缩 + 文字光学居中），
                        // 几何中心直接取标题行中线 → 与网关名称严格同高。
                        let style = crate::widgets::PillStyle::new(
                            Txt::Badge.font(),
                            t::SELECTED,
                            t::ACCENT_INK,
                        )
                        .rounding(9.0)
                        .height(18.0)
                        .pad_x(7.0);
                        let bw = crate::widgets::PillStyle::width_for(&p, "API", &style);
                        let chip = egui::Rect::from_center_size(
                            Pos2::new(tx + drawn_w + 8.0 + bw * 0.5, title_cy),
                            Vec2::new(bw, style.height),
                        );
                        crate::widgets::PillStyle::paint(&p, chip, "API", &style);
                    }
                    let total_rows =
                        model.settings.models.len() + crate::plugins::model_ids().len();
                    if total_rows > 0 {
                        let font = Txt::Micro.font();
                        let txt = format!("{total_rows} 个");
                        let w = p
                            .layout_no_wrap(txt.clone(), font.clone(), t::FAINT)
                            .size()
                            .x;
                        widgets::draw_text_centered_y(
                            &p,
                            head.right() - 8.0 - w,
                            title_cy,
                            &txt,
                            font,
                            t::FAINT,
                        );
                    }
                    ui.add_space(4.0);
                    ui.separator();
                    ui.add_space(3.0);
                    ui.horizontal(|ui| {
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new("模型")
                                .size(Txt::Caption.size())
                                .color(t::FAINT),
                        );
                    });
                    ui.add_space(2.0);
                    let rows = picker_rows(&model.settings);
                    if rows.is_empty() {
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            if model.settings.syncing_models {
                                ui.add(egui::Spinner::new().size(14.0).color(t::MUTED));
                                ui.label(
                                    RichText::new("正在同步模型列表…")
                                        .size(Txt::Caption.size())
                                        .color(t::MUTED),
                                );
                            } else {
                                ui.label(
                                    RichText::new(if model.settings.key_configured {
                                        "暂无模型列表"
                                    } else {
                                        "未登录：可先用插件模型，或登录多模型反代聚合前置网关"
                                    })
                                    .size(Txt::Caption.size())
                                    .color(t::MUTED),
                                );
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new("同步")
                                                .size(Txt::Caption.size())
                                                .color(t::TEXT2),
                                        )
                                        .fill(t::WHITE)
                                        .stroke(Stroke::new(1.0_f32, t::BORDER))
                                        .rounding(7.0),
                                    )
                                    .clicked()
                                {
                                    model.settings.sync_models();
                                }
                            }
                        });
                    } else {
                        // 官方模型在前，插件通道按插件分组，选中判断统一
                        let mut group: Option<String> = None;
                        // 小窗口下给下方的思考强度留空间，避免弹层被裁切。
                        let list_h = if ui.ctx().screen_rect().height() < 700.0 {
                            210.0
                        } else {
                            300.0
                        };
                        egui::ScrollArea::vertical()
                            .max_height(list_h)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                for (id, meta, g) in rows {
                                    if g != group {
                                        if let Some(name) = &g {
                                            ui.add_space(3.0);
                                            ui.horizontal(|ui| {
                                                ui.add_space(10.0);
                                                ui.label(
                                                    RichText::new(name.clone())
                                                        .size(Txt::Micro.size())
                                                        .color(t::FAINT),
                                                );
                                            });
                                        }
                                        group = g;
                                    }
                                    let selected = id == model.settings.model;
                                    let (r, row) = ui.allocate_exact_size(
                                        Vec2::new(ui.available_width(), 29.0),
                                        Sense::click(),
                                    );
                                    if selected || row.hovered() {
                                        ui.painter().add(Shape::rect_filled(
                                            r,
                                            Rounding::same(8.0),
                                            if selected { t::ACCENT_SOFT } else { t::HOVER },
                                        ));
                                    }
                                    let pr = ui.painter_at(r);
                                    if selected {
                                        pr.add(Shape::circle_filled(
                                            Pos2::new(r.left() + 4.0, r.center().y),
                                            2.4,
                                            t::ACCENT,
                                        ));
                                    }
                                    let text_clip = Rect::from_min_max(
                                        Pos2::new(r.left() + 10.0, r.top()),
                                        Pos2::new(r.right() - 84.0, r.bottom()),
                                    );
                                    // 网关模型去掉定义域显示，但 `EAC/xxx` 这层保留
                                    let shown = if crate::plugins::is_gateway_model(&id) {
                                        crate::plugins::gateway_display_name(&id).to_string()
                                    } else {
                                        id.split_once('/')
                                            .map(|(_, rest)| rest)
                                            .unwrap_or(id.as_str())
                                            .to_string()
                                    };
                                    let ink = if selected { t::SKY_CHIP_TX } else { t::TEXT2 };
                                    // 行宽够就完整显示；不够才字符级截断（原来直接交给
                                    // 裁剪矩形，minimax-m3.1-flash 会被切掉尾巴）。
                                    let avail = (text_clip.width() - 2.0).max(24.0);
                                    let label =
                                        ellipsize_if_needed(&pr, &shown, &Txt::Label.font(), avail);
                                    crate::widgets::draw_text_centered_y(
                                        &pr,
                                        r.left() + 10.0,
                                        r.center().y,
                                        &label,
                                        Txt::Label.font(),
                                        ink,
                                    );
                                    let mut right = r.right() - 10.0;
                                    if let Some(meta) = meta {
                                        if meta.limited_free {
                                            right -= price_chip(
                                                &pr,
                                                right,
                                                r.center().y,
                                                "限免",
                                                t::GOLD_CHIP_TX,
                                                t::GOLD_CHIP_BG,
                                            );
                                        } else if meta.discount > 0.0 {
                                            right -= price_chip(
                                                &pr,
                                                right,
                                                r.center().y,
                                                &format!("{:.0}%", meta.discount),
                                                t::GRN_CHIP_TX,
                                                t::GRN_CHIP_BG,
                                            );
                                        } else if meta.free {
                                            right -= price_chip(
                                                &pr,
                                                right,
                                                r.center().y,
                                                "免费",
                                                t::GRN_CHIP_TX,
                                                t::GRN_CHIP_BG,
                                            );
                                        } else if meta.paid {
                                            crate::widgets::draw_text_centered_y(
                                                &pr,
                                                (right)
                                                    - pr.layout_no_wrap(
                                                        "付费".to_string(),
                                                        Txt::Badge.font().clone(),
                                                        t::FAINT,
                                                    )
                                                    .size()
                                                    .x,
                                                r.center().y,
                                                "付费",
                                                Txt::Badge.font(),
                                                t::FAINT,
                                            );
                                            right -= 26.0;
                                        }
                                        if meta.ctx > 0 {
                                            // 与插件页同一套数量级换算：1M / 128k
                                            let ctx_text = super::plugins::fmt_ctx_num(meta.ctx);
                                            let font = Txt::Badge.font();
                                            let w = pr
                                                .layout_no_wrap(
                                                    ctx_text.clone(),
                                                    font.clone(),
                                                    t::FAINT,
                                                )
                                                .size()
                                                .x;
                                            widgets::draw_text_centered_y(
                                                &pr,
                                                right - w,
                                                r.center().y,
                                                &ctx_text,
                                                font,
                                                t::FAINT,
                                            );
                                        }
                                    }
                                    if row.clicked() {
                                        let old = model.settings.model.clone();
                                        model.settings.model = id.clone();
                                        model.model_name = id.clone();
                                        if model.settings.save() {
                                            model.model_picker_open = false;
                                        } else {
                                            model.settings.model = old.clone();
                                            model.model_name = old;
                                        }
                                    }
                                }
                            });
                    }
                    ui.add_space(3.0);
                    ui.separator();
                    ui.add_space(3.0);
                    ui.allocate_ui_with_layout(
                        Vec2::new(ui.available_width(), 20.0),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.add_space(8.0);
                            ui.label(
                                RichText::new("思考强度")
                                    .size(Txt::Caption.size())
                                    .color(t::FAINT),
                            );
                            ui.label(
                                RichText::new(model.settings.thinking_label())
                                    .size(Txt::Label.size())
                                    .color(t::TEXT)
                                    .strong(),
                            );
                        },
                    );
                    ui.add_space(2.0);
                    thinking_slider(ui, model);
                    ui.add_space(2.0);
                });
        });
    let popup_rect = area.response.rect.expand(4.0);
    if model.model_picker_open {
        if ui.ctx().input(|i| i.key_pressed(egui::Key::Escape)) {
            model.model_picker_open = false;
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

fn thinking_slider(ui: &mut egui::Ui, model: &mut Model) {
    let (rect, resp) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), 42.0),
        Sense::click_and_drag(),
    );
    let track = Rect::from_min_max(
        Pos2::new(rect.left() + 20.0, rect.center().y - 15.0),
        Pos2::new(rect.right() - 20.0, rect.center().y + 15.0),
    );
    // 渐变两端都走主题色系：浅琥珀 → 深琥珀，和整站配色一致
    let green = Color32::from_rgb(0xE8, 0xC2, 0x77);
    let blue = Color32::from_rgb(0xB0, 0x74, 0x16);
    let p = ui.painter_at(rect);
    p.add(Shape::rect_filled(
        track.expand(2.0),
        Rounding::same(17.0),
        Color32::from_black_alpha(18),
    ));
    let radius = track.height() * 0.5;
    let half_height = |x: f32| -> f32 {
        if x < track.left() + radius {
            let d = track.left() + radius - x;
            (radius * radius - d * d).max(0.0).sqrt()
        } else if x > track.right() - radius {
            let d = x - (track.right() - radius);
            (radius * radius - d * d).max(0.0).sqrt()
        } else {
            radius
        }
    };
    let mix = |a: u8, b: u8, t: f32| -> u8 { (a as f32 + (b as f32 - a as f32) * t).round() as u8 };
    // 顶点渐变网格：GPU 插值，避免逐片多边形造成的竖向断层
    let segments = 96usize;
    let mut mesh = egui::Mesh::default();
    for i in 0..=segments {
        let f = i as f32 / segments as f32;
        let x = track.left() + track.width() * f;
        let h = half_height(x);
        let color = Color32::from_rgb(
            mix(green.r(), blue.r(), f),
            mix(green.g(), blue.g(), f),
            mix(green.b(), blue.b(), f),
        );
        mesh.vertices.push(egui::epaint::Vertex {
            pos: Pos2::new(x, track.center().y - h),
            uv: egui::epaint::WHITE_UV,
            color,
        });
        mesh.vertices.push(egui::epaint::Vertex {
            pos: Pos2::new(x, track.center().y + h),
            uv: egui::epaint::WHITE_UV,
            color,
        });
    }
    for i in 0..segments {
        let a = (i * 2) as u32;
        mesh.add_triangle(a, a + 1, a + 2);
        mesh.add_triangle(a + 1, a + 3, a + 2);
    }
    p.add(Shape::mesh(mesh));
    // 动态粒子：更快的水平漂移和轻微上下浮动
    let time = ui.ctx().input(|i| i.time) as f32;
    let inner = Rect::from_min_max(
        Pos2::new(track.left() + track.height() * 0.55, track.top() + 5.0),
        Pos2::new(track.right() - track.height() * 0.55, track.bottom() - 5.0),
    );
    for i in 0..18 {
        let seed = i as f32 * 1.618;
        let speed = 0.09 + (i % 4) as f32 * 0.018;
        let x = inner.left() + ((i as f32 * 0.173 + time * speed) % 1.0) * inner.width();
        let y = inner.center().y
            + (time * (1.15 + (i % 3) as f32 * 0.2) + seed).sin() * inner.height() * 0.32;
        let r = 0.9 + ((i * 7) % 4) as f32 * 0.5;
        let alpha = 30 + ((i * 11) % 35) as u8;
        p.circle_filled(Pos2::new(x, y), r, Color32::from_white_alpha(alpha));
    }
    // 拖动点行程内缩到圆角端点中心，视觉上不贴边
    let travel = Rect::from_min_max(
        Pos2::new(track.left() + 15.0, track.top()),
        Pos2::new(track.right() - 15.0, track.bottom()),
    );
    let level = model.settings.thinking_level.min(4);
    let t = level as f32 / 4.0;
    let cx = travel.left() + travel.width() * t;
    let cy = rect.center().y;
    p.circle_filled(Pos2::new(cx, cy + 2.0), 16.5, Color32::from_black_alpha(24));
    p.circle_filled(Pos2::new(cx, cy), 14.5, t::WHITE);
    p.circle_stroke(
        Pos2::new(cx, cy),
        14.5,
        Stroke::new(1.0_f32, Color32::from_rgb(0xD6, 0xDF, 0xEA)),
    );
    if let Some(pos) = resp.interact_pointer_pos() {
        let frac = ((pos.x - travel.left()) / travel.width()).clamp(0.0, 1.0);
        let next = (frac * 4.0).round() as usize;
        if next != model.settings.thinking_level {
            model.settings.thinking_level = next;
        }
    }
    if resp.drag_stopped() || resp.clicked() {
        let level = model.settings.thinking_level;
        model.settings.set_thinking_level(level);
    }
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_millis(33));
}
