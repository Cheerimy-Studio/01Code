use crate::{
    icons,
    model::{Modal, Model},
    theme as t,
};
use chrono::TimeZone;
use eframe::egui::{self, Align2, RichText, Sense, Stroke, Vec2};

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
    if model.modal == Some(Modal::Settings) {
        settings_window(ctx, model);
    } else if model.modal == Some(Modal::Ad) {
        super::ads::show_modal(ctx, model);
    } else {
        super::ads::show_corner(ctx, model);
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
                    ui.horizontal(|ui| {
                        ui.heading(if s.key_configured {
                            "言灵中转"
                        } else {
                            "连接言灵中转"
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
                    if !s.key_configured {
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new("浏览器确认验证码即可登录")
                                .size(Txt::Label.size())
                                .color(t::MUTED),
                        );
                    }
                    if s.key_configured && !s.logging_in {
                        ui.add_space(14.0);
                        let name = s.account_name();
                        let name = if name.is_empty() {
                            "已登录账户".to_string()
                        } else {
                            name
                        };
                        let balance = s.account["balance"].as_f64().unwrap_or(0.0);
                        egui::Frame::none()
                            .fill(t::PANEL)
                            .stroke(Stroke::new(1.0_f32, t::BORDER))
                            .rounding(12.0)
                            .inner_margin(egui::Margin::symmetric(14.0, 12.0))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.allocate_ui_with_layout(
                                    Vec2::new(ui.available_width(), 53.0),
                                    egui::Layout::left_to_right(egui::Align::Center),
                                    |ui| {
                                        let (r, _) = ui
                                            .allocate_exact_size(Vec2::splat(40.0), Sense::hover());
                                        ui.painter().circle_filled(
                                            r.center(),
                                            20.0,
                                            t::SKY_CHIP_BG,
                                        );
                                        icons::user(
                                            &crate::widgets::clip_at(ui, r),
                                            r.center(),
                                            20.0,
                                            t::ACCENT_DEEP,
                                        );
                                        ui.add_space(12.0);
                                        ui.vertical(|ui| {
                                            ui.add_space(5.0);
                                            ui.label(
                                                RichText::new(name)
                                                    .size(Txt::Title.size())
                                                    .color(t::TEXT)
                                                    .strong(),
                                            );
                                            ui.add_space(3.0);
                                            egui::Frame::none()
                                                .fill(t::SELECTED)
                                                .stroke(Stroke::new(1.0_f32, t::BORDER))
                                                .rounding(6.0)
                                                .inner_margin(egui::Margin::symmetric(7.0, 2.0))
                                                .show(ui, |ui| {
                                                    ui.label(
                                                        RichText::new(if s.account.is_null() {
                                                            if s.syncing {
                                                                "正在同步…".to_string()
                                                            } else {
                                                                "账户信息暂不可用".to_string()
                                                            }
                                                        } else {
                                                            format!("余额 ¥{balance:.2}")
                                                        })
                                                        .size(Txt::Micro.size())
                                                        .color(t::MUTED),
                                                    );
                                                });
                                        });
                                    },
                                );
                            });
                    }
                    ui.add_space(14.0);
                    egui::Frame::none().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        if s.key_configured && !s.logging_in {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 10.0;
                                ui.add_enabled_ui(!s.busy && !s.syncing, |ui| {
                                    if ui
                                        .add_sized(
                                            [104.0, 34.0],
                                            egui::Button::new(
                                                RichText::new("重新登录")
                                                    .size(Txt::Label.size())
                                                    .color(t::TEXT2),
                                            )
                                            .fill(t::WHITE)
                                            .stroke(Stroke::new(1.0_f32, t::BORDER))
                                            .rounding(8.0),
                                        )
                                        .clicked()
                                    {
                                        s.login();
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
                                    if ui
                                        .add_sized(
                                            [92.0, 34.0],
                                            egui::Button::new(
                                                RichText::new("刷新账户")
                                                    .size(Txt::Label.size())
                                                    .color(t::TEXT2),
                                            )
                                            .fill(t::WHITE)
                                            .stroke(Stroke::new(1.0_f32, t::BORDER))
                                            .rounding(8.0),
                                        )
                                        .clicked()
                                    {
                                        s.sync_account();
                                    }
                                });
                            });
                        } else if s.logging_in {
                            let has_url = !s.verification_uri.is_empty();
                            ui.add_enabled_ui(has_url, |ui| {
                                if ui
                                    .add_sized(
                                        [200.0, 42.0],
                                        egui::Button::new(
                                            RichText::new(if has_url {
                                                "在浏览器中打开"
                                            } else {
                                                "正在获取验证码…"
                                            })
                                            .size(Txt::Section.size())
                                            .color(egui::Color32::WHITE),
                                        )
                                        .fill(if has_url { t::ACCENT } else { t::FAINT })
                                        .rounding(9.0),
                                    )
                                    .clicked()
                                {
                                    let _ = open::that(&s.verification_uri);
                                }
                            });
                            ui.add_space(8.0);
                            ui.label(
                                RichText::new(if has_url {
                                    "点击上方按钮在浏览器中打开授权页"
                                } else {
                                    "验证码生成后，可点击上方按钮打开授权页"
                                })
                                .size(Txt::Caption.size())
                                .color(t::FAINT),
                            );
                        } else {
                            ui.add_enabled_ui(!s.busy && !s.syncing, |ui| {
                                if ui
                                    .add_sized(
                                        [200.0, 42.0],
                                        egui::Button::new(
                                            RichText::new("在浏览器中登录")
                                                .size(Txt::Section.size())
                                                .color(egui::Color32::WHITE),
                                        )
                                        .fill(t::ACCENT)
                                        .rounding(9.0),
                                    )
                                    .clicked()
                                {
                                    s.login();
                                }
                            });
                            ui.add_space(8.0);
                            ui.label(
                                RichText::new("点击上方按钮在浏览器中打开授权页")
                                    .size(Txt::Caption.size())
                                    .color(t::FAINT),
                            );
                        }
                    });
                    if !s.device_code.is_empty() {
                        ui.add_space(12.0);
                        egui::Frame::none()
                            .fill(t::PANEL)
                            .stroke(Stroke::new(1.0_f32, t::BORDER))
                            .rounding(12.0)
                            .inner_margin(egui::Margin::symmetric(16.0, 14.0))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new("浏览器验证码")
                                            .size(Txt::Caption.size())
                                            .color(t::FAINT),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if let Some(rem) = s.device_remaining() {
                                                let color =
                                                    if rem < 60 { t::DEL_TX } else { t::MUTED };
                                                ui.label(
                                                    RichText::new(format!(
                                                        "剩余 {:02}:{:02}",
                                                        rem / 60,
                                                        rem % 60
                                                    ))
                                                    .size(Txt::Caption.size())
                                                    .color(color),
                                                );
                                            }
                                        },
                                    );
                                });
                                ui.add_space(3.0);
                                ui.label(
                                    RichText::new(&s.device_code)
                                        .size(Txt::Huge.size())
                                        .monospace()
                                        .strong()
                                        .color(t::TEXT),
                                );
                                ui.add_space(3.0);
                                ui.horizontal(|ui| {
                                    if s.busy {
                                        ui.add(egui::Spinner::new().size(14.0).color(t::MUTED));
                                        ui.add_space(1.0);
                                        ui.label(
                                            RichText::new("等待浏览器确认…")
                                                .size(Txt::Caption.size())
                                                .color(t::MUTED),
                                        );
                                    } else {
                                        ui.label(
                                            RichText::new("在浏览器中确认后，此窗口会自动完成登录")
                                                .size(Txt::Caption.size())
                                                .color(t::FAINT),
                                        );
                                    }
                                });
                                ui.add_space(10.0);
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new("取消登录")
                                                        .size(Txt::Label.size())
                                                        .color(t::MUTED),
                                                )
                                                .fill(t::WHITE)
                                                .stroke(Stroke::new(1.0_f32, t::BORDER))
                                                .rounding(7.0)
                                                .min_size(Vec2::new(76.0, 30.0)),
                                            )
                                            .clicked()
                                        {
                                            s.cancel_login();
                                        }
                                    },
                                );
                            });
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
                            ui.horizontal(|ui| {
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

                    if s.key_configured && !s.devices.is_empty() {
                        ui.add_space(14.0);
                        ui.label(
                            RichText::new("已授权设备")
                                .size(Txt::Label.size())
                                .strong()
                                .color(t::TEXT),
                        );
                        for d in &s.devices {
                            let created = d["created_at"].as_i64().unwrap_or(0);
                            let when = chrono::Local
                                .timestamp_opt(created, 0)
                                .single()
                                .map(|v| v.format("%Y-%m-%d %H:%M").to_string())
                                .unwrap_or_default();
                            let ip = d["device_ip"].as_str().unwrap_or("—");
                            let name = d["name"].as_str().unwrap_or("01Code");
                            let name = if name.starts_with("01Code-设备") {
                                "01Code"
                            } else {
                                name
                            };
                            egui::Frame::none()
                                .fill(t::PANEL)
                                .stroke(Stroke::new(1.0_f32, t::BORDER))
                                .rounding(9.0)
                                .inner_margin(egui::Margin::symmetric(12.0, 8.0))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(name)
                                                .size(Txt::Label.size())
                                                .strong()
                                                .color(t::TEXT),
                                        );
                                        if d["current"].as_bool().unwrap_or(false) {
                                            ui.label(
                                                RichText::new("当前设备")
                                                    .size(Txt::Micro.size())
                                                    .color(t::GRN_CHIP_TX),
                                            );
                                        }
                                        if !d["enabled"].as_bool().unwrap_or(true) {
                                            ui.label(
                                                RichText::new("已撤销")
                                                    .size(Txt::Micro.size())
                                                    .color(t::DEL_TX),
                                            );
                                        }
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                ui.label(
                                                    RichText::new(when)
                                                        .size(Txt::Micro.size())
                                                        .color(t::FAINT),
                                                );
                                            },
                                        );
                                    });
                                    ui.label(
                                        RichText::new(format!("来源 IP {}", ip))
                                            .size(Txt::Micro.size())
                                            .color(t::FAINT),
                                    );
                                });
                            ui.add_space(5.0);
                        }
                    }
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
