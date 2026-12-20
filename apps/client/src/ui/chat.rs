use eframe::egui::{
    self, text::LayoutJob, Align2, Button, Color32, FontId, Key, Pos2, Rect, RichText, Rounding,
    Sense, Shape, Stroke, TextFormat, Vec2,
};

use crate::events::TodoState;
use crate::icons;
use crate::model::{Approval, Item, Model, Stream, ToolState};
use crate::theme as t;
use crate::widgets::{self, Chip};

/// 对话正文的最大阅读宽度（参考形态在宽屏下留出明显左右留白）
const READING_W: f32 = 760.0;

pub fn show(ctx: &egui::Context, model: &mut Model) {
    // 只保留当前会话的图片纹理，切回时按路径懒加载
    model.ensure_active_textures(ctx);
    // Ctrl+T：打开模型与思考强度弹层（与 ZCode 一致）
    if model.modal.is_none() & ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, Key::T)) {
        model.open_model_picker = true;
    }
    // ── 底部:输入卡(面板停靠,永不截断;无分隔线) ──
    //
    // 高度不再用「字符数 / 每行字数」估算：估算值随打字跳变，
    // 面板高度跟着跳，观感就是「一打字所有字往上/下移动」，估小了还会截断。
    // 现在改为沿用上一帧实测的内容高度，高度差超过 2px 才更新，
    // 增长时面板上边缘上移（输入框向上延伸），底边始终贴住窗口底部。
    let base_h = if !model.pending.is_empty() {
        176.0
    } else {
        114.0
    };
    let bottom_h = model.composer_h.max(base_h).clamp(base_h, 300.0);
    egui::TopBottomPanel::bottom("composer_panel")
        .exact_height(bottom_h)
        .resizable(false)
        .show_separator_line(false)
        .frame(
            egui::Frame::none()
                .fill(t::WHITE)
                .inner_margin(egui::Margin {
                    left: 16.0,
                    right: 16.0,
                    top: 2.0,
                    bottom: 10.0,
                }),
        )
        .show(ctx, |ui| {
            let full = ui.available_width();
            let side = ((full - READING_W) * 0.5).clamp(0.0, 220.0);
            let mut child = ui.child_ui(
                Rect::from_min_max(
                    Pos2::new(ui.min_rect().left() + side, ui.min_rect().top()),
                    Pos2::new(ui.max_rect().right() - side, ui.max_rect().bottom()),
                ),
                egui::Layout::top_down(egui::Align::Min),
            );
            let top = child.min_rect().top();
            composer(&mut child, model);
            // 量这一帧实际用掉的高度（输入框 + 附件 + 底栏），下一帧据此定面板高度。
            // 只有变化超过 2px 才写入，避免逐像素抖动导致重排。
            let used = (child.min_rect().bottom() - top) + 2.0 + 10.0;
            if (used - model.composer_h).abs() > 2.0 {
                model.composer_h = used;
                ctx.request_repaint();
            }
        });

    // ── 主区:头部 + 会话流 ──
    egui::CentralPanel::default()
        .frame(
            egui::Frame::none()
                .fill(t::WHITE)
                .inner_margin(egui::Margin::same(0.0)),
        )
        .show(ctx, |ui| {
            header(ui, model);
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    // 阅读栏：宽屏下把正文收在中间一列，长行不会横跨整屏
                    let full = ui.available_width();
                    let side = ((full - READING_W) * 0.5).clamp(18.0, 220.0);
                    egui::Frame::none()
                        .inner_margin(egui::Margin {
                            left: side,
                            right: side,
                            top: 8.0,
                            bottom: 10.0,
                        })
                        .show(ui, |ui| {
                            let mut clicks: Vec<(String, bool)> = Vec::new();
                            if model.transcript().is_empty() {
                                welcome(ui, model);
                            }
                            let inline_ad =
                                if model.is_busy() {
                                    None
                                } else {
                                    model.ads.current.clone().filter(|a| {
                                        a.placement == "inline" || a.placement == "tool"
                                    })
                                };
                            let placement = inline_ad
                                .as_ref()
                                .map(|a| a.placement.as_str())
                                .unwrap_or("");
                            let inline_image = inline_ad
                                .as_ref()
                                .and_then(|ad| model.ads.image_texture(ad));
                            let items = model.transcript();
                            let n = items.len();
                            let last_tool =
                                items.iter().rposition(|item| matches!(item, Item::Tool(_)));
                            let mut ad_shown = false;
                            let mut ad_close = false;
                            let mut ad_click = false;
                            let mut user_no = 0usize;
                            let mut edit_idx: Option<usize> = None;
                            // 本回合最后一条用户消息的位置：busy 抬头插在它后面
                            let last_user_idx =
                                items.iter().rposition(|i| matches!(i, Item::User(_)));
                            // 当前正在跑的工具（给抬头显示「正在执行 xxx」）
                            let running_tool = items.iter().rev().find_map(|i| match i {
                                Item::Tool(t) if t.state == ToolState::Running => {
                                    Some(t.tool.clone())
                                }
                                _ => None,
                            });
                            for (i, item) in items.iter().enumerate() {
                                let idx = if matches!(item, Item::User(_)) {
                                    let k = user_no;
                                    user_no += 1;
                                    Some(k)
                                } else {
                                    None
                                };
                                render_item(
                                    ui,
                                    item,
                                    i == 0,
                                    i + 1 == n,
                                    &mut clicks,
                                    idx,
                                    &mut edit_idx,
                                );
                                if Some(i) == last_user_idx
                                    && model.active_busy() & model.plugin_auth.is_none()
                                {
                                    busy_line(ui, model.busy_secs(), running_tool.as_deref());
                                }
                                if i == 0 && !model.todo.is_empty() {
                                    ui.add_space(6.0);
                                    plan_card(ui, &model.todo);
                                    ui.add_space(6.0);
                                }
                                if placement == "tool" && Some(i) == last_tool {
                                    if let Some(ad) = &inline_ad {
                                        let (close, click) =
                                            super::ads::draw_inline(ui, ad, inline_image.as_ref());
                                        ad_close = close;
                                        ad_click = click;
                                        ad_shown = true;
                                    }
                                }
                            }
                            if placement == "inline" || (placement == "tool" && last_tool.is_none())
                            {
                                if let Some(ad) = &inline_ad {
                                    let (close, click) =
                                        super::ads::draw_inline(ui, ad, inline_image.as_ref());
                                    ad_close = close;
                                    ad_click = click;
                                    ad_shown = true;
                                }
                            }
                            // 执行中的抬头（01Code + 已处理 Ns + 正在跑的工具）不放在
                            // 列表末尾，而是紧跟本回合的用户消息——这样它永远在
                            // 「之后产生的正文与工具结果」之上，顺序和阅读方向一致。
                            if !model.active_busy() {
                                // 回合结束后的汇总行：与执行中的抬头同一位置；
                                // 有 token/缓存/速度统计就显示完整一行，否则至少显示耗时。
                                let show_stats = items
                                    .last()
                                    .map(|it| match it {
                                        Item::Ai(s) => s.done && s.typed >= s.text.chars().count(),
                                        Item::Tool(t) => t.state != ToolState::Running,
                                        _ => false,
                                    })
                                    .unwrap_or(false);
                                if show_stats {
                                    let line = if let Some(sum) =
                                        model.last_turn.as_ref().filter(|t| t.secs >= 1)
                                    {
                                        Some(format_turn_summary(sum))
                                    } else {
                                        model.last_elapsed.filter(|s| *s >= 1).map(fmt_elapsed)
                                    };
                                    if let Some(text) = line {
                                        ui.add_space(2.0);
                                        let (row, _) = ui.allocate_exact_size(
                                            Vec2::new(ui.available_width(), 20.0),
                                            Sense::hover(),
                                        );
                                        crate::widgets::draw_text_centered_y(
                                            &crate::widgets::clip_at(ui, row),
                                            row.left() + 1.0,
                                            row.center().y,
                                            &text,
                                            Txt::Label.font(),
                                            t::FAINT,
                                        );
                                    }
                                }
                            }
                            if let Some(idx) = edit_idx {
                                model.begin_edit_turn(idx);
                            }
                            ui.add_space(10.0);
                            for (rid, ok) in clicks {
                                model.respond_approval(&rid, ok);
                            }
                            if ad_shown {
                                model.ads.mark_shown();
                            }
                            if ad_click {
                                model.ads.report_click();
                            }
                            if ad_close {
                                model.ads.dismiss();
                            }
                        });
                });
        });
}

// ───────────────────────── 首页 ─────────────────────────

/// 空会话首页：品牌标记 + 账户状态 + 三个快捷入口，整体在可视区垂直居中
use crate::widgets::Txt;

fn welcome(ui: &mut egui::Ui, model: &mut Model) {
    let avail = ui.available_height();
    let block = 156.0;
    let top = ((avail - block) * 0.40).clamp(16.0, 400.0);
    ui.add_space(top);
    ui.vertical_centered(|ui| {
        // 极淡的双层光晕，避免纯白背景上的品牌标记显得单薄
        let (halo, _) = ui.allocate_exact_size(Vec2::splat(76.0), Sense::hover());
        {
            let p = ui.painter();
            let c = halo.center();
            p.circle_filled(c, 36.0, Color32::from_rgba_unmultiplied(49, 95, 233, 7));
            p.circle_filled(c, 29.0, Color32::from_rgba_unmultiplied(49, 95, 233, 10));
            crate::logo::paint_tile(p, Rect::from_center_size(c, Vec2::splat(52.0)));
        }
        ui.add_space(4.0);
        ui.label(
            RichText::new("01 编码")
                .size(Txt::Display.size())
                .color(t::TEXT)
                .strong(),
        );
        ui.add_space(20.0);

        // 快捷入口：手动排版保证整行居中
        let labels: [(&str, &str); 3] = [
            ("解释这段代码", "解释这段代码的功能、输入输出和关键实现。"),
            (
                "定位并修复问题",
                "定位并修复这段代码中的问题，先说明原因，再给出修改。",
            ),
            (
                "补一组测试",
                "为这段代码补一组测试，覆盖主要分支和边界情况。",
            ),
        ];
        let font = Txt::Label.font();
        let widths: Vec<f32> = labels
            .iter()
            .map(|(l, _)| {
                ui.painter()
                    .layout_no_wrap((*l).to_string(), font.clone(), t::TEXT2)
                    .size()
                    .x
                    + 28.0
            })
            .collect();
        let gap = 8.0;
        let total = widths.iter().sum::<f32>() + gap * (labels.len() - 1) as f32;
        let (row, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 32.0), Sense::hover());
        // 垂直居中布局会把光标推到上一个子控件的左侧，用 max_rect 保证整行相对页面居中
        let mut x = ui.max_rect().center().x - total * 0.5;
        let mut picked: Option<usize> = None;
        for (i, ((label, _), w)) in labels.iter().zip(widths.iter()).enumerate() {
            let r = Rect::from_min_size(Pos2::new(x, row.center().y - 15.0), Vec2::new(*w, 30.0));
            let resp = ui.interact(r, ui.id().with(("welcome-pill", i)), Sense::click());
            let hover = resp.hovered();
            let p = ui.painter();
            p.add(Shape::rect_filled(
                r,
                Rounding::same(15.0),
                if hover { t::ACCENT_SOFT } else { t::WHITE },
            ));
            crate::widgets::stroke_rect(p, r, 15.0, if hover { t::BORDER_CARD } else { t::BORDER });
            crate::widgets::text_in_rect(
                p,
                r,
                label,
                font.clone(),
                if hover { t::ACCENT_INK } else { t::TEXT2 },
                crate::widgets::TextAlign::Center,
            );
            if resp.clicked() {
                picked = Some(i);
            }
            x += w + gap;
        }
        if let Some(i) = picked {
            model.input = labels[i].1.trim_end().to_string();
            model.focus_input = true;
        }
    });
}

// ───────────────────────── 头部 ─────────────────────────

fn plan_card(ui: &mut egui::Ui, todo: &[crate::events::TodoItem]) {
    let done = todo.iter().filter(|t| t.state == TodoState::Done).count();
    egui::Frame::none()
        .fill(t::PANEL)
        .stroke(Stroke::new(1.0_f32, t::BORDER))
        .rounding(Rounding::same(10.0))
        .inner_margin(egui::Margin::symmetric(12.0, 9.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("任务计划")
                        .size(Txt::Label.size())
                        .color(t::TEXT)
                        .strong(),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("{done}/{}", todo.len()))
                            .size(Txt::Micro.size())
                            .color(t::FAINT),
                    );
                });
            });
            ui.add_space(5.0);
            for (i, item) in todo.iter().enumerate() {
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                    match item.state {
                        TodoState::Done => {
                            icons::check(&crate::widgets::clip_at(ui, r), r.center(), 12.0, t::GRN);
                        }
                        TodoState::Running => {
                            ui.put(
                                Rect::from_center_size(r.center(), Vec2::splat(11.0)),
                                egui::Spinner::new().size(10.0).color(t::ACCENT),
                            );
                        }
                        TodoState::Pending => {
                            crate::widgets::clip_at(ui, r).add(Shape::circle_stroke(
                                r.center(),
                                4.0,
                                Stroke::new(1.2_f32, t::FAINT),
                            ));
                        }
                    }
                    let text = RichText::new(&item.title)
                        .size(Txt::Label.size())
                        .color(match item.state {
                            TodoState::Done => t::FAINT,
                            TodoState::Running => t::TEXT,
                            TodoState::Pending => t::TEXT2,
                        });
                    let text = if item.state == TodoState::Done {
                        text.strikethrough()
                    } else {
                        text
                    };
                    ui.add(egui::Label::new(text).wrap(true));
                });
                if i + 1 < todo.len() {
                    ui.add_space(2.0);
                }
            }
        });
}

fn header(ui: &mut egui::Ui, model: &Model) {
    egui::Frame::none()
        .fill(t::WHITE)
        .inner_margin(egui::Margin {
            left: 18.0,
            right: 18.0,
            top: 12.0,
            bottom: 8.0,
        })
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let title = model
                    .active_session()
                    .map(|s| s.title.clone())
                    .unwrap_or_else(|| "01 编码".to_string());
                // 标题自绘在 20px 行内（与右侧胶囊等高），两者共用同一条中线；
                // 用 `ui.label` 时它的行高由字体度量决定，和自绘胶囊差 1~2px。
                let font = Txt::Title.font();
                let tw = ui
                    .painter()
                    .layout_no_wrap(title.clone(), font.clone(), t::TEXT)
                    .size()
                    .x;
                let (tr, _) = ui.allocate_exact_size(Vec2::new(tw + 1.0, 20.0), Sense::hover());
                widgets::text_in_rect(
                    &crate::widgets::clip_at(ui, tr),
                    tr,
                    &title,
                    font,
                    t::TEXT,
                    widgets::TextAlign::Left,
                );
                if let Some(s) = model.active_session() {
                    widgets::chip(ui, &s.workspace, Chip::Plain);
                }
                let done = model
                    .todo
                    .iter()
                    .filter(|x| x.state == TodoState::Done)
                    .count();
                if !model.todo.is_empty() && !model.transcript().is_empty() {
                    widgets::chip(
                        ui,
                        &format!("{} / {} 步", done, model.todo.len()),
                        Chip::Sky,
                    );
                }
            });
        });
}

// ───────────────────────── 会话流 ─────────────────────────

fn render_item(
    ui: &mut egui::Ui,
    item: &Item,
    is_first: bool,
    is_last: bool,
    clicks: &mut Vec<(String, bool)>,
    // 本条是第几条 user 消息（非 user 项为 None）
    user_index: Option<usize>,
    // 用户点了「编辑」：回传序号
    edit: &mut Option<usize>,
) {
    match item {
        Item::User(u) => {
            // 附件(右对齐,位于气泡上方)：图片给缩略图，其它文件给带类型徽标的文件卡
            let shown = bubble_attachments(ui, u);
            if !shown.is_empty() {
                let row_w = ui.available_width();
                let row_h = shown.iter().map(|e| e.size.y).fold(0.0f32, f32::max);
                let (row, _) =
                    ui.allocate_exact_size(Vec2::new(row_w, row_h + 6.0), Sense::hover());
                let mut x = row.right();
                let p = crate::widgets::clip_at(ui, row);
                for entry in shown.iter().rev() {
                    let r = egui::Rect::from_min_size(
                        Pos2::new(x - entry.size.x, row.top()),
                        entry.size,
                    );
                    match entry.texture {
                        Some(tid) => {
                            paint_image_contain(&p, r, tid, entry.aspect, 10.0);
                            crate::widgets::stroke_rect(&p, r, 10.0, t::BORDER);
                        }
                        None => paint_file_chip(&p, r, &entry.name, 6.0),
                    }
                    x = r.left() - 8.0;
                }
                ui.add_space(4.0);
            }
            // 用户消息按「会话流」排版：不画气泡，右对齐 + 浅暖底块，
            // 和参考形态一致，长段落也不会被 66% 的宽度卡成窄条。
            let max_text_w = (ui.available_width() * 0.80).clamp(240.0, 760.0).min(
                ui.painter()
                    .layout_no_wrap(u.text.clone(), Txt::Title.font(), t::TEXT)
                    .size()
                    .x
                    .min(760.0)
                    + 1.0,
            );
            let gal = ui
                .painter()
                .layout(u.text.clone(), Txt::Title.font(), t::TEXT, max_text_w);
            let bw = gal.size().x + 26.0;
            let bh = gal.size().y + 18.0;
            let row_w = ui.available_width();
            let (row_rect, _) = ui.allocate_exact_size(Vec2::new(row_w, bh), Sense::hover());
            let brect = egui::Rect::from_min_size(
                Pos2::new(row_rect.right() - bw, row_rect.top()),
                Vec2::new(bw, bh),
            );
            let p = ui.painter();
            p.add(Shape::rect_filled(
                brect,
                Rounding::same(14.0),
                t::BUBBLE_BG,
            ));
            p.galley(brect.min + Vec2::new(13.0, 9.0), gal, t::TEXT);
            // 时间戳一行：悬停时在左侧浮出「编辑」，点它把这条消息拉回输入框
            let (trow, _) = ui.allocate_exact_size(Vec2::new(row_w, 18.0), Sense::hover());
            let hovered = ui.rect_contains_pointer(trow);
            let tgal = ui
                .painter()
                .layout_no_wrap(u.time.clone(), Txt::Caption.font(), t::FAINT);
            let ta = trow.right() - 2.0 - tgal.size().x;
            crate::widgets::txt(
                &crate::widgets::clip_at(ui, trow),
                ta,
                trow.center().y,
                &u.time,
                crate::widgets::Txt::Caption,
                t::FAINT,
            );
            if hovered {
                if let Some(idx) = user_index {
                    let er = Rect::from_min_size(
                        Pos2::new(ta - 52.0, trow.top() - 2.0),
                        Vec2::new(44.0, 20.0),
                    );
                    let eresp = ui.interact(er, ui.id().with(("edit-turn", idx)), Sense::click());
                    if eresp.hovered() {
                        ui.painter().rect_filled(er, Rounding::same(6.0), t::HOVER);
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    ui.painter().text(
                        er.center(),
                        Align2::CENTER_CENTER,
                        "编辑",
                        Txt::Micro.font(),
                        t::MUTED,
                    );
                    if eresp.clicked() {
                        *edit = Some(idx);
                    }
                }
            }
            ui.add_space(6.0);
        }
        Item::Ai(stream) => {
            render_ai(ui, stream);
            ui.add_space(8.0);
        }
        Item::Tool(node) => render_tool(ui, node, is_first, is_last),
        Item::Diff(d) => render_diff(ui, d),
        Item::Approval(a) => render_approval(ui, a, clicks),
        Item::Sys(text) => {
            sys_row(ui, text);
        }
    }
}

/// 系统消息（含模型/网络报错）。
///
/// 报错用与工具行同一套折叠形态，但换成琥珀色系：一眼能和普通提示区分开，
/// 又不像红色条那样打断阅读。点一下展开完整原因，右侧可以复制。
fn sys_row(ui: &mut egui::Ui, text: &str) {
    let is_err = looks_like_error(text);
    if !is_err {
        let gal = ui.painter().layout(
            text.to_string(),
            Txt::Caption.font(),
            t::FAINT,
            ui.available_width(),
        );
        let (row, _) = ui.allocate_exact_size(
            Vec2::new(ui.available_width(), gal.size().y + 8.0),
            Sense::hover(),
        );
        let x = row.center().x - gal.size().x * 0.5;
        ui.painter()
            .galley(Pos2::new(x, row.top() + 4.0), gal, t::FAINT);
        return;
    }

    // 首行作为标题（截断），完整文本放在展开区
    let title = text.lines().next().unwrap_or(text).trim().to_string();
    let open_id = egui::Id::new(("sys-open", text));
    let mut open = ui.memory(|m| m.data.get_temp::<bool>(open_id).unwrap_or(false));
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.0), Sense::click());
    let hot = resp.hovered();
    let p = crate::widgets::clip_at(ui, rect);
    p.add(Shape::rect_filled(
        rect,
        Rounding::same(9.0),
        if hot { t::WARN_BG_HOT } else { t::WARN_BG },
    ));
    crate::widgets::stroke_rect(&p, rect, 9.0, t::WARN_BR);
    let cy = rect.center().y;
    // 圆形感叹号
    let ic = Pos2::new(rect.left() + 15.0, cy);
    p.add(Shape::circle_stroke(
        ic,
        6.0,
        Stroke::new(1.3_f32, t::WARN_TX),
    ));
    // 用几何线条画「!」而不是打字符：字形墨迹中心不可控，
    // 竖线 + 圆点能精确压在圆心，和右侧文字天然共线。
    p.add(Shape::line_segment(
        [Pos2::new(ic.x, ic.y - 2.9), Pos2::new(ic.x, ic.y + 0.7)],
        Stroke::new(1.4_f32, t::WARN_TX),
    ));
    p.add(Shape::circle_filled(
        Pos2::new(ic.x, ic.y + 2.8),
        0.8,
        t::WARN_TX,
    ));
    // 右侧留 26px 给折叠箭头，标题在这里按字符截断补「…」，
    // 不能直接交给裁剪矩形——那样长报错会把箭头一起盖掉。
    let title_text = {
        let avail = (rect.width() - 27.0 - 26.0).max(40.0);
        let full = p.layout_no_wrap(title.clone(), Txt::Label.font(), t::WARN_TX);
        if full.size().x <= avail {
            title.clone()
        } else {
            super::model_picker::ellipsize_if_needed(&p, &title, &Txt::Label.font(), avail)
        }
    };
    // 单行标题：与感叹号共用 rect 中线，走全站字体轮廓中线（不再手写经验偏移）。
    widgets::draw_text_centered_y(
        &p,
        rect.left() + 27.0,
        cy,
        &title_text,
        Txt::Label.font(),
        t::WARN_TX,
    );
    let cc = Pos2::new(rect.right() - 14.0, cy);
    if open {
        icons::chevron_up(&p, cc, 7.0, t::WARN_TX);
    } else {
        icons::chevron_down(&p, cc, 7.0, t::WARN_TX);
    }
    if resp.clicked() {
        open = !open;
        ui.memory_mut(|m| m.data.insert_temp(open_id, open));
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    if open {
        ui.add_space(3.0);
        egui::Frame::none()
            .fill(t::WARN_BG)
            .stroke(Stroke::new(1.0_f32, t::WARN_BR))
            .rounding(Rounding::same(9.0))
            .inner_margin(egui::Margin::symmetric(12.0, 10.0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("详情")
                            .size(Txt::Micro.size())
                            .color(t::WARN_TX),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("复制")
                                        .size(Txt::Micro.size())
                                        .color(t::WARN_TX),
                                )
                                .fill(t::WHITE)
                                .stroke(Stroke::new(1.0_f32, t::WARN_BR))
                                .rounding(6.0),
                            )
                            .clicked()
                        {
                            ui.ctx().copy_text(text.to_string());
                        }
                    });
                });
                ui.add_space(4.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(text)
                            .size(Txt::Caption.size())
                            .monospace()
                            .color(t::TEXT2),
                    )
                    .selectable(true)
                    .wrap(true),
                );
            });
    }
    ui.add_space(4.0);
}

/// 粗判一条系统消息是不是报错：失败 / 超时 / 401 / 无法连接 等。
fn looks_like_error(text: &str) -> bool {
    // 「还没配置 API Key」「未完成配置」这类同样是需要用户处理的故障，
    // 一起走琥珀框，和普通提示区分开。
    const KEYS: [&str; 15] = [
        "失败",
        "错误",
        "超时",
        "无法",
        "不可用",
        "已停止",
        "拒绝",
        "未知工具",
        "还没配置",
        "还未完成配置",
        "未完成配置",
        "HTTP",
        "401",
        "403",
        "429",
    ];
    KEYS.iter().any(|k| text.contains(k))
}

/// 助手消息:流式打字 or Markdown 排版
fn render_ai(ui: &mut egui::Ui, stream: &Stream) {
    let len = stream.text.chars().count();
    if stream.text.is_empty() && !stream.done {
        return;
    }
    if stream.done && stream.typed < len {
        // 打字机:衬线正文 + 天蓝光标
        let partial: String = stream.text.chars().take(stream.typed).collect();
        let mut job = LayoutJob::default();
        job.append(
            &partial,
            0.0,
            TextFormat {
                font_id: t::serif(14.5),
                color: t::TEXT,
                ..Default::default()
            },
        );
        job.append(
            "▌",
            0.0,
            TextFormat {
                font_id: t::serif(14.5),
                color: t::ACCENT,
                ..Default::default()
            },
        );
        ui.add(egui::Label::new(job).wrap(true));
        return;
    }
    render_think(ui, stream);
    render_md(ui, &stream.text);
}

/// 推理块：默认折叠成一行「思考过程 · N 字」，点开显示完整推理。
/// 折叠状态存在临时内存里，不写历史，切换会话不会污染数据。
fn render_think(ui: &mut egui::Ui, stream: &Stream) {
    let text = stream.think.trim();
    if text.is_empty() {
        return;
    }
    // 默认策略：生成中展开（边想边看），生成结束后自动合上。
    // 用户点过 ≤ 就记住选择，之后不再被自动展开/收起打扰。
    let id = egui::Id::new(("think-open", text.as_ptr(), text.len()));
    let touched_id = egui::Id::new(("think-touched", text.as_ptr(), text.len()));
    let touched = ui.memory(|m| m.data.get_temp::<bool>(touched_id).unwrap_or(false));
    let mut open = ui
        .memory(|m| m.data.get_temp::<bool>(id))
        .unwrap_or(!stream.done);
    if stream.done && !touched {
        open = false;
    }
    let line_h = 26.0;
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), line_h), Sense::click());
    let hovered = resp.hovered();
    if resp.clicked() {
        open = !open;
        // 手点即视为用户接管，后续生成完成也不再自动合上
        ui.memory_mut(|m| {
            m.data.insert_temp(id, open);
            m.data.insert_temp(touched_id, true);
        });
    }
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let p = crate::widgets::clip_at(ui, rect);
    if hovered {
        p.add(Shape::rect_filled(rect, Rounding::same(7.0), t::HOVER));
    }
    // 参考样式：标题只有「深度思考」文字 + 折叠箭头，无前置图标。
    // 生成中依旧显示一枚自绘转环，方便看出仍在思考。
    let title_x = rect.left() + 2.0;
    if !stream.done {
        let ang = ui.input(|i| i.time) as f32 * 4.0;
        let c = Pos2::new(rect.left() + 8.0, rect.center().y);
        p.add(Shape::circle_stroke(
            c,
            4.5,
            Stroke::new(1.2_f32, t::BORDER),
        ));
        let pts: Vec<Pos2> = (0..=8)
            .map(|i| {
                let a = ang + i as f32 * 0.16;
                Pos2::new(c.x + 4.5 * a.cos(), c.y + 4.5 * a.sin())
            })
            .collect();
        p.add(Shape::line(pts, Stroke::new(1.6_f32, t::ACCENT)));
    }
    let label = "深度思考";
    let ink = if hovered { t::TEXT2 } else { t::STEP_TX };
    let tx = if stream.done {
        title_x
    } else {
        rect.left() + 20.0
    };
    crate::widgets::draw_text_centered_y(&p, tx, rect.center().y, label, Txt::Label.font(), ink);
    let cc = Pos2::new(rect.right() - 8.0, rect.center().y);
    if open {
        icons::chevron_up(&p, cc, 7.0, t::FAINT);
    } else {
        icons::chevron_down(&p, cc, 7.0, t::FAINT);
    }
    if !open {
        return;
    }
    ui.add_space(2.0);
    // 展开区：左侧一条竖向强调线 + 浅灰正文，无边框盒子（参考样式）
    let bar = t::BORDER_CARD;
    let indent = 14.0;
    let start = ui.cursor().top();
    egui::Frame::none()
        .inner_margin(egui::Margin {
            left: indent,
            right: 4.0,
            top: 2.0,
            bottom: 2.0,
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::ScrollArea::vertical()
                .id_source("think-scroll")
                .max_height(260.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.add(
                        egui::Label::new(
                            RichText::new(text)
                                .size(Txt::Label.size())
                                .color(t::MUTED)
                                .line_height(Some(19.0)),
                        )
                        .selectable(true)
                        .wrap(true),
                    );
                });
        });
    let end = ui.cursor().top();
    // 竖线画在正文左侧，取内容实际高度
    let bar_rect = Rect::from_min_max(
        Pos2::new(rect.left() + 3.0, start + 2.0),
        Pos2::new(rect.left() + 5.0, (end - 2.0).max(start + 4.0)),
    );
    ui.painter().rect_filled(bar_rect, Rounding::same(1.0), bar);
    ui.add_space(3.0);
}

/// 轻量 Markdown:标题 / 列表 / 引用 / 表格 / 代码块 / 行内代码 / 粗体
fn render_md(ui: &mut egui::Ui, text: &str) {
    let lines: Vec<&str> = text.lines().collect();
    let mut in_code = false;
    let mut code_lines: Vec<String> = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let raw = lines[i];
        let line = raw.trim_end();
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") {
            if in_code {
                flush_code(ui, &code_lines);
                code_lines.clear();
                in_code = false;
            } else {
                in_code = true;
            }
            i += 1;
            continue;
        }
        if in_code {
            code_lines.push(line.to_string());
            i += 1;
            continue;
        }
        if trimmed.is_empty() {
            ui.add_space(5.0);
            i += 1;
            continue;
        }
        if is_table_start(&lines, i) {
            i = render_table(ui, &lines, i);
            continue;
        }
        if let Some(content) = trimmed.strip_prefix('>') {
            let content = content.trim_start();
            ui.horizontal(|ui| {
                let (bar, _) = ui.allocate_exact_size(Vec2::new(3.0, 18.0), Sense::hover());
                ui.painter()
                    .add(Shape::rect_filled(bar, Rounding::same(1.5), t::BORDER_CARD));
                ui.add_space(4.0);
                ui.add(egui::Label::new(inline_job(content, 14.0)).wrap(true));
            });
            i += 1;
            continue;
        }
        if matches!(trimmed, "---" | "***" | "___") {
            ui.add_space(4.0);
            let (hr, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
            ui.painter()
                .add(Shape::rect_filled(hr, Rounding::same(0.5), t::BORDER));
            ui.add_space(5.0);
            i += 1;
            continue;
        }
        let hashes = trimmed.chars().take_while(|c| *c == '#').count();
        if (1..=6).contains(&hashes) && trimmed.chars().nth(hashes) == Some(' ') {
            let content = trimmed[hashes..].trim_start();
            ui.add_space(6.0);
            ui.label(
                RichText::new(plain_text(content))
                    .font(t::bold(15.5))
                    .color(t::TEXT),
            );
            ui.add_space(2.0);
            i += 1;
            continue;
        }
        let indent = raw.len() - trimmed.len();
        let is_bullet = trimmed.starts_with("- ") || trimmed.starts_with("* ");
        let dash_bullet = trimmed.starts_with("— ") || trimmed.starts_with("– ");
        let number = numbered_marker(trimmed);
        if is_bullet || dash_bullet || number.is_some() {
            let (marker, content) = if is_bullet {
                ("•".to_string(), &trimmed[2..])
            } else if dash_bullet {
                ("•".to_string(), &trimmed["— ".len()..])
            } else if let Some((marker, content)) = number {
                (marker.to_string(), content)
            } else {
                ("•".to_string(), trimmed)
            };
            ui.horizontal(|ui| {
                ui.add_space(indent as f32 * 7.0 + 4.0);
                ui.label(RichText::new(marker).font(t::serif(14.0)).color(t::TEXT2));
                ui.add(egui::Label::new(inline_job(content, 14.5)).wrap(true));
            });
            i += 1;
            continue;
        }
        ui.add(egui::Label::new(inline_job(trimmed, 14.5)).wrap(true));
        i += 1;
    }
    if in_code && !code_lines.is_empty() {
        flush_code(ui, &code_lines);
    }
}

fn numbered_marker(s: &str) -> Option<(&str, &str)> {
    let i = s.find(". ")?;
    let n = &s[..i];
    if n.is_empty() || !n.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some((&s[..=i], &s[i + 2..]))
}

#[derive(Clone, Copy)]
enum TableAlign {
    Left,
    Center,
    Right,
}

fn split_table_row(line: &str) -> Vec<String> {
    let t = line.trim();
    let t = t.strip_prefix('|').unwrap_or(t);
    let t = t.strip_suffix('|').unwrap_or(t);
    t.split('|').map(|c| plain_text(c.trim())).collect()
}

fn table_aligns(line: &str) -> Option<Vec<TableAlign>> {
    if !line.contains('|') {
        return None;
    }
    let cells = split_table_row(line);
    if cells.is_empty() {
        return None;
    }
    let mut out = Vec::with_capacity(cells.len());
    for cell in cells {
        let t = cell.trim();
        let core = t.trim_matches(':');
        if core.is_empty() || !core.chars().all(|c| c == '-') {
            return None;
        }
        let left = t.starts_with(':');
        let right = t.ends_with(':');
        out.push(if left & right {
            TableAlign::Center
        } else if right {
            TableAlign::Right
        } else {
            TableAlign::Left
        });
    }
    Some(out)
}

fn is_table_start(lines: &[&str], i: usize) -> bool {
    if i + 1 >= lines.len() || !lines[i].contains('|') {
        return false;
    }
    let Some(aligns) = table_aligns(lines[i + 1]) else {
        return false;
    };
    aligns.len() == split_table_row(lines[i]).len()
}

fn render_table(ui: &mut egui::Ui, lines: &[&str], start: usize) -> usize {
    let mut header = split_table_row(lines[start]);
    let Some(aligns) = table_aligns(lines[start + 1]) else {
        return start + 2;
    };
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut i = start + 2;
    while i < lines.len() {
        let t = lines[i].trim();
        if t.is_empty() || !t.contains('|') {
            break;
        }
        rows.push(split_table_row(lines[i]));
        i += 1;
    }
    let cols = header.len().max(aligns.len()).max(1);
    header.resize(cols, String::new());
    for row in &mut rows {
        row.resize(cols, String::new());
    }

    let header_font = t::bold(11.5);
    let body_font = t::serif(12.5);
    let pad = 9.0;
    let mut natural = vec![0.0f32; cols];
    for (c, cell) in header.iter().enumerate() {
        natural[c] = natural[c].max(
            ui.painter()
                .layout_no_wrap(cell.clone(), header_font.clone(), t::TEXT)
                .size()
                .x
                + pad * 2.0,
        );
    }
    for row in &rows {
        for (c, cell) in row.iter().enumerate() {
            natural[c] = natural[c].max(
                ui.painter()
                    .layout_no_wrap(cell.clone(), body_font.clone(), t::TEXT2)
                    .size()
                    .x
                    + pad * 2.0,
            );
        }
    }
    let avail = ui.available_width().max(160.0);
    let natural_sum: f32 = natural.iter().sum();
    let mut widths: Vec<f32> = if natural_sum <= 0.0 {
        vec![avail / cols as f32; cols]
    } else {
        natural.iter().map(|w| w / natural_sum * avail).collect()
    };
    let width_sum: f32 = widths.iter().sum();
    if width_sum > avail {
        let scale = avail / width_sum;
        for w in &mut widths {
            *w *= scale;
        }
    }

    let header_galleys: Vec<std::sync::Arc<egui::Galley>> = header
        .iter()
        .enumerate()
        .map(|(c, cell)| {
            ui.painter().layout(
                cell.clone(),
                header_font.clone(),
                t::TEXT,
                (widths[c] - pad * 2.0).max(16.0),
            )
        })
        .collect();
    let body_galleys: Vec<Vec<std::sync::Arc<egui::Galley>>> = rows
        .iter()
        .map(|row| {
            row.iter()
                .enumerate()
                .map(|(c, cell)| {
                    ui.painter().layout(
                        cell.clone(),
                        body_font.clone(),
                        t::TEXT2,
                        (widths[c] - pad * 2.0).max(16.0),
                    )
                })
                .collect()
        })
        .collect();

    let header_h = header_galleys
        .iter()
        .map(|g| g.size().y)
        .fold(0.0f32, f32::max)
        + 14.0;
    let row_heights: Vec<f32> = body_galleys
        .iter()
        .map(|row| {
            row.iter()
                .map(|g| g.size().y)
                .fold(0.0f32, f32::max)
                .max(18.0)
                + 14.0
        })
        .collect();
    let total_h = header_h + row_heights.iter().sum::<f32>() + 2.0;

    let (rect, _) = ui.allocate_exact_size(Vec2::new(avail, total_h), Sense::hover());
    let p = crate::widgets::clip_at(ui, rect);
    p.add(Shape::rect_filled(rect, Rounding::same(8.0), t::WHITE));
    crate::widgets::stroke_rect(&p, rect, 8.0, t::BORDER);
    let header_rect = egui::Rect::from_min_size(rect.min, Vec2::new(avail, header_h));
    p.add(Shape::rect_filled(
        header_rect,
        Rounding {
            nw: 8.0,
            ne: 8.0,
            sw: 0.0,
            se: 0.0,
        },
        t::PANEL,
    ));

    let mut x = rect.left();
    for w in &widths {
        x += *w;
        if x < rect.right() - 1.0 {
            p.add(Shape::line_segment(
                [
                    Pos2::new(x, rect.top() + 1.0),
                    Pos2::new(x, rect.bottom() - 1.0),
                ],
                Stroke::new(1.0_f32, t::BORDER),
            ));
        }
    }

    let mut y = rect.top() + 1.0;
    for (c, galley) in header_galleys.iter().enumerate() {
        let cell_x: f32 = rect.left() + widths[..c].iter().sum::<f32>();
        let gx = match aligns.get(c).unwrap_or(&TableAlign::Left) {
            TableAlign::Left => cell_x + pad,
            TableAlign::Center => cell_x + (widths[c] - galley.size().x) * 0.5,
            TableAlign::Right => cell_x + widths[c] - pad - galley.size().x,
        };
        p.galley(
            Pos2::new(gx, y + (header_h - galley.size().y) * 0.5),
            galley.clone(),
            t::TEXT,
        );
    }
    y += header_h;
    for (r, row) in body_galleys.iter().enumerate() {
        let row_h = row_heights[r];
        p.add(Shape::line_segment(
            [
                Pos2::new(rect.left() + 1.0, y),
                Pos2::new(rect.right() - 1.0, y),
            ],
            Stroke::new(1.0_f32, t::BORDER),
        ));
        for (c, galley) in row.iter().enumerate() {
            let cell_x: f32 = rect.left() + widths[..c].iter().sum::<f32>();
            let gx = match aligns.get(c).unwrap_or(&TableAlign::Left) {
                TableAlign::Left => cell_x + pad,
                TableAlign::Center => cell_x + (widths[c] - galley.size().x) * 0.5,
                TableAlign::Right => cell_x + widths[c] - pad - galley.size().x,
            };
            p.galley(
                Pos2::new(gx, y + (row_h - galley.size().y) * 0.5),
                galley.clone(),
                t::TEXT2,
            );
        }
        y += row_h;
    }
    ui.add_space(7.0);
    i
}

fn plain_text(s: &str) -> String {
    s.replace("**", "").replace('`', "")
}

/// 行内代码 / 粗体 → LayoutJob
fn inline_job(text: &str, size: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    let mut rest = text;
    let mut bold_on = false;
    loop {
        if rest.is_empty() {
            break;
        }
        let code_idx = rest.find('`');
        let bold_idx = rest.find("**");
        let next = match (code_idx, bold_idx) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        match next {
            None => {
                append_plain(&mut job, rest, size, bold_on);
                break;
            }
            Some(i) => {
                if i > 0 {
                    append_plain(&mut job, &rest[..i], size, bold_on);
                }
                if Some(i) == code_idx {
                    if let Some(end) = rest[i + 1..].find('`') {
                        let code = &rest[i + 1..i + 1 + end];
                        job.append(
                            code,
                            0.0,
                            TextFormat {
                                font_id: Txt::Mono.font(),
                                color: t::TEXT,
                                background: t::CODE_BG,
                                ..Default::default()
                            },
                        );
                        rest = &rest[i + 1 + end + 1..];
                    } else {
                        append_plain(&mut job, &rest[i..], size, bold_on);
                        break;
                    }
                } else {
                    bold_on = !bold_on;
                    rest = &rest[i + 2..];
                }
            }
        }
    }
    job
}

fn append_plain(job: &mut LayoutJob, s: &str, size: f32, bold: bool) {
    if s.is_empty() {
        return;
    }
    let font_id = if bold { t::bold(size) } else { t::serif(size) };
    job.append(
        s,
        0.0,
        TextFormat {
            font_id,
            color: t::TEXT,
            // 中文长文行距：默认 1.0 挤在一起，1.35 更接近参考图的呼吸感
            line_height: Some(size * 1.35),
            ..Default::default()
        },
    );
}

/// 代码块:浅底圆角 + 等宽文本
fn flush_code(ui: &mut egui::Ui, lines: &[String]) {
    if lines.is_empty() {
        return;
    }
    let font = Txt::Mono.font();
    // 极窄窗口下 available_width 可能小于留白，钳到正数，避免负宽度 galley / rect
    let avail = ui.available_width();
    let max_w = (avail - 32.0).clamp(120.0, avail.max(120.0));
    let galleys: Vec<_> = lines
        .iter()
        .map(|l| {
            ui.painter()
                .layout(l.clone(), font.clone(), t::TEXT2, (max_w - 20.0).max(24.0))
        })
        .collect();
    let line_h = 17.0;
    let pad = 10.0;
    let inner_w = galleys.iter().map(|g| g.size().x).fold(0.0f32, f32::max);
    let w = (inner_w + pad * 2.0 + 8.0).min((avail - 8.0).max(24.0));
    let h = galleys.iter().map(|g| g.size().y.max(line_h)).sum::<f32>() + pad * 2.0;
    let (row, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), h + 4.0), Sense::hover());
    let rect = egui::Rect::from_min_size(
        Pos2::new(row.left() + 4.0, row.top() + 2.0),
        Vec2::new(w, h),
    );
    let p = ui.painter();
    p.add(Shape::rect_filled(rect, Rounding::same(9.0), t::PANEL));
    crate::widgets::stroke_rect(p, rect, 9.0, t::BORDER);
    let mut y = rect.top() + pad;
    for g in &galleys {
        p.galley(Pos2::new(rect.left() + pad, y), g.clone(), t::TEXT2);
        y += g.size().y.max(line_h);
    }
    ui.add_space(6.0);
}

fn render_tool(ui: &mut egui::Ui, node: &crate::model::ToolNode, _is_first: bool, _is_last: bool) {
    // 执行中的命令还没有 detail，但已经有实时输出，同样要能展开看
    let expandable = !node.detail.trim().is_empty() || !node.live.trim().is_empty();
    // 与思考块同一套策略：执行中默认展开看输出流，跑完自动合上；
    // 用户手点过就记住选择，不再自动切换。
    let open_id = egui::Id::new(("tool-open", &node.call));
    let touched_id = egui::Id::new(("tool-touched", &node.call));
    let running = node.state == ToolState::Running;
    let touched = ui.memory(|m| m.data.get_temp::<bool>(touched_id).unwrap_or(false));
    let mut open = ui
        .memory(|m| m.data.get_temp::<bool>(open_id))
        .unwrap_or(running);
    if !running && !touched {
        open = false;
    }

    let kind: &str = match node.tool.as_str() {
        "read_file" | "read" => "读取文件",
        "write_file" | "write" => "写入文件",
        "replace_in_file" | "edit" => "修改文件",
        "list_files" | "list" => "查看目录",
        "search_files" | "search" => "搜索文件",
        // 完成态的标题直接用结果摘要（已执行命令 · 退出 N · Ns），
        // 执行中写「正在执行命令」，两种状态不会混成一个词
        "run_command" | "shell" | "run" => "正在执行命令",
        "set_plan" | "plan" => "更新计划",
        "web_fetch" | "fetch" => "读取网页",
        "browser" => "浏览网页",
        "install_skill" => "安装技能",
        other => other,
    };
    let is_cmd = matches!(node.tool.as_str(), "run_command" | "shell" | "run");

    // 标题：完成态直接展示工具的结果摘要（如「已读取 400 项文件列表」），
    // 执行态用「动作：参数」让用用户知道正在处理什么。
    let label = if running || node.state == ToolState::Pending {
        if node.meta.is_empty() {
            kind.to_string()
        } else {
            format!("{}：{}", kind, node.meta)
        }
    } else if !node.meta.is_empty() {
        node.meta.clone()
    } else {
        kind.to_string()
    };
    let font = Txt::Label.font();
    let gal = ui
        .painter()
        .layout_no_wrap(label.clone(), font.clone(), t::STEP_TX);
    let row_h = 28.0;

    // 右侧折叠箭头的宽度，用于裁切标题
    let tail_w = if expandable { 18.0 } else { 4.0 };
    let text_w = gal
        .size()
        .x
        .min(ui.available_width() - 24.0 - tail_w)
        .max(20.0);

    let (rect, resp) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), row_h),
        if expandable {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    if expandable && resp.clicked() {
        open = !open;
        ui.memory_mut(|m| {
            m.data.insert_temp(open_id, open);
            m.data.insert_temp(touched_id, true);
        });
    }
    if expandable && resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let hot = resp.hovered() & expandable;
    let p = crate::widgets::clip_at(ui, rect);
    // 悬浮只加深整行底色，不再画一个圆角方框：方框会像一张独立的卡片，
    // 和会话流的行式排版不搭。
    if hot {
        p.add(Shape::rect_filled(rect, Rounding::ZERO, t::ROW_HOVER));
    }
    let ink = if hot { t::STEP_TX_HOT } else { t::STEP_TX };

    // 状态图标：完成用对勾、执行中转圈、失败用斜杠、等待用空心圈
    let ic = Pos2::new(rect.left() + 10.0, rect.center().y);
    match node.state {
        ToolState::Ok => icons::check(&p, ic, 11.0, t::FAINT),
        ToolState::Err => {
            p.add(Shape::circle_stroke(
                ic,
                5.0,
                Stroke::new(1.3_f32, t::DEL_TX),
            ));
            icons::close(&p, ic, 5.0, t::DEL_TX);
        }
        ToolState::Running => {
            let ang = ui.input(|i| i.time) as f32 * 4.0;
            p.add(Shape::circle_stroke(
                ic,
                4.5,
                Stroke::new(1.2_f32, t::BORDER),
            ));
            let pts: Vec<Pos2> = (0..=8)
                .map(|i| {
                    let a = ang + i as f32 * 0.16;
                    Pos2::new(ic.x + 4.5 * a.cos(), ic.y + 4.5 * a.sin())
                })
                .collect();
            p.add(Shape::line(pts, Stroke::new(1.6_f32, t::ACCENT)));
        }
        ToolState::Pending => {
            p.add(Shape::circle_stroke(
                ic,
                4.5,
                Stroke::new(1.2_f32, t::FAINT),
            ));
        }
    }
    let text_x = rect.left() + 26.0;
    let clip = Rect::from_min_max(
        Pos2::new(text_x - 2.0, rect.top()),
        Pos2::new(text_x + text_w + 2.0, rect.bottom()),
    );
    // 统一走光学居中：所有行用同一个 `cy` 基准，
    // 之前这里单独叠加补偿而图标用几何中心，导致文字比左侧圆点低 1~2px。
    widgets::draw_text_centered_y(
        &crate::widgets::clip_at(ui, clip),
        text_x,
        rect.center().y,
        &label,
        font.clone(),
        ink,
    );
    if expandable {
        let cc = Pos2::new(rect.right() - 9.0, rect.center().y);
        if open {
            icons::chevron_up(&p, cc, 7.0, t::FAINT);
        } else {
            icons::chevron_down(&p, cc, 7.0, t::FAINT);
        }
    }
    if open & expandable {
        ui.add_space(3.0);
        // 执行中优先显示实时输出（终端效果），结果回来后再显示完整 detail
        let terminal = node.state == ToolState::Running && !node.live.is_empty();
        let body = if terminal {
            node.live.as_str()
        } else {
            node.detail.as_str()
        };
        // 从头显示几项：运行命令固定 12 项，其他工具 24 项（含空行），
        // 两者都给出「从第 N 项开始看」的手动入口。
        let default_take = if is_cmd { 12usize } else { 24usize };
        let page_id = egui::Id::new(("tool-page", &node.call));
        let mut start_line = ui
            .memory(|m| m.data.get_temp::<usize>(page_id))
            .unwrap_or(0);
        let lines: Vec<&str> = body.lines().collect();
        let total = lines.len();
        if start_line >= total {
            start_line = total.saturating_sub(1);
        }

        let fill = if is_cmd { t::CODE_BG } else { t::PANEL };
        egui::Frame::none()
            .fill(fill)
            .stroke(Stroke::new(1.0_f32, t::BORDER))
            .rounding(Rounding::same(10.0))
            .inner_margin(egui::Margin::symmetric(12.0, 10.0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                if is_cmd {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("bash")
                                .size(Txt::Micro.size())
                                .color(t::FAINT),
                        );
                    });
                    ui.add_space(2.0);
                } else if terminal {
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(11.0), Sense::hover());
                        let ang = ui.input(|i| i.time) as f32 * 4.0;
                        let c = r.center();
                        let rp = crate::widgets::clip_at(ui, r);
                        rp.add(Shape::circle_stroke(
                            c,
                            4.5,
                            Stroke::new(1.2_f32, t::BORDER),
                        ));
                        let pts: Vec<Pos2> = (0..=8)
                            .map(|i| {
                                let a = ang + i as f32 * 0.16;
                                Pos2::new(c.x + 4.5 * a.cos(), c.y + 4.5 * a.sin())
                            })
                            .collect();
                        rp.add(Shape::line(pts, Stroke::new(1.6_f32, t::ACCENT)));
                        ui.add_space(3.0);
                        ui.label(
                            RichText::new("终端输出")
                                .size(Txt::Micro.size())
                                .color(t::FAINT),
                        );
                    });
                    ui.add_space(3.0);
                }
                // 分段查看：默认只显示前 N 项，超出时给出翻页控制
                let end_line = (start_line + default_take).min(total);
                let slice_text = lines[start_line..end_line].join("\n");
                egui::ScrollArea::vertical()
                    .id_source(("tool-detail", &node.call))
                    .max_height(if is_cmd { 240.0 } else { 220.0 })
                    .auto_shrink([false, true])
                    .stick_to_bottom(terminal)
                    .show(ui, |ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(slice_text)
                                    .monospace()
                                    .size(Txt::Caption.size())
                                    .color(t::TEXT2),
                            )
                            .selectable(true)
                            .wrap(true),
                        );
                    });
                if total > default_take {
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "第 {}–{} / {} 项",
                                start_line + 1,
                                end_line,
                                total
                            ))
                            .size(Txt::Micro.size())
                            .color(t::FAINT),
                        );
                        if ui
                            .add(
                                egui::Button::new(RichText::new("上一页").size(Txt::Micro.size()))
                                    .fill(t::WHITE)
                                    .stroke(Stroke::new(1.0_f32, t::BORDER))
                                    .rounding(6.0),
                            )
                            .clicked()
                            && start_line > 0
                        {
                            start_line = start_line.saturating_sub(default_take);
                        }
                        if ui
                            .add(
                                egui::Button::new(RichText::new("下一页").size(Txt::Micro.size()))
                                    .fill(t::WHITE)
                                    .stroke(Stroke::new(1.0_f32, t::BORDER))
                                    .rounding(6.0),
                            )
                            .clicked()
                            && end_line < total
                        {
                            start_line = end_line;
                        }
                    });
                }
            });
        ui.memory_mut(|m| {
            m.data.insert_temp(page_id, start_line);
        });
    }
    ui.add_space(3.0);
}

fn render_diff(ui: &mut egui::Ui, d: &crate::events::Diff) {
    let font = Txt::Mono.font();
    let mut rows: Vec<(String, Color32, Color32)> = Vec::new();
    for line in &d.removed {
        rows.push((format!("- {}", line), t::DEL_TX, t::DEL_BG));
    }
    for line in &d.added {
        rows.push((format!("+ {}", line), t::GRN_CHIP_TX, t::GRN_CHIP_BG));
    }
    if rows.is_empty() {
        return;
    }
    let pad = 10.0;
    let header_h = 22.0;
    let line_h = 18.0;
    let card_w = (ui.available_width() - 24.0).max(200.0);
    let max_w = (card_w - pad * 2.0 - 8.0).max(160.0);
    let galleys: Vec<_> = rows
        .iter()
        .map(|(txt, color, _)| {
            ui.painter()
                .layout(txt.clone(), font.clone(), *color, max_w)
        })
        .collect();
    let card_h = header_h + galleys.iter().map(|g| g.size().y.max(line_h)).sum::<f32>() + pad * 2.0;
    let (row_rect, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), card_h), Sense::hover());
    let card = egui::Rect::from_min_size(
        Pos2::new(row_rect.left() + 22.0, row_rect.top()),
        Vec2::new(card_w, card_h),
    );
    let p = ui.painter();
    p.add(Shape::rect_filled(card, Rounding::same(10.0), t::PANEL));
    crate::widgets::stroke_rect(p, card, 10.0, t::BORDER);
    let hy = card.top() + pad + 8.0;
    crate::widgets::draw_text_centered_y(
        p,
        card.left() + pad,
        hy,
        &format!("+{}", d.added.len()),
        Txt::Micro.font(),
        t::GRN_CHIP_TX,
    );
    crate::widgets::draw_text_centered_y(
        p,
        card.left() + pad + 34.0,
        hy,
        &format!("-{}", d.removed.len()),
        Txt::Micro.font(),
        t::DEL_TX,
    );
    p.add(Shape::line_segment(
        [
            Pos2::new(card.left() + pad, card.top() + pad + header_h - 5.0),
            Pos2::new(card.right() - pad, card.top() + pad + header_h - 5.0),
        ],
        Stroke::new(1.0_f32, t::BORDER),
    ));
    let mut ly = card.top() + pad + header_h;
    for ((_, _, bg), g) in rows.iter().zip(galleys.iter()) {
        let h = g.size().y.max(line_h);
        let line_rect = egui::Rect::from_min_size(
            Pos2::new(card.left() + 6.0, ly),
            Vec2::new(card.width() - 12.0, h),
        );
        p.add(Shape::rect_filled(line_rect, Rounding::same(3.0), *bg));
        p.galley(Pos2::new(card.left() + pad, ly), g.clone(), t::TEXT2);
        ly += h;
    }
    ui.add_space(6.0);
}

fn render_approval(ui: &mut egui::Ui, a: &Approval, clicks: &mut Vec<(String, bool)>) {
    let amber = Color32::from_rgb(0xD9, 0x77, 0x06);
    egui::Frame::none()
        .fill(Color32::from_rgb(0xFF, 0xFB, 0xEB))
        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(0xF2, 0xD3, 0x8A)))
        .rounding(Rounding::same(10.0))
        .inner_margin(egui::Margin::symmetric(12.0, 10.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
                let p = crate::widgets::clip_at(ui, r);
                p.add(Shape::convex_polygon(
                    vec![
                        Pos2::new(r.center().x, r.top() + 2.0),
                        Pos2::new(r.right() - 1.0, r.bottom() - 3.0),
                        Pos2::new(r.left() + 1.0, r.bottom() - 3.0),
                    ],
                    Color32::from_rgb(0xFD, 0xE6, 0x8A),
                    Stroke::new(1.0_f32, amber),
                ));
                ui.add_space(4.0);
                let text_w = (ui.available_width() - 142.0).max(150.0);
                ui.allocate_ui_with_layout(
                    Vec2::new(text_w, 0.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.label(
                            RichText::new(format!("需要批准 · {}", a.action))
                                .size(Txt::Label.size())
                                .color(t::TEXT)
                                .strong(),
                        );
                        if !a.reason.is_empty() {
                            ui.add_space(2.0);
                            ui.label(
                                RichText::new(&a.reason)
                                    .size(Txt::Caption.size())
                                    .color(t::MUTED),
                            );
                        }
                    },
                );
                ui.with_layout(
                    egui::Layout::right_to_left(egui::Align::Center),
                    |ui| match a.responded {
                        Some(true) => {
                            ui.label(
                                RichText::new("已批准")
                                    .size(Txt::Label.size())
                                    .color(t::GRN_CHIP_TX),
                            );
                        }
                        Some(false) => {
                            ui.label(
                                RichText::new("已拒绝")
                                    .size(Txt::Label.size())
                                    .color(t::DEL_TX),
                            );
                        }
                        None => {
                            if ui
                                .add_sized(
                                    [56.0, 28.0],
                                    Button::new(
                                        RichText::new("批准")
                                            .size(Txt::Label.size())
                                            .color(Color32::WHITE),
                                    )
                                    .fill(t::ACCENT)
                                    .rounding(Rounding::same(7.0)),
                                )
                                .clicked()
                            {
                                clicks.push((a.request_id.clone(), true));
                            }
                            ui.add_space(2.0);
                            if ui
                                .add_sized(
                                    [56.0, 28.0],
                                    Button::new(
                                        RichText::new("拒绝")
                                            .size(Txt::Label.size())
                                            .color(t::TEXT2),
                                    )
                                    .fill(t::WHITE)
                                    .stroke(Stroke::new(1.0_f32, t::BORDER))
                                    .rounding(Rounding::same(7.0)),
                                )
                                .clicked()
                            {
                                clicks.push((a.request_id.clone(), false));
                            }
                        }
                    },
                );
            });
        });
    ui.add_space(6.0);
}

/// 执行中的状态块：品牌小方块 + 「01Code」+「已处理 Ns」+ 一条运行中的工具行。
///
/// 参考的是常见 Agent 界面那种「头像 + 名字 + 处理时长」的抬头，下面是
/// 正在跑的工具；比原来单独一行「正在执行 · 已用 12 秒」更贴合会话流，
/// 长时间任务也能一眼看到自己等了多久。
fn busy_line(ui: &mut egui::Ui, secs: u64, tool: Option<&str>) {
    let w = ui.available_width();
    let (head, _) = ui.allocate_exact_size(Vec2::new(w, 24.0), Sense::hover());
    let p = crate::widgets::clip_at(ui, head);
    let tile = Rect::from_center_size(
        Pos2::new(head.left() + 11.0, head.center().y),
        Vec2::splat(20.0),
    );
    crate::logo::paint_tile(&p, tile);
    crate::widgets::txt(
        &p,
        tile.right() + 9.0,
        head.center().y,
        "01Code",
        crate::widgets::Txt::Body,
        t::TEXT,
    );
    ui.add_space(2.0);

    // 时长行：短任务不显示秒数，避免一闪而过时出现「已处理 0s」
    if secs >= 1 {
        let (row, _) = ui.allocate_exact_size(Vec2::new(w, 22.0), Sense::hover());
        crate::widgets::txt(
            &crate::widgets::clip_at(ui, row),
            row.left() + 1.0,
            row.center().y,
            &fmt_elapsed(secs),
            crate::widgets::Txt::Label,
            t::FAINT,
        );
        ui.add_space(4.0);
    }

    // 运行中的工具行：终端图标 + 「运行 开始处理」+ 转圈
    let (row, _) = ui.allocate_exact_size(Vec2::new(w, 26.0), Sense::hover());
    let p = crate::widgets::clip_at(ui, row);
    let cy = row.center().y;
    icons::terminal(&p, Pos2::new(row.left() + 9.0, cy), 11.0, t::STEP_TX);
    // 显示真实正在跑的工具名，而不是笼统的「开始处理」
    let label = match tool {
        Some(name) => format!("正在执行 {}", tool_kind_label(name)),
        None => "正在执行任务".to_string(),
    };
    crate::widgets::txt(
        &p,
        row.left() + 24.0,
        cy,
        &label,
        crate::widgets::Txt::Label,
        t::STEP_TX,
    );
    let spin = Pos2::new(row.right() - 10.0, cy);
    let ang = ui.input(|i| i.time) as f32 * 4.0;
    p.add(Shape::circle_stroke(
        spin,
        5.5,
        Stroke::new(1.1_f32, t::BORDER),
    ));
    let pts: Vec<Pos2> = (0..=8)
        .map(|i| {
            let a = ang + i as f32 * 0.17;
            Pos2::new(spin.x + 5.5 * a.cos(), spin.y + 5.5 * a.sin())
        })
        .collect();
    p.add(Shape::line(pts, Stroke::new(1.7_f32, t::ACCENT)));
    ui.add_space(3.0);
}

/// 工具名 → 中文动作描述（与工具行标题同一套措辞）。
fn tool_kind_label(tool: &str) -> &str {
    match tool {
        "read_file" | "read" => "读取文件",
        "write_file" | "write" => "写入文件",
        "replace_in_file" | "edit" => "修改文件",
        "list_files" | "list" => "查看目录",
        "search_files" | "search" => "搜索文件",
        "run_command" | "shell" | "run" => "执行命令",
        "set_plan" | "plan" => "更新计划",
        "web_fetch" | "fetch" => "读取网页",
        "browser" => "浏览网页",
        "install_skill" => "安装技能",
        other => other,
    }
}

/// 耗时文案：<60s 用「已处理 12s」，更长用「已处理 1m11s」。
fn fmt_elapsed(secs: u64) -> String {
    if secs >= 60 {
        format!("已处理 {}m{}s", secs / 60, secs % 60)
    } else {
        format!("已处理 {secs}s")
    }
}

/// CPU/GPU 一样的数值量级：<1k 原样，<1M 用 k，<1G 用 M，再大用 B。
/// 只保留 1 位小数并去掉多余的 .0（1.0M → 1M）。
fn fmt_tokens(n: u64) -> String {
    // 整数运算做四舍五入（避免 1.45 → 1.4 的二进制浮点误差）
    if n >= 1_000_000_000 {
        let d = (n + 50_000_000) / 100_000_000;
        format_tenths(d, "B")
    } else if n >= 1_000_000 {
        let d = (n + 50_000) / 100_000;
        format_tenths(d, "M")
    } else if n >= 1_000 {
        let d = (n + 50) / 100;
        format_tenths(d, "k")
    } else {
        n.to_string()
    }
}

/// `d` 是「单位 × 10」的整数：`123` → "12.3"，`10` → "1"（去掉 .0）。
fn format_tenths(d: u64, unit: &str) -> String {
    if d.is_multiple_of(10) {
        format!("{}{unit}", d / 10)
    } else {
        format!("{}.{}{unit}", d / 10, d % 10)
    }
}

/// 回合结束汇总行：`已处理 12s · 消耗 Token 1.2M · 缓存命中 97.8% · 推理速度 45 Tok/s`
/// 缺失的统计项（未上报/算不出）直接省略。
fn format_turn_summary(s: &crate::events::TurnSummary) -> String {
    let mut out = fmt_elapsed(s.secs.max(1));
    if s.tokens > 0 {
        out.push_str(&format!(" · 消耗 Token {}", fmt_tokens(s.tokens)));
    }
    if let Some(hit) = s.cache_hit {
        out.push_str(&format!(" · 缓存命中 {hit:.1}%"));
    }
    if let Some(tps) = s.tps {
        out.push_str(&format!(" · 推理速度 {tps:.0} Tok/s"));
    }
    out
}

// ───────────────────────── 输入区 + 状态栏 ─────────────────────────

/// 圆角图片「完整显示」：在给定方框内等比缩放并居中，四周留白。
/// 缩略图统一方框后必须用它——直接拉伸会把人脸/截图压扁。
fn paint_image_contain(
    p: &egui::Painter,
    box_rect: Rect,
    tex: egui::TextureId,
    aspect: f32,
    radius: f32,
) {
    // 先垫一层浅底，让竖图/宽图两侧的留白不至于和背景糊在一起
    p.add(Shape::rect_filled(
        box_rect,
        Rounding::same(radius),
        t::PANEL,
    ));
    let (bw, bh) = (box_rect.width().max(1.0), box_rect.height().max(1.0));
    let ar = if aspect > 0.01 { aspect } else { 1.0 };
    let (w, h) = if bw / bh > ar {
        (bh * ar, bh)
    } else {
        (bw, bw / ar)
    };
    let inner = Rect::from_center_size(box_rect.center(), Vec2::new(w, h));
    paint_rounded_image(p, inner, tex, (radius * 0.6).min(w * 0.5).min(h * 0.5));
}

/// 圆角图片：用带 UV 的三角扇绘制，避免方正图片盖住圆角描边。
fn paint_rounded_image(p: &egui::Painter, rect: Rect, tex: egui::TextureId, radius: f32) {
    let r = radius.min(rect.width() * 0.5).min(rect.height() * 0.5);
    if rect.width() < 2.0 || rect.height() < 2.0 {
        return;
    }
    let uv_of = |q: Pos2| {
        Pos2::new(
            (q.x - rect.left()) / rect.width(),
            (q.y - rect.top()) / rect.height(),
        )
    };
    let c = rect.center();
    let mut mesh = egui::Mesh::with_texture(tex);
    mesh.vertices.push(egui::epaint::Vertex {
        pos: c,
        uv: uv_of(c),
        color: Color32::WHITE,
    });
    let arc = |center: Pos2, from: f32, to: f32, out: &mut Vec<Pos2>| {
        const STEPS: usize = 8;
        for i in 0..=STEPS {
            let a = from + (to - from) * (i as f32 / STEPS as f32);
            out.push(Pos2::new(center.x + a.cos() * r, center.y + a.sin() * r));
        }
    };
    let pi = std::f32::consts::PI;
    let mut pts: Vec<Pos2> = Vec::with_capacity(40);
    arc(
        Pos2::new(rect.left() + r, rect.top() + r),
        pi,
        1.5 * pi,
        &mut pts,
    );
    arc(
        Pos2::new(rect.right() - r, rect.top() + r),
        1.5 * pi,
        2.0 * pi,
        &mut pts,
    );
    arc(
        Pos2::new(rect.right() - r, rect.bottom() - r),
        0.0,
        0.5 * pi,
        &mut pts,
    );
    arc(
        Pos2::new(rect.left() + r, rect.bottom() - r),
        0.5 * pi,
        pi,
        &mut pts,
    );
    for q in &pts {
        mesh.vertices.push(egui::epaint::Vertex {
            pos: *q,
            uv: uv_of(*q),
            color: Color32::WHITE,
        });
    }
    let n = pts.len();
    for i in 0..n {
        mesh.add_triangle(0, 1 + i as u32, 1 + ((i + 1) % n) as u32);
    }
    p.add(Shape::mesh(mesh));
}

/// 待发送附件缩略图边长
const PENDING_THUMB: f32 = 56.0;
/// 待发送文件卡的固定高度
const PENDING_CHIP_H: f32 = 46.0;
/// 消息气泡上附件图片的边长：与文件卡同高，整排对齐
const ATTACH_BOX: f32 = 56.0;

/// 气泡上方/输入区里的一枚附件：有纹理就是图片缩略图，否则是文件卡
struct AttachChip {
    name: String,
    texture: Option<egui::TextureId>,
    size: Vec2,
    /// 图片原始宽高比，用于在固定方框里等比留白
    aspect: f32,
}

/// 文件扩展名 → (徽标底色, 徽标短标签)，让 PDF/表格/图片一眼可辨。
fn ext_badge(name: &str) -> (Color32, &'static str) {
    let lower = name.to_lowercase();
    let ext = lower.rsplit('.').next().unwrap_or("");
    let ext = if ext == lower { "" } else { ext };
    match ext {
        "pdf" => (Color32::from_rgb(0xE5, 0x48, 0x4D), "PDF"),
        "doc" | "docx" | "rtf" | "odt" | "pages" => (Color32::from_rgb(0x2F, 0x6B, 0xFF), "DOC"),
        "xls" | "xlsx" | "csv" | "tsv" | "ods" | "numbers" => {
            (Color32::from_rgb(0x0E, 0x9F, 0x6E), "XLS")
        }
        "ppt" | "pptx" | "odp" | "key" => (Color32::from_rgb(0xF2, 0x6B, 0x3A), "PPT"),
        "zip" | "rar" | "7z" | "gz" | "tar" | "xz" => (Color32::from_rgb(0x7A, 0x86, 0x99), "ZIP"),
        "md" | "markdown" => (Color32::from_rgb(0x47, 0x55, 0x69), "MD"),
        "txt" | "log" | "text" => (Color32::from_rgb(0x64, 0x74, 0x8B), "TXT"),
        "png" | "jpg" | "jpeg" | "webp" | "bmp" | "gif" | "svg" | "ico" => {
            (Color32::from_rgb(0xD6, 0x40, 0x9F), "IMG")
        }
        "mp3" | "wav" | "flac" | "m4a" | "ogg" => (Color32::from_rgb(0x9A, 0x5C, 0xF0), "AUD"),
        "mp4" | "mov" | "mkv" | "webm" | "avi" => (Color32::from_rgb(0x9A, 0x5C, 0xF0), "VID"),
        "rs" | "py" | "ts" | "tsx" | "js" | "jsx" | "go" | "java" | "c" | "cpp" | "h" | "hpp"
        | "cs" | "rb" | "php" | "swift" | "kt" | "json" | "toml" | "yaml" | "yml" | "xml"
        | "sh" | "bat" | "ps1" => (Color32::from_rgb(0x7C, 0x5C, 0xE6), "CODE"),
        _ => (Color32::from_rgb(0x8B, 0x99, 0xAD), "FILE"),
    }
}

/// 文件卡上显示的文件名（过长时截断，类型由徽标表达）
fn chip_label(name: &str) -> String {
    let chars: Vec<char> = name.chars().collect();
    if chars.len() <= 16 {
        return name.to_string();
    }
    let head: String = chars[..15].iter().collect();
    format!("{head}…")
}

/// 文件卡宽度：徽标 30 + 间距 + 文字（上限 132）
fn chip_width(ui: &egui::Ui, name: &str) -> f32 {
    let text = chip_label(name);
    let w = ui
        .fonts(|f| {
            f.layout_no_wrap(text, Txt::Caption.font(), t::TEXT2)
                .size()
                .x
        })
        .min(132.0);
    8.0 + 30.0 + 8.0 + w + 10.0
}

/// 画一枚文件卡：左侧彩色类型徽标 + 右侧文件名。
fn paint_file_chip(p: &egui::Painter, rect: Rect, name: &str, right_pad: f32) {
    p.add(Shape::rect_filled(rect, Rounding::same(10.0), t::WHITE));
    crate::widgets::stroke_rect(p, rect, 10.0, t::BORDER);
    let (color, label) = ext_badge(name);
    let badge = Rect::from_center_size(
        Pos2::new(rect.left() + 8.0 + 15.0, rect.center().y),
        Vec2::new(30.0, 30.0),
    );
    p.add(Shape::rect_filled(badge, Rounding::same(8.0), color));
    let font = FontId::proportional(if label.len() > 3 { 7.5 } else { 8.5 });
    // 徽标里的英文/数字用小一号字，按墨迹宽度居中
    let lw = p
        .layout_no_wrap(label.to_string(), font.clone(), Color32::WHITE)
        .size()
        .x;
    widgets::draw_text_centered_y(
        p,
        badge.center().x - lw * 0.5,
        badge.center().y,
        label,
        font,
        Color32::WHITE,
    );
    let clip = Rect::from_min_max(
        Pos2::new(badge.right() + 7.0, rect.top()),
        Pos2::new(rect.right() - right_pad, rect.bottom()),
    );
    crate::widgets::txt(
        &p.with_clip_rect(clip),
        badge.right() + 8.0,
        rect.center().y,
        &chip_label(name),
        crate::widgets::Txt::Caption,
        t::TEXT2,
    );
}

/// 用户消息气泡上方的附件排布（保持添加顺序）
fn bubble_attachments(ui: &egui::Ui, u: &crate::model::UserMsg) -> Vec<AttachChip> {
    let mut out: Vec<AttachChip> = Vec::new();
    for f in &u.files {
        let tex = u
            .images
            .iter()
            .find(|i| i.path == f.path)
            .and_then(|i| i.texture.as_ref());
        match tex {
            Some(t) => {
                let [tw, th] = t.size();
                // 图片统一成与文件卡同高的正方形方框，内部等比留白（letterbox），
                // 一排附件的高度就整齐了，不会被竖图或宽图拉出参差。
                out.push(AttachChip {
                    name: f.name.clone(),
                    texture: Some(t.id()),
                    size: Vec2::splat(ATTACH_BOX),
                    aspect: if th == 0 { 1.0 } else { tw as f32 / th as f32 },
                });
            }
            None => out.push(AttachChip {
                name: f.name.clone(),
                texture: None,
                size: Vec2::new(chip_width(ui, &f.name), PENDING_CHIP_H),
                aspect: 1.0,
            }),
        }
    }
    // 兼容旧历史（只有 images、没有 files）
    for img in &u.images {
        if u.files.iter().any(|f| f.path == img.path) {
            continue;
        }
        let Some(t) = &img.texture else { continue };
        let [tw, th] = t.size();
        out.push(AttachChip {
            name: img.name.clone(),
            texture: Some(t.id()),
            size: Vec2::splat(ATTACH_BOX),
            aspect: if th == 0 { 1.0 } else { tw as f32 / th as f32 },
        });
    }
    out
}

/// 输入框每行高度（pt）。与字号同源，放在这里而不是让 egui 按字体度量算：
/// 浏览器 textarea 用固定 line-height；固定后换行、光标与滚动位置都不随字体抖动。
const COMPOSER_LINE_H: f32 = 19.0;

fn composer(ui: &mut egui::Ui, model: &mut Model) {
    // ── IME 组合输入追踪 ──
    // egui 0.27 会把未上屏的拼音直接写进输入缓冲；此时若把 Enter 当发送，
    // 就会发出半截拼音并清掉刚上屏的汉字，表现为「中文输入不进去」。
    let now = ui.input(|i| i.time);
    let events = ui.input(|i| i.events.clone());
    let (composing, ime_at, ime_busy) = ime_tick(model.ime_composing, model.ime_at, &events, now);
    model.ime_at = ime_at;
    let composing = composing && !model.input.is_empty();
    model.ime_composing = composing;
    // 本帧只要有组合事件（含刚上屏的那一下），Enter 就交给输入法，不当作发送
    let ime_busy = ime_busy && model.modal.is_none();

    // 焦点蓝色描边 + 柔和光晕
    let glow = ui.ctx().animate_bool_with_time(
        egui::Id::new("composer-focus-ring"),
        model.composer_focused,
        0.15,
    );
    let border = widgets::lerp(t::BORDER_CARD, t::ACCENT_SOFT, glow.max(0.0));
    let shadow_color = if glow > 0.01 {
        Color32::from_rgba_unmultiplied(
            0xB7,
            0x7D,
            0x1E,
            (8.0 + 16.0 * glow).round().clamp(0.0, 255.0) as u8,
        )
    } else {
        Color32::from_rgba_unmultiplied(26, 22, 15, 14)
    };
    egui::Frame::none()
        .fill(t::WHITE)
        .stroke(Stroke::new(1.0_f32 + 0.2 * glow, border))
        .rounding(Rounding::same(22.0))
        .shadow(egui::epaint::Shadow {
            offset: Vec2::new(0.0, 2.0 + 3.0 * glow),
            blur: 10.0 + 10.0 * glow,
            spread: 0.0,
            color: shadow_color,
        })
        .inner_margin(egui::Margin {
            left: 16.0,
            right: 14.0,
            top: 12.0,
            bottom: 8.0,
        })
        .show(ui, |ui| {
            let modal_open = model.modal.is_some();
            // 编辑旧消息：顶部一条浅提示，明确「发送会回退到这条并丢弃之后的内容」
            if model.edit_turn.is_some() {
                let (r, _) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 24.0), Sense::hover());
                let p = crate::widgets::clip_at(ui, r);
                p.add(Shape::rect_filled(r, Rounding::same(8.0), t::WARN_BG));
                crate::widgets::txt(
                    &p,
                    r.left() + 10.0,
                    r.center().y,
                    "正在编辑历史信息",
                    crate::widgets::Txt::Caption,
                    t::WARN_TX,
                );
                let xr = Rect::from_center_size(
                    Pos2::new(r.right() - 12.0, r.center().y),
                    Vec2::splat(16.0),
                );
                let xresp = ui.interact(xr, ui.id().with("cancel-edit"), Sense::click());
                if xresp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                icons::close(
                    &crate::widgets::clip_at(ui, xr),
                    xr.center(),
                    8.0,
                    t::WARN_TX,
                );
                if xresp.clicked() {
                    model.cancel_edit();
                }
                ui.add_space(6.0);
            }
            // 待发送附件预览(单行横向滚动,图片缩略图 / 文件芯片,可移除)
            if !model.pending.is_empty() {
                let mut remove: Option<usize> = None;
                egui::ScrollArea::horizontal()
                    .id_source("pending-attachments")
                    .max_height(PENDING_THUMB + 6.0)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            for (i, att) in model.pending.iter().enumerate() {
                                let thumb = att.texture.is_some();
                                let size = if thumb {
                                    Vec2::splat(PENDING_THUMB)
                                } else {
                                    Vec2::new(chip_width(ui, &att.name) + 22.0, PENDING_CHIP_H)
                                };
                                let (r, _) = ui.allocate_exact_size(size, Sense::hover());
                                let p = crate::widgets::clip_at(ui, r);
                                match (&att.texture, thumb) {
                                    (Some(tex), true) => {
                                        paint_image_contain(&p, r, tex.id(), att.aspect(), 10.0);
                                        crate::widgets::stroke_rect(&p, r, 10.0, t::BORDER);
                                    }
                                    _ => paint_file_chip(&p, r, &att.name, 26.0),
                                }
                                // 移除按钮：缩略图压在右上角，文件卡放在右侧预留区
                                let xr = if thumb {
                                    egui::Rect::from_min_size(
                                        Pos2::new(r.right() - 16.0, r.top() - 2.0),
                                        Vec2::splat(17.0),
                                    )
                                } else {
                                    egui::Rect::from_center_size(
                                        Pos2::new(r.right() - 13.0, r.center().y),
                                        Vec2::splat(18.0),
                                    )
                                };
                                let xresp =
                                    ui.interact(xr, ui.id().with(("rm_att", i)), Sense::click());
                                if xresp.hovered() {
                                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                }
                                let p = crate::widgets::clip_at(ui, xr);
                                let hot = xresp.hovered();
                                p.add(Shape::circle_filled(
                                    xr.center(),
                                    7.0,
                                    if hot {
                                        Color32::from_rgb(0xDC, 0x26, 0x26)
                                    } else if thumb {
                                        Color32::from_rgba_unmultiplied(15, 23, 42, 175)
                                    } else {
                                        Color32::from_rgb(0xEE, 0xF2, 0xF7)
                                    },
                                ));
                                let ink = if hot || thumb {
                                    Color32::WHITE
                                } else {
                                    t::MUTED
                                };
                                let c = xr.center();
                                p.add(Shape::line_segment(
                                    [
                                        Pos2::new(c.x - 2.6, c.y - 2.6),
                                        Pos2::new(c.x + 2.6, c.y + 2.6),
                                    ],
                                    Stroke::new(1.4_f32, ink),
                                ));
                                p.add(Shape::line_segment(
                                    [
                                        Pos2::new(c.x + 2.6, c.y - 2.6),
                                        Pos2::new(c.x - 2.6, c.y + 2.6),
                                    ],
                                    Stroke::new(1.4_f32, ink),
                                ));
                                if xresp.clicked() {
                                    remove = Some(i);
                                }
                            }
                        });
                    });
                if let Some(i) = remove {
                    model.remove_attachment(i);
                }
                ui.add_space(6.0);
            }
            // 在 TextEdit 消费按键前拦截 Enter:提交消息,Shift+Enter 保留换行。
            // 组合输入中（composing）不拦截，Enter 交给输入法确认候选词。
            // 执行中同样允许发送：消息进队列，当前回合结束后自动接着跑
            let enter_now = if modal_open || composing || ime_busy || model.model_picker_open {
                false
            } else {
                ui.input_mut(|i| {
                    i.consume_key(egui::Modifiers::NONE, Key::Enter) && !i.modifiers.shift
                })
            };
            let hint = composer_hint(model);
            // 输入框固定行高：浏览器里 textarea/input 的 line-height 写死，egui 默认用
            // 「字体的 ascent + descent」，不同字体/系统字体差异很大。内置字体统一后
            // 再把行高钉死成同一个常量，光标、选中行和换行高度在任何 DPI 下完全一致。
            let mut input_layouter = |ui: &egui::Ui, text: &str, wrap_width: f32| {
                let mut job =
                    LayoutJob::simple(text.to_owned(), Txt::Title.font(), t::TEXT, wrap_width);
                for section in &mut job.sections {
                    section.format.line_height = Some(COMPOSER_LINE_H);
                }
                ui.fonts(|f| f.layout_job(job))
            };
            let resp = egui::ScrollArea::vertical()
                .id_source("composer-input-scroll")
                // 多行时撑到 160 再滚动：128 时写到第 6 行就开始滚，
                // 光标一动整段文字往上跳，像是「打字时字在往上跑」。
                .max_height(160.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut model.input)
                            .id_source("composer-input")
                            .hint_text(hint)
                            .font(Txt::Title.font())
                            .text_color(t::TEXT)
                            .desired_rows(1)
                            .margin(egui::Margin::symmetric(0.0, 2.0))
                            .frame(false)
                            .desired_width(f32::INFINITY)
                            .layouter(&mut input_layouter),
                    )
                })
                .inner;
            model.composer_focused = resp.has_focus();
            if std::mem::take(&mut model.focus_input) {
                resp.request_focus();
            }
            // 无其它焦点控件时,输入框自动聚焦(主输入位;弹窗打开时不抢焦点)
            if !modal_open && ui.memory(|m| m.focused().is_none()) {
                resp.request_focus();
            }
            let can_send = composer_can_send(model);
            if enter_now {
                if can_send {
                    model.user_submit();
                } else {
                    open_settings_for_input(model);
                }
            }
            ui.add_space(8.0);
            composer_bar(ui, model, can_send);
        });
}

/// 输入卡底栏：左「＋ / 权限」一组，右「模型 / 语音 / 发送」一组。
/// 两组分别贴边，中间空出来，避免窗口变窄时控件互相挤压。
fn composer_bar(ui: &mut egui::Ui, model: &mut Model, _can_send: bool) {
    let row_w = ui.available_width();
    let (row, _) = ui.allocate_exact_size(Vec2::new(row_w, 36.0), Sense::hover());
    let cy = row.center().y;
    // 发送按钮贴右边缘，先定它的位置，右侧其余控件往左排
    let send_r = Rect::from_center_size(Pos2::new(row.right() - 16.0, cy), Vec2::splat(32.0));
    let busy = model.active_busy();
    // 「有没有内容」只看输入框/待发附件，不受登录态影响；
    // 之前用 `can_send || has_content` 会把「有字但未登录」当成无内容而显示停止键。
    let has_text = composer_has_content(model);
    let can_submit = has_text & composer_can_send(model);
    // 执行中「有内容就发、没内容就停」。
    let show_send = !busy || has_text;
    let sresp = ui.interact(send_r, ui.id().with("composer-send"), Sense::click());
    if sresp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let sp = crate::widgets::clip_at(ui, send_r);
    let sfill = if show_send {
        if !has_text {
            Color32::from_rgb(0xE3, 0xDD, 0xD2)
        } else if sresp.hovered() {
            t::ACCENT_DEEP
        } else {
            t::ACCENT
        }
    } else {
        t::TEXT2
    };
    sp.add(Shape::circle_filled(send_r.center(), 16.0, sfill));
    if show_send {
        icons::send(
            &sp,
            send_r.center(),
            13.0,
            if has_text {
                Color32::WHITE
            } else {
                Color32::from_rgb(0xA3, 0x9D, 0x92)
            },
        );
    } else {
        icons::stop(&sp, send_r.center(), 13.0, Color32::WHITE);
    }
    if sresp.clicked() {
        if show_send {
            if can_submit {
                model.user_submit();
            } else {
                // 有字但不能发（未登录/同步中）：引导去配置，而不是静默失败
                open_settings_for_input(model);
            }
        } else {
            model.cancel_active();
        }
    }

    // 模型选择器 + 上下文仪表，右对齐到发送按钮左侧。
    // 关键：左右两组都放进同一高度的居中矩形，再各自用 Align::Center 排内部控件。
    // 之前两组直接吃整行高度，模型选择器与「标准工具」的垂直中心会差 1~2px。
    let right_limit = send_r.left() - 12.0;
    let reserved = right_limit - (row.left() + 40.0);
    if reserved > 200.0 {
        let mut child = ui.child_ui(
            centered_band(row.left() + 40.0, right_limit, cy),
            egui::Layout::right_to_left(egui::Align::Center),
        );
        child.spacing_mut().item_spacing.x = 6.0;
        super::model_picker::model_picker(&mut child, model);
        context_button(&mut child, model);
    }

    // 左下角：加号（无边框，参考形态就是一枚裸图标）
    // 离左边缘 18px：贴着圆角内壁会显得挤在角上（圆角半径 22）
    let plus_r = Rect::from_center_size(Pos2::new(row.left() + 18.0, cy), Vec2::splat(28.0));
    let presp = ui.interact(plus_r, ui.id().with("composer-plus"), Sense::click());
    let plus_hot = presp.hovered();
    if plus_hot {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let pp = crate::widgets::clip_at(ui, plus_r);
    if plus_hot {
        pp.add(Shape::circle_filled(plus_r.center(), 14.0, t::HOVER));
    }
    icons::plus(
        &pp,
        plus_r.center(),
        12.5,
        if plus_hot { t::TEXT } else { t::TEXT2 },
    );
    if presp.clicked() {
        let files = rfd::FileDialog::new()
            .set_title("选择文件或图片")
            .pick_files();
        if let Some(paths) = files {
            for path in paths {
                model.add_attachment(ui.ctx(), path);
            }
        }
    }
    // 「允许完全访问」型提示：贴着加号，用主题色的感叹号 + 文字，点开权限弹层
    let chip_left = plus_r.right() + 8.0;
    if right_limit - chip_left > 120.0 {
        let mut child = ui.child_ui(
            centered_band(chip_left, right_limit, cy),
            egui::Layout::left_to_right(egui::Align::Center),
        );
        access_mode_picker(&mut child, model);
        prompt_mode_chip(&mut child, model);
    }
}

/// 底栏控件统一的活动带：高度固定、垂直居中在 `cy` 上。
/// 左右两组都用它，才能保证「普通模式 / 标准工具」与「模型名 / 最高」严格同一条中线。
pub(crate) fn centered_band(left: f32, right: f32, cy: f32) -> Rect {
    const CTRL_H: f32 = 28.0;
    Rect::from_min_max(
        Pos2::new(left, cy - CTRL_H * 0.5),
        Pos2::new(right, cy + CTRL_H * 0.5),
    )
}

/// 真正的发送资格：会话可用 + 有内容。与"凭据是否就绪"分开，
/// 这样按钮在没内容时是灰的，有内容但缺凭据时是可点的琥珀色（点了引导去配置）。
fn composer_has_content(model: &Model) -> bool {
    !model.input.trim().is_empty() || !model.pending.is_empty()
}

fn composer_has_auth(model: &Model) -> bool {
    if !model.gateway_mode {
        return true;
    }
    let s = &model.settings;
    s.key_configured || crate::plugins::ready(&model.model_name)
}

fn composer_can_send(model: &Model) -> bool {
    let s = &model.settings;
    !(s.busy || s.logging_in) & composer_has_auth(model)
}

fn composer_hint(model: &Model) -> &'static str {
    const NORMAL: &str = "发送信息和创建任务";
    if !model.gateway_mode {
        return NORMAL;
    }
    let s = &model.settings;
    if !s.key_configured {
        // 与侧栏账户区保持一致：引导去登录言灵中转
        if crate::plugins::ready(&model.model_name) {
            return "可直接发送，或用插件模型开始对话";
        }
        return "请登录言灵中转账户后开始对话";
    }
    if s.logging_in {
        return "等待浏览器完成登录…";
    }
    if s.busy {
        return "正在同步账户…";
    }
    if model
        .transcript()
        .iter()
        .any(|i| matches!(i, Item::Approval(a) if a.responded.is_none()))
    {
        return "等待批准…";
    }
    if model.active_busy() {
        // 执行中照样可以发：消息进队列，回合结束自动接着跑
        return NORMAL;
    }
    NORMAL
}

fn open_settings_for_input(model: &mut Model) {
    // 插件模型缺凭据时直接把插件凭据窗口推到前台，比"跳设置页找入口"省一步
    if crate::plugins::model_meta(&model.model_name).is_some()
        & !crate::plugins::ready(&model.model_name)
    {
        if let Some((prefix, _)) = model.model_name.split_once('/') {
            if let Some(p) = crate::plugins::get(prefix) {
                model.plugin_auth = Some(crate::plugins::AuthPrompt {
                    plugin: p.id.clone(),
                    plugin_name: p.name.clone(),
                    reason: "还没配置该插件的 API Key".into(),
                });
                return;
            }
        }
    }
    model.modal = Some(crate::model::Modal::Settings);
}

/// 输入框右下角的模型选择器（完整列表，向上弹出）
/// 输入栏里的提示词风格标记：让当前是标准协议还是模拟协议一眼可见，
/// 点击即可切换（与模型弹层共用 set_prompt_mode，状态始终一致）。
/// 窄窗口下自动隐藏，避免挤压右侧发送按钮与模型入口。
fn prompt_mode_chip(ui: &mut egui::Ui, model: &mut Model) {
    if ui.available_width() < 340.0 {
        return;
    }
    let roleplay = model.settings.prompt_mode == 1;
    let label = model.settings.prompt_label();
    let text = if roleplay { t::GOLD_CHIP_TX } else { t::MUTED };
    // 与底栏其余控件统一 12px：混排字号会让同一条中线上的文字看起来错位
    let font = Txt::Label.font();
    let text_w = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), text)
        .size()
        .x;
    let width = (text_w + 20.0).clamp(66.0, 104.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 28.0), Sense::click());
    let p = crate::widgets::clip_at(ui, rect);
    let hover = resp.hovered();
    let bg = if roleplay {
        t::GOLD_CHIP_BG
    } else if hover {
        t::HOVER
    } else {
        Color32::TRANSPARENT
    };
    if bg != Color32::TRANSPARENT {
        p.add(Shape::rect_filled(rect, Rounding::same(9.0), bg));
    }
    if roleplay {
        // 描边走统一函数：内缩半个线宽，整条边框落在 rect 内；
        // 直接用 Shape::rect_stroke 的外圈半像素会被 `painter_at(rect)` 裁掉。
        widgets::stroke_rect(&p, rect, 9.0, t::GOLD_CHIP_BR);
    }
    widgets::draw_text_centered_y(
        &p,
        rect.center().x - text_w * 0.5,
        rect.center().y,
        label,
        font,
        text,
    );
    // 不再弹悬浮提示：标签本身就是「标准协议 / 模拟协议」，点一下即切换，
    // 再弹一层说明反而挡视线。
    if resp.clicked() {
        model.settings.set_prompt_mode(if roleplay { 0 } else { 1 });
    }
    ui.add_space(6.0);
}

/// 访问权限标签的横向骨架（相对标签左边缘的 x）：
/// 图标墨迹中心 / 文字起点。14pt 盾牌墨迹半宽约 5.3pt，右缘到文字约 5.2pt（≈参考图）。
const ACCESS_ICON_X: f32 = 12.0;
const ACCESS_TEXT_X: f32 = 22.5;
/// 图标尺寸：墨迹约 15×16.5，与 12pt 中文墨迹（约 12.8）的比例同参考图（13 / 12）。
const ACCESS_ICON_S: f32 = 14.0;
const ACCESS_CHEVRON_W: f32 = 8.0;
/// chevron 中心到右边缘的留白
const ACCESS_PAD_R: f32 = 9.0;
/// 文字右端到 chevron 墨迹左缘的最小间距（与图标/文字间距同一量级）
const ACCESS_TEXT_CHEVRON_GAP: f32 = 4.0;

/// 标签宽度 = 图标区 + 文字 + 文字/箭头间距 + chevron 半宽 + 右内边距，夹在 [84, 140]。
fn access_chip_width(text_w: f32) -> f32 {
    // 图标区 + 图标/文字间距 + 文字 + 文字/箭头最小间距 + chevron 半宽 + 右内边距；
    // 文字宽 0 时也要容得下图标与箭头，所以给一个下限（84）。
    let need =
        ACCESS_TEXT_X + text_w + ACCESS_TEXT_CHEVRON_GAP + ACCESS_PAD_R + ACCESS_CHEVRON_W * 0.5;
    need.clamp(84.0, 140.0)
}

fn access_mode_picker(ui: &mut egui::Ui, model: &mut Model) {
    let mode = model.settings.access_mode.min(2);
    let label = model.settings.access_label();
    let warn = mode > 0;
    let color = if warn { t::WARN_INK } else { t::MUTED };
    let font = Txt::Label.font();
    let text_w = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), color)
        .size()
        .x;
    let width = access_chip_width(text_w);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 28.0), Sense::click());
    let popup_id = egui::Id::new("composer-access-mode");
    // 演示钩子 C01_ACCESS_OPEN=1：把权限弹层强制打开，便于截图核对弹层排版。
    // 只在渲染前调用 open_popup；每帧打开会触发 egui 内部 popup 重算死循环。
    let force_open = std::env::var("C01_ACCESS_OPEN").is_ok();
    if force_open {
        ui.memory_mut(|m| m.open_popup(popup_id));
    }
    let open = ui.memory(|m| m.is_popup_open(popup_id)) || force_open;
    let hover = resp.hovered() || open;
    let p = crate::widgets::clip_at(ui, rect);
    if hover {
        p.add(Shape::rect_filled(rect, Rounding::same(9.0), t::HOVER));
    }
    if hover {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    // 图标走 `paint_icon` 统一入口：墨迹包围盒中心即调用点，无需手调上下偏移。
    // 访问权限提示用「盾牌 + 感叹号」（参考图），普通模式为空心盾牌。
    let icon_c = Pos2::new(rect.left() + ACCESS_ICON_X, rect.center().y);
    match mode {
        0 => icons::shield(&p, icon_c, ACCESS_ICON_S, t::MUTED),
        _ => icons::shield_alert(&p, icon_c, ACCESS_ICON_S, color),
    }
    // 与模型选择器同一套居中规则：galley 实测高度，左右两组文字才严格齐平
    widgets::draw_text_centered_y(
        &p,
        rect.left() + ACCESS_TEXT_X,
        rect.center().y,
        label,
        font,
        color,
    );
    icons::chevron_down(
        &p,
        Pos2::new(rect.right() - 9.0, rect.center().y),
        ACCESS_CHEVRON_W,
        t::FAINT,
    );
    if resp.clicked() {
        ui.memory_mut(|m| m.toggle_popup(popup_id));
    }
    let screen = ui.ctx().screen_rect();
    let left = resp
        .rect
        .left()
        .min(screen.right() - 308.0)
        .max(screen.left() + 8.0);
    let mut anchor = resp.clone();
    anchor.rect = Rect::from_min_max(
        Pos2::new(left, resp.rect.top()),
        Pos2::new(left + 300.0, resp.rect.bottom()),
    );
    anchor.interact_rect = anchor.rect;
    // 自绘弹层外框：不用 `popup_above_or_below_widget` 的 Frame::popup——
    // 它自带的边距/边框会与内容叠加，且内容区顶到边缘时顶部边框被描成一条灰线。
    // 这里统一由 Area + 自己的圆角白底卡片控制内边距，几何完全可预期。
    const POPUP_R: f32 = 10.0;
    let mut popup_rect = Rect::NOTHING;
    if open {
        let area = egui::Area::new(popup_id)
            .order(egui::Order::Foreground)
            .fixed_pos(Pos2::new(left, resp.rect.top() - 6.0))
            .pivot(Align2::LEFT_BOTTOM)
            .constrain(true)
            .show(ui.ctx(), |ui| {
                egui::Frame::none()
                    .fill(t::WHITE)
                    .stroke(Stroke::new(1.0_f32, t::BORDER))
                    .rounding(Rounding::same(12.0))
                    .shadow(egui::epaint::Shadow {
                        offset: Vec2::new(0.0, 8.0),
                        blur: 24.0,
                        spread: 0.0,
                        color: Color32::from_rgba_unmultiplied(15, 23, 42, 36),
                    })
                    .inner_margin(egui::Margin::symmetric(6.0, 6.0))
                    .show(ui, |ui| {
                        ui.set_width(296.0);
                        ui.set_min_width(296.0);
                        ui.set_max_width(296.0);
                        ui.spacing_mut().item_spacing.y = 0.0;
                        // 列表整体作为一块固定高度的区域分配：上下由 Frame 的对称
                        // 内边距（6px）包住，首行顶 / 末行底到卡片边缘严格相等，
                        // 不再依赖 add_space 与隐式间距叠加。
                        const ROW_H: f32 = 46.0;
                        const ROW_GAP: f32 = 2.0;
                        const ROW_COUNT: usize = 3;
                        let total_h = ROW_H * ROW_COUNT as f32 + ROW_GAP * (ROW_COUNT - 1) as f32;
                        let (block, _) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), total_h),
                            Sense::hover(),
                        );
                        for (i, (name, desc)) in [
                            ("普通模式", "有变更时询问是否同意"),
                            ("自主模式", "有风险时询问"),
                            ("完全访问", "拥有电脑最高权限，可操作任何文件与命令"),
                        ]
                        .iter()
                        .enumerate()
                        {
                            let selected = i == mode;
                            let r = Rect::from_min_size(
                                Pos2::new(block.left(), block.top() + i as f32 * (ROW_H + ROW_GAP)),
                                Vec2::new(block.width(), ROW_H),
                            );
                            let row = ui.interact(
                                r,
                                ui.id().with(("composer-access-row", i)),
                                Sense::click(),
                            );
                            let cy = r.center().y;
                            // 左右各内缩 POPUP_R，既保留卡片式留白，也让选中底色不贴弹层边缘
                            let card = Rect::from_min_max(
                                Pos2::new(r.left() + POPUP_R, r.top()),
                                Pos2::new(r.right() - POPUP_R, r.bottom()),
                            );
                            if selected || row.hovered() {
                                ui.painter().add(Shape::rect_filled(
                                    card,
                                    Rounding::same(8.0),
                                    if selected { t::ACCENT_SOFT } else { t::HOVER },
                                ));
                            }
                            let pr = crate::widgets::clip_at(ui, r);
                            let warn = i > 0;
                            let icon_color = if warn {
                                Color32::from_rgb(0xB4, 0x53, 0x09)
                            } else {
                                t::MUTED
                            };
                            let ic = Pos2::new(card.left() + 16.0, cy);
                            if warn {
                                icons::shield_alert(&pr, ic, 15.0, icon_color);
                            } else {
                                icons::shield(&pr, ic, 15.0, icon_color);
                            }
                            // 名称 13px（比弹层外 12px 的标签大一号）：与描述 11.5px 共用
                            // 「名称 + 描述」整体块垂直居中。整块墨迹高约 27px（±13.5），
                            // 取 name_cy = cy - 7、desc_cy = cy + 10，上下各留约 9.5px 对称留白。
                            let name_cy = cy - 7.0;
                            let desc_cy = cy + 10.0;
                            crate::widgets::txt(
                                &pr,
                                card.left() + 32.0,
                                name_cy,
                                name,
                                crate::widgets::Txt::Body,
                                if selected { t::ACCENT_INK } else { t::TEXT },
                            );
                            crate::widgets::txt(
                                &pr,
                                card.left() + 32.0,
                                desc_cy,
                                desc,
                                crate::widgets::Txt::Caption,
                                t::MUTED,
                            );
                            if selected {
                                pr.add(Shape::circle_filled(
                                    Pos2::new(card.right() - 14.0, cy),
                                    3.0,
                                    t::ACCENT,
                                ));
                            }
                            if row.clicked() {
                                model.settings.set_access_mode(i);
                                ui.memory_mut(|m| m.close_popup());
                            }
                        }
                    });
            });
        popup_rect = area.response.rect;
    }
    // 同模型选择器：Esc 或点击弹层 / 触发器以外的任意位置即关闭选项框
    if open && !force_open {
        let escape = ui.ctx().input(|i| i.key_pressed(egui::Key::Escape));
        let clicked_out = ui.ctx().input(|i| {
            i.pointer.any_click()
                && i.pointer.interact_pos().is_some_and(|pos| {
                    !popup_rect.expand(4.0).contains(pos) && !resp.rect.contains(pos)
                })
        });
        if escape || clicked_out {
            ui.memory_mut(|m| m.close_popup());
        }
    }
}

fn ctx_limit(model: &Model) -> f32 {
    let synced = model.settings.context_limit(&model.model_name);
    if model.ctx_limit > 0.0 {
        model.ctx_limit
    } else if synced > 0.0 {
        synced
    } else {
        200_000.0
    }
}

/// 上下文容量的紧凑标注：≥1M 用 `M`（1M / 1.5M / 2M），≥1k 用 `k`（128k / 200k），
/// 否则整数。与插件页/模型选择器 `fmt_ctx_num` 同一套量级。
fn fmt_ctx(v: f32) -> String {
    if !v.is_finite() || v <= 0.0 {
        return "0".into();
    }
    // 按最终展示精度（M 保留 1 位、k 取整）判断量级：998k/999k 归入 M 侧并四舍五入，
    // 避免出现「1000k」这种多一位写法；1_450_000 → 1.5M，1_000_000 → 1M。
    if v >= 999_600.0 {
        let m = (v / 1_000_000.0 * 10.0).round() / 10.0;
        if (m - m.round()).abs() < 0.05 {
            format!("{:.0}M", m.round())
        } else {
            format!("{m:.1}M")
        }
    } else if v >= 999.5 {
        format!("{:.0}k", (v / 1_000.0).round())
    } else {
        format!("{v:.0}")
    }
}

/// 输入框右下角、模型选择左侧的上下文容量圆环按钮。
fn context_button(ui: &mut egui::Ui, model: &mut Model) {
    // 上下文估算与账号无关：插件模型同样有上下文上限，没登录也要能看到用量
    if model.modal.is_some() {
        return;
    }
    let now = ui.input(|i| i.time);
    // 与左右其它控件同高，避免 Align::Center 的基准被 30/28 的差异顶偏
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
    let hovered = resp.hovered();
    if hovered || resp.clicked() {
        model.ctx_popup_last = now;
    }
    let open = hovered || resp.clicked() || now - model.ctx_popup_last < 0.28;
    let p = crate::widgets::clip_at(ui, rect);
    p.circle_filled(
        rect.center(),
        14.0,
        if hovered || open { t::HOVER } else { t::WHITE },
    );
    p.circle_stroke(rect.center(), 14.0, Stroke::new(1.0_f32, t::BORDER));
    let pct = (model.ctx_used / ctx_limit(model).max(1.0)).clamp(0.0, 1.0);
    let color = if pct >= 0.9 {
        t::DEL_TX
    } else if pct >= 0.7 {
        Color32::from_rgb(0xB4, 0x53, 0x09)
    } else {
        t::ACCENT
    };
    p.circle_stroke(rect.center(), 8.0, Stroke::new(2.0_f32, t::SELECTED));
    if pct > 0.001 {
        let tau = std::f32::consts::TAU;
        let start = -std::f32::consts::FRAC_PI_2;
        let points: Vec<Pos2> = (0..=28)
            .map(|i| {
                let a = start + tau * pct * i as f32 / 28.0;
                Pos2::new(
                    rect.center().x + a.cos() * 8.0,
                    rect.center().y + a.sin() * 8.0,
                )
            })
            .collect();
        p.add(Shape::line(points, Stroke::new(2.0_f32, color)));
    }
    p.circle_filled(rect.center(), 1.8, color);
    if open {
        let popup = context_popup(ui.ctx(), model, rect);
        if popup.hovered() {
            model.ctx_popup_last = now;
        }
    }
}

fn context_popup(ctx: &egui::Context, model: &Model, anchor: Rect) -> egui::Response {
    let used = model.ctx_used.max(0.0);
    let limit = ctx_limit(model).max(1.0);
    let pct = (used / limit * 100.0).max(0.0);
    let sum = model.ctx_messages + model.ctx_tools + model.ctx_skills + model.ctx_system;
    let other = (used - sum).max(0.0);
    let area = egui::Area::new(egui::Id::new("context-capacity-popup"))
        .order(egui::Order::Foreground)
        .fixed_pos(anchor.right_top() + Vec2::new(0.0, -7.0))
        .pivot(Align2::RIGHT_BOTTOM)
        .constrain(true)
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style())
                .fill(t::WHITE)
                .stroke(Stroke::new(1.0_f32, t::BORDER))
                .rounding(Rounding::same(12.0))
                .inner_margin(egui::Margin::symmetric(14.0, 12.0))
                .show(ui, |ui| {
                    ui.set_width(292.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("上下文容量")
                                .size(Txt::Section.size())
                                .color(t::TEXT)
                                .strong(),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                RichText::new(format!(
                                    "{}/{} ({:.1}%)",
                                    fmt_ctx(used),
                                    fmt_ctx(limit),
                                    pct
                                ))
                                .size(Txt::Micro.size())
                                .color(t::MUTED),
                            );
                            // 上限是上游实测来的就标一下，免得用户以为是本地写死的
                            if crate::plugins::live_known(&model.model_name)
                                & !model.settings.model_meta.contains_key(&model.model_name)
                            {
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new("上游实测")
                                        .size(Txt::Badge.size())
                                        .color(t::GRN_CHIP_TX),
                                );
                            }
                        });
                    });
                    ui.add_space(8.0);
                    let (bar, _) = ui
                        .allocate_exact_size(Vec2::new(ui.available_width(), 7.0), Sense::hover());
                    let p = crate::widgets::clip_at(ui, bar);
                    p.add(Shape::rect_filled(bar, Rounding::same(3.5), t::SELECTED));
                    let fill = (bar.width() * pct / 100.0).clamp(0.0, bar.width());
                    if fill > 0.5 {
                        let r =
                            Rect::from_min_size(bar.min, Vec2::new(fill.max(7.0), bar.height()));
                        p.add(Shape::rect_filled(
                            r,
                            Rounding::same(3.5),
                            if pct >= 90.0 { t::DEL_TX } else { t::ACCENT },
                        ));
                    }
                    ui.add_space(9.0);
                    let rows = [
                        ("消息", model.ctx_messages, t::ACCENT_DEEP),
                        ("系统工具", model.ctx_tools, t::ACCENT),
                        (
                            "技能",
                            model.ctx_skills,
                            Color32::from_rgb(0x5B, 0x8D, 0xF5),
                        ),
                        (
                            "系统提示词",
                            model.ctx_system,
                            Color32::from_rgb(0x8F, 0xB2, 0xF8),
                        ),
                        ("其他", other, Color32::from_rgb(0xC3, 0xD6, 0xFA)),
                    ];
                    for (name, value, color) in rows {
                        ctx_row(ui, name, value, used, color);
                    }
                    ui.add_space(4.0);
                    ui.separator();
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("本次缓存命中率")
                                .size(Txt::Micro.size())
                                .color(t::MUTED),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let text = model
                                .ctx_cache_hit
                                .map(|v| format!("{v:.1}%"))
                                .unwrap_or_else(|| "—".into());
                            ui.label(RichText::new(text).size(Txt::Micro.size()).color(t::TEXT2));
                        });
                    });
                });
        });
    area.response
}

fn ctx_row(ui: &mut egui::Ui, name: &str, value: f32, total: f32, color: Color32) {
    let pct = if total > 0.0 {
        (value / total * 100.0).clamp(0.0, 100.0)
    } else {
        0.0
    };
    ui.horizontal(|ui| {
        let (dot, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
        ui.painter().circle_filled(dot.center(), 3.0, color);
        ui.label(RichText::new(name).size(Txt::Micro.size()).color(t::TEXT2));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                RichText::new(format!("{pct:.1}%"))
                    .size(Txt::Micro.size())
                    .color(t::MUTED),
            );
        });
    });
}

/// IME 组合输入状态机：返回 (是否正在组合, 最近一次组合事件时间)。
///
/// egui 0.27 在组合输入期间把拼音写进文本缓冲，必须判断「Enter 是不是在选候选词」，
/// 否则会把半截拼音当成消息发出去。`CompositionEnd` 表示上屏完成；Esc 取消组合时
/// winit 不保证补发结束事件，因此 4 秒无新事件视为组合已结束。
fn ime_tick(prev: bool, prev_at: f64, events: &[egui::Event], now: f64) -> (bool, f64, bool) {
    let mut composing = prev;
    let mut touched = false;
    for ev in events {
        match ev {
            egui::Event::CompositionStart => {
                composing = true;
                touched = true;
            }
            egui::Event::CompositionUpdate(text) => {
                if !text.is_empty() {
                    composing = true;
                }
                touched = true;
            }
            egui::Event::CompositionEnd(_) => {
                composing = false;
                touched = true;
            }
            // 鼠标点击一般意味着确认/放弃候选，直接按组合结束处理
            egui::Event::PointerButton { .. } => composing = false,
            _ => {}
        }
    }
    let at = if touched { now } else { prev_at };
    if !touched && composing && now - prev_at > 4.0 {
        composing = false;
    }
    (composing, at, touched)
}

#[cfg(test)]
mod tests {
    use super::ime_tick;
    use eframe::egui::Event;

    #[test]
    fn fmt_ctx_uses_m_and_k_scales() {
        use super::fmt_ctx;
        // < 1000：整数
        assert_eq!(fmt_ctx(0.0), "0");
        assert_eq!(fmt_ctx(858.0), "858");
        // k：千位取整，不出现 1000k
        assert_eq!(fmt_ctx(1_000.0), "1k");
        assert_eq!(fmt_ctx(64_000.0), "64k");
        assert_eq!(fmt_ctx(128_000.0), "128k");
        assert_eq!(fmt_ctx(200_000.0), "200k");
        assert_eq!(fmt_ctx(998_000.0), "998k");
        assert_eq!(fmt_ctx(999_000.0), "999k");
        // 999_600 起进入 M 侧，四舍五入成 1M 而不是 1000k
        assert_eq!(fmt_ctx(999_600.0), "1M");
        // M：1M / 1.5M / 2M，整数不带 .0
        assert_eq!(fmt_ctx(1_000_000.0), "1M");
        assert_eq!(fmt_ctx(1_048_576.0), "1M");
        assert_eq!(fmt_ctx(2_000_000.0), "2M");
        assert_eq!(fmt_ctx(1_450_000.0), "1.5M");
        assert_eq!(fmt_ctx(2_500_000.0), "2.5M");
        assert_eq!(fmt_ctx(10_000_000.0), "10M");
        // 异常输入不产生 NaN/负号
        assert_eq!(fmt_ctx(f32::NAN), "0");
        assert_eq!(fmt_ctx(-5.0), "0");
    }

    #[test]
    fn access_chip_width_keeps_icon_and_chevron_inside() {
        use super::{
            access_chip_width, ACCESS_CHEVRON_W, ACCESS_ICON_S, ACCESS_ICON_X, ACCESS_TEXT_X,
        };
        // 盾牌图标墨迹实际半宽约 0.34s + 线宽/2；不能压到文字起点
        let icon_half = ACCESS_ICON_S * 0.34 + 0.65;
        assert!(
            ACCESS_ICON_X + icon_half < ACCESS_TEXT_X,
            "图标墨迹与文字间距不足: {} vs {}",
            ACCESS_ICON_X + icon_half,
            ACCESS_TEXT_X
        );
        // 图标右缘到文字左缘约 3.5~9pt（参考图含字距约 8px / 12pt）
        let gap = ACCESS_TEXT_X - (ACCESS_ICON_X + icon_half);
        assert!(
            (3.0..=9.0).contains(&gap),
            "图标与文字间距 {gap}pt 不合参考图"
        );
        // 4 个 12pt 汉字约 48pt：所需宽 82.5 被下限 84 兜住；6 个字约 72pt 给 106.5pt；
        // 更长只受上限 140 约束。文字由 `draw_text_centered_y` 直接画、不做省略，
        // 所以宽度公式必须保证「文字起点 + 文字宽」不压到 chevron。
        for text_w in [0.0_f32, 24.0, 48.0, 56.0, 72.0, 96.0, 200.0] {
            let w = access_chip_width(text_w);
            assert!((84.0..=140.0).contains(&w), "宽度越界 {w}");
            // 文字起点 + 文本宽不能压到右侧 chevron 内侧
            let chevron_inner = w - 9.0 - ACCESS_CHEVRON_W * 0.5;
            assert!(
                ACCESS_TEXT_X + text_w <= chevron_inner + 0.01 || w >= 140.0,
                "text_w={text_w} w={w} 文字与箭头重叠"
            );
        }
    }

    #[test]
    fn fmt_tokens_scales_k_m_and_strips_trailing_zero() {
        use super::fmt_tokens;
        assert_eq!(fmt_tokens(0), "0");
        assert_eq!(fmt_tokens(857), "857");
        assert_eq!(fmt_tokens(999), "999");
        assert_eq!(fmt_tokens(1_000), "1k");
        assert_eq!(fmt_tokens(1_500), "1.5k");
        assert_eq!(fmt_tokens(128_400), "128.4k");
        assert_eq!(fmt_tokens(999_000), "999k");
        assert_eq!(fmt_tokens(1_000_000), "1M");
        assert_eq!(fmt_tokens(1_284_000), "1.3M");
        assert_eq!(fmt_tokens(1_450_000), "1.5M");
        assert_eq!(fmt_tokens(2_000_000), "2M");
        assert_eq!(fmt_tokens(12_300_000), "12.3M");
        assert_eq!(fmt_tokens(1_500_000_000), "1.5B");
    }

    #[test]
    fn turn_summary_line_contains_only_present_stats() {
        use super::format_turn_summary;
        use crate::events::TurnSummary;
        let all = TurnSummary {
            secs: 12,
            tokens: 1_284_000,
            cache_hit: Some(97.8),
            tps: Some(46.2),
        };
        let line = format_turn_summary(&all);
        assert_eq!(
            line,
            "已处理 12s · 消耗 Token 1.3M · 缓存命中 97.8% · 推理速度 46 Tok/s"
        );
        // 只上报缓存命中：不编造 token 与速度
        let only_hit = TurnSummary {
            secs: 65,
            tokens: 0,
            cache_hit: Some(50.0),
            tps: None,
        };
        assert_eq!(
            format_turn_summary(&only_hit),
            "已处理 1m5s · 缓存命中 50.0%"
        );
        // 什么都没有：只剩耗时
        let bare = TurnSummary {
            secs: 3,
            tokens: 0,
            cache_hit: None,
            tps: None,
        };
        assert_eq!(format_turn_summary(&bare), "已处理 3s");
    }

    #[test]
    fn ime_tracks_composition_until_commit() {
        let mut state = (false, 0.0);
        for (i, ev) in [
            Event::CompositionStart,
            Event::CompositionUpdate("niao".into()),
            Event::CompositionUpdate("niao hao".into()),
        ]
        .into_iter()
        .enumerate()
        {
            let next = ime_tick(state.0, state.1, &[ev], 1.0 + i as f64);
            assert!(next.2, "本帧出现了组合事件");
            state = (next.0, next.1);
            assert!(state.0, "组合输入中应为 true");
        }
        let (composing, _, touched) = ime_tick(
            state.0,
            state.1,
            &[Event::CompositionEnd("你好".into())],
            9.0,
        );
        assert!(!composing, "上屏后应结束组合");
        assert!(touched, "上屏这一帧仍算输入法帧");
    }

    #[test]
    fn ime_expires_without_end_event() {
        // 模拟按 Esc 取消：winit 不发 CompositionEnd，4 秒后自动失效
        let (composing, at, _) = ime_tick(true, 10.0, &[], 11.0);
        assert!(composing, "刚取消还不能立刻失效");
        assert!((at - 10.0).abs() < f64::EPSILON);
        let (composing, _, _) = ime_tick(true, 10.0, &[], 14.5);
        assert!(!composing, "超时后应视为组合结束");
    }

    #[test]
    fn ime_pointer_press_ends_composition() {
        let (composing, _, _) = ime_tick(
            true,
            5.0,
            &[Event::PointerButton {
                pos: eframe::egui::Pos2::ZERO,
                button: eframe::egui::PointerButton::Primary,
                pressed: true,
                modifiers: eframe::egui::Modifiers::NONE,
            }],
            5.1,
        );
        assert!(!composing);
    }

    #[test]
    fn ime_empty_preedit_keeps_previous_state() {
        let (composing, at, _) =
            ime_tick(true, 3.0, &[Event::CompositionUpdate(String::new())], 3.5);
        assert!(composing);
        assert!((at - 3.5).abs() < f64::EPSILON);
    }
}
