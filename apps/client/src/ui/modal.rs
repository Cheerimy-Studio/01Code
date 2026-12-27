use crate::{
    model::{Modal, Model},
    theme as t,
};
use eframe::egui::{self, Align2, RichText, Stroke, Vec2};

/// 设置项左侧标签：与 24px 按钮同高、按矢量光学中线垂直居中，
/// 避免默认 Label 行盒让文字比按钮中心略偏上。
fn retry_label(ui: &mut egui::Ui, text: &str) {
    let font = Txt::Caption.font();
    let w = ui
        .painter()
        .layout_no_wrap(text.to_string(), font.clone(), t::TEXT2)
        .size()
        .x
        .ceil();
    let (r, _) = ui.allocate_exact_size(Vec2::new(w, 24.0), egui::Sense::hover());
    let p = crate::widgets::clip_at(ui, r);
    let cy = r.center().y;
    crate::widgets::draw_text_centered_y(&p, r.left(), cy, text, font, t::TEXT2);
}

pub fn show(ctx: &egui::Context, model: &mut Model) {
    if model.modal.is_some() {
        egui::Area::new(egui::Id::new("modal-mask"))
            .order(egui::Order::Middle)
            .fixed_pos(ctx.screen_rect().min)
            .show(ctx, |ui| {
                let (r, _) =
                    ui.allocate_exact_size(ctx.screen_rect().size(), egui::Sense::click_and_drag());
                ui.painter()
                    .rect_filled(r, 0.0, egui::Color32::from_black_alpha(60));
            });
    }
    match model.modal {
        Some(Modal::Settings) => settings_window(ctx, model),
        None => {}
    }
}

use crate::widgets::Txt;

fn settings_window(ctx: &egui::Context, model: &mut Model) {
    let screen = ctx.screen_rect().size();
    let width = (screen.x - 80.0).clamp(280.0, 720.0);
    let max_h = (screen.y - 140.0).clamp(240.0, 600.0);
    let mut open = true;
    let mut close = false;
    egui::Window::new("设置")
        .open(&mut open)
        .title_bar(false)
        .frame(
            egui::Frame::window(&ctx.style())
                .fill(t::WHITE)
                .rounding(12.0)
                .shadow(egui::epaint::Shadow {
                    offset: Vec2::new(0.0, 8.0),
                    blur: 26.0,
                    spread: 0.0,
                    color: egui::Color32::from_rgba_unmultiplied(15, 23, 42, 32),
                })
                .inner_margin(16.0),
        )
        .collapsible(false)
        .resizable(false)
        .default_width(width)
        .max_width(width)
        .max_height(max_h)
        .anchor(Align2::CENTER_TOP, Vec2::new(0.0, 48.0))
        .constrain_to(ctx.screen_rect())
        .show(ctx, |ui| {
            ui.allocate_ui_with_layout(
                Vec2::new(ui.available_width(), 34.0),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.label(RichText::new("设置").size(Txt::Display.size()).strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("关闭")
                                        .size(Txt::Label.size())
                                        .color(t::TEXT2),
                                )
                                .fill(t::WHITE)
                                .stroke(Stroke::new(1.0_f32, t::BORDER))
                                .rounding(8.0)
                                .min_size(Vec2::new(72.0, 30.0)),
                            )
                            .clicked()
                        {
                            close = true;
                        }
                    });
                },
            );
            ui.add_space(8.0);
            let s = &mut model.settings;
            egui::ScrollArea::vertical()
                .id_source("settings-content")
                .max_height((max_h - 120.0).max(120.0))
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.set_min_width((width - 28.0).max(240.0));
                    ui.add_space(10.0);
                    ui.add_enabled_ui(!s.busy, |ui| {
                        ui.label(
                            RichText::new("OpenAI 兼容 API 地址")
                                .size(Txt::Caption.size())
                                .color(t::FAINT),
                        );
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            let width = (ui.available_width() - 76.0).max(120.0);
                            if ui
                                .add(
                                    egui::TextEdit::singleline(&mut s.base_url_draft)
                                        .desired_width(width)
                                        .hint_text("https://example.com/v1"),
                                )
                                .changed()
                            {
                                s.address_edited();
                            }
                            if ui
                                .add_enabled(
                                    s.gateway_edited(),
                                    egui::Button::new("保存").min_size(Vec2::new(64.0, 28.0)),
                                )
                                .clicked()
                            {
                                s.apply_base_url();
                            }
                        });
                    });
                    if !s.status.is_empty() {
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(&s.status)
                                .size(Txt::Caption.size())
                                .color(t::TEXT2),
                        );
                    }
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        ui.heading(if s.key_configured {
                            "模型服务"
                        } else {
                            "连接模型服务"
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if s.key_configured {
                                egui::Frame::none()
                                    .fill(t::GRN_CHIP_BG)
                                    .stroke(Stroke::new(1.0_f32, t::GRN_CHIP_BR))
                                    .rounding(999.0)
                                    .inner_margin(egui::Margin::symmetric(9.0, 3.0))
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new("已连接")
                                                .size(Txt::Caption.size())
                                                .color(t::GRN_CHIP_TX),
                                        );
                                    });
                            }
                        });
                    });
                    if s.key_configured {
                        ui.add_space(10.0);
                        egui::Frame::none()
                            .fill(t::PANEL)
                            .stroke(Stroke::new(1.0_f32, t::BORDER))
                            .rounding(12.0)
                            .inner_margin(egui::Margin::symmetric(14.0, 12.0))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                let host = s.gateway_host();
                                ui.label(
                                    RichText::new(if host.is_empty() {
                                        s.base_url.clone()
                                    } else {
                                        host
                                    })
                                    .size(Txt::Title.size())
                                    .color(t::TEXT)
                                    .strong(),
                                );
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new(format!(
                                        "API Key 已保存 · 可用模型 {} 个",
                                        s.models.len()
                                    ))
                                    .size(Txt::Caption.size())
                                    .color(t::MUTED),
                                );
                            });
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 10.0;
                            ui.add_enabled_ui(!s.busy && !s.gateway_edited(), |ui| {
                                if ui
                                    .add_sized(
                                        [104.0, 34.0],
                                        egui::Button::new(
                                            RichText::new("刷新模型")
                                                .size(Txt::Label.size())
                                                .color(t::TEXT2),
                                        )
                                        .fill(t::WHITE)
                                        .stroke(Stroke::new(1.0_f32, t::BORDER))
                                        .rounding(8.0),
                                    )
                                    .clicked()
                                {
                                    s.sync_models();
                                }
                                if ui
                                    .add_sized(
                                        [92.0, 34.0],
                                        egui::Button::new(
                                            RichText::new("退出登录")
                                                .size(Txt::Label.size())
                                                .color(t::DEL_TX),
                                        )
                                        .fill(t::WHITE)
                                        .stroke(Stroke::new(1.0_f32, t::BORDER))
                                        .rounding(8.0),
                                    )
                                    .clicked()
                                {
                                    s.logout();
                                }
                            });
                        });
                    } else {
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new("在服务商控制台创建 API Key 后填入下方")
                                .size(Txt::Label.size())
                                .color(t::MUTED),
                        );
                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut s.key_draft)
                                    .password(true)
                                    .desired_width((ui.available_width() - 96.0).max(140.0))
                                    .hint_text("粘贴 API Key"),
                            );
                            if ui
                                .add_sized(
                                    [88.0, 30.0],
                                    egui::Button::new(
                                        RichText::new("连接")
                                            .size(Txt::Label.size())
                                            .color(egui::Color32::WHITE),
                                    )
                                    .fill(t::ACCENT)
                                    .rounding(8.0),
                                )
                                .clicked()
                            {
                                s.apply_key();
                            }
                        });
                        if s.busy {
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.add(egui::Spinner::new().size(13.0).color(t::MUTED));
                                ui.add_space(1.0);
                                ui.label(
                                    RichText::new("正在验证 API Key…")
                                        .size(Txt::Caption.size())
                                        .color(t::MUTED),
                                );
                            });
                        }
                    }
                    // ── Agent 自动重试（长任务容错）──────────────────────
                    // 模型请求遇 429 / 5xx / 408 / 断线 / 超时会自动退避重试；
                    // 0 次 = 关闭自动重试（请求失败立即报错）。
                    ui.add_space(14.0);
                    ui.label(
                        RichText::new("Agent 自动重试")
                            .size(Txt::Label.size())
                            .strong()
                            .color(t::TEXT),
                    );
                    ui.add_space(6.0);
                    egui::Frame::none()
                        .fill(t::PANEL)
                        .stroke(Stroke::new(1.0_f32, t::BORDER))
                        .rounding(12.0)
                        .inner_margin(egui::Margin::symmetric(12.0, 10.0))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                retry_label(ui, "重试次数");
                                ui.add_space(2.0);
                                let cur = s.retry_max;
                                for n in 0..=crate::config::RETRY_MAX_CAP {
                                    let on = cur == n;
                                    let label = if n == 0 {
                                        "关闭".to_string()
                                    } else {
                                        n.to_string()
                                    };
                                    let btn = egui::Button::new(
                                        RichText::new(label).size(Txt::Caption.size()).color(
                                            if on { egui::Color32::WHITE } else { t::TEXT2 },
                                        ),
                                    )
                                    .fill(if on { t::ACCENT } else { t::WHITE })
                                    .stroke(Stroke::new(
                                        1.0_f32,
                                        if on { t::ACCENT } else { t::BORDER },
                                    ))
                                    .rounding(7.0)
                                    .min_size(Vec2::new(34.0, 24.0));
                                    if ui.add(btn).clicked() && !on {
                                        s.set_retry(n, s.retry_base_ms);
                                    }
                                }
                            });
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                retry_label(ui, "退避基数");
                                ui.add_space(2.0);
                                let cur = s.retry_base_ms;
                                for ms in [400u64, 800, 1500, 3000] {
                                    let on = cur == ms;
                                    let label = format!("{:.1}s", ms as f32 / 1000.0);
                                    let btn = egui::Button::new(
                                        RichText::new(label).size(Txt::Caption.size()).color(
                                            if on { egui::Color32::WHITE } else { t::TEXT2 },
                                        ),
                                    )
                                    .fill(if on { t::ACCENT } else { t::WHITE })
                                    .stroke(Stroke::new(
                                        1.0_f32,
                                        if on { t::ACCENT } else { t::BORDER },
                                    ))
                                    .rounding(7.0)
                                    .min_size(Vec2::new(44.0, 24.0));
                                    if ui.add(btn).clicked() && !on {
                                        s.set_retry(s.retry_max, ms);
                                    }
                                }
                            });
                        });

                    // ── 软件版本 / 更新渠道 ─────────────────────────────
                    ui.add_space(14.0);
                    ui.label(
                        RichText::new("软件版本")
                            .size(Txt::Label.size())
                            .strong()
                            .color(t::TEXT),
                    );
                    ui.add_space(6.0);
                    egui::Frame::none()
                        .fill(t::PANEL)
                        .stroke(Stroke::new(1.0_f32, t::BORDER))
                        .rounding(12.0)
                        .inner_margin(egui::Margin::symmetric(12.0, 10.0))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                let c1 = s.update_channel == crate::updater::Channel::China;
                                let c2 = s.update_channel == crate::updater::Channel::Global;
                                let gold = egui::Button::new(
                                    RichText::new("国内版")
                                        .size(Txt::Caption.size())
                                        .color(if c1 { t::ACCENT_INK } else { t::TEXT2 }),
                                )
                                .fill(if c1 { t::GOLD_CHIP_BG } else { t::WHITE })
                                .stroke(Stroke::new(
                                    1.0_f32,
                                    if c1 { t::GOLD_CHIP_BR } else { t::BORDER },
                                ))
                                .rounding(7.0)
                                .min_size(Vec2::new(64.0, 26.0));
                                if ui.add(gold).clicked() {
                                    s.set_update_channel(crate::updater::Channel::China);
                                }
                                let blue = egui::Button::new(
                                    RichText::new("国际版")
                                        .size(Txt::Caption.size())
                                        .color(if c2 { t::ACCENT_INK } else { t::TEXT2 }),
                                )
                                .fill(if c2 { t::GOLD_CHIP_BG } else { t::WHITE })
                                .stroke(Stroke::new(
                                    1.0_f32,
                                    if c2 { t::GOLD_CHIP_BR } else { t::BORDER },
                                ))
                                .rounding(7.0)
                                .min_size(Vec2::new(64.0, 26.0));
                                if ui.add(blue).clicked() {
                                    s.set_update_channel(crate::updater::Channel::Global);
                                }
                            });
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(format!(
                                    "版本与官方市场来源：{}",
                                    s.update_channel.source_label()
                                ))
                                .size(Txt::Micro.size())
                                .color(t::FAINT),
                            );
                        });
                    ui.add_space(14.0);
                    ui.label(
                        RichText::new("软件更新")
                            .size(Txt::Label.size())
                            .strong()
                            .color(t::TEXT),
                    );
                    ui.add_space(6.0);
                    egui::Frame::none()
                        .fill(t::PANEL)
                        .stroke(Stroke::new(1.0_f32, t::BORDER))
                        .rounding(12.0)
                        .inner_margin(egui::Margin::symmetric(12.0, 10.0))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                retry_label(ui, "当前版本");
                                ui.label(
                                    RichText::new(format!("v{}", crate::updater::CURRENT_VERSION))
                                        .size(Txt::Caption.size())
                                        .monospace()
                                        .color(t::TEXT2),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.add_enabled_ui(!s.update_busy, |ui| {
                                            if ui
                                                .add_sized(
                                                    [86.0, 24.0],
                                                    egui::Button::new(
                                                        RichText::new("检查更新")
                                                            .size(Txt::Caption.size())
                                                            .color(t::TEXT2),
                                                    )
                                                    .fill(t::WHITE)
                                                    .stroke(Stroke::new(1.0_f32, t::BORDER))
                                                    .rounding(7.0),
                                                )
                                                .clicked()
                                            {
                                                s.check_update();
                                            }
                                        });
                                        if s.update_busy {
                                            ui.add(egui::Spinner::new().size(12.0).color(t::MUTED));
                                        }
                                    },
                                );
                            });
                            if let Some(rel) = s.update_release.clone() {
                                ui.add_space(8.0);
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(format!("v{}", rel.version))
                                            .size(Txt::Label.size())
                                            .strong()
                                            .color(t::GRN_CHIP_TX),
                                    );
                                    ui.label(
                                        RichText::new(&rel.asset_name)
                                            .size(Txt::Micro.size())
                                            .color(t::FAINT),
                                    );
                                });
                                if !rel.notes.trim().is_empty() {
                                    ui.add_space(3.0);
                                    ui.label(
                                        RichText::new(rel.notes.replace('\r', " "))
                                            .size(Txt::Micro.size())
                                            .color(t::MUTED),
                                    );
                                }
                                ui.add_space(8.0);
                                ui.add_enabled_ui(!s.update_busy, |ui| {
                                    if ui
                                        .add_sized(
                                            [128.0, 28.0],
                                            egui::Button::new(
                                                RichText::new("下载并安装")
                                                    .size(Txt::Caption.size())
                                                    .color(egui::Color32::WHITE),
                                            )
                                            .fill(t::ACCENT)
                                            .rounding(8.0),
                                        )
                                        .clicked()
                                    {
                                        s.install_update(rel);
                                    }
                                });
                            }
                        });

                    ui.add_space(10.0);
                });
            // 旧版底部状态条与分割线已移除；状态通过右下角 toast 展示。
        });
    // 遮罩也是 Middle 层，点击它时会被置顶；每帧把窗口层拉回最上方
    ctx.move_to_top(egui::LayerId::new(
        egui::Order::Middle,
        egui::Id::new("设置"),
    ));
    if close || !open || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        model.modal = None;
    }
}
