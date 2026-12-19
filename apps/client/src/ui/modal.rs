use crate::{
    icons,
    model::{Modal, Model},
    theme as t,
};
use chrono::TimeZone;
use eframe::egui::{self, Align2, RichText, Sense, Stroke, Vec2};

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

fn status_color(status: &str) -> egui::Color32 {
    const BAD: [&str; 9] = [
        "失败",
        "错误",
        "过期",
        "拒绝",
        "不可用",
        "不稳定",
        "无效",
        "不一致",
        "未启用",
    ];
    if BAD.iter().any(|k| status.contains(k)) {
        t::DEL_TX
    } else {
        t::MUTED
    }
}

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
            ui.separator();
            let s = &mut model.settings;
            egui::ScrollArea::vertical()
                .id_source("settings-content")
                .max_height((max_h - 120.0).max(120.0))
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.set_min_width((width - 28.0).max(240.0));
                    ui.add_space(10.0);
                    // 标题行自绘：标题、右侧「已连接」胶囊共用同一条真实墨迹中线；
                    // 胶囊走全站 PillStyle（描边内缩、文字居中），不再用 Frame+label 拼。
                    let (hrow, _) = ui
                        .allocate_exact_size(Vec2::new(ui.available_width(), 32.0), Sense::hover());
                    let hp = ui.painter_at(hrow);
                    let hy = hrow.center().y;
                    let title_text = if s.key_configured {
                        t::GATEWAY_NAME
                    } else {
                        "连接多模型反代聚合前置网关"
                    };
                    let title_font = t::bold(19.0);
                    let max_title = if s.key_configured {
                        (hrow.width() - 84.0).max(80.0)
                    } else {
                        hrow.width()
                    };
                    let fitted =
                        crate::widgets::ellipsize_tail(&hp, title_text, &title_font, max_title);
                    crate::widgets::draw_text_centered_y(
                        &hp,
                        hrow.left(),
                        hy,
                        &fitted,
                        title_font,
                        t::TEXT,
                    );
                    if s.key_configured {
                        let style = crate::widgets::PillStyle::new(
                            Txt::Caption.font(),
                            t::GRN_CHIP_BG,
                            t::GRN_CHIP_TX,
                        )
                        .border(t::GRN_CHIP_BR)
                        .height(20.0);
                        let w = crate::widgets::PillStyle::width_for(&hp, "已连接", &style);
                        let pill = egui::Rect::from_min_size(
                            egui::Pos2::new(hrow.right() - w, hy - 10.0),
                            Vec2::new(w, 20.0),
                        );
                        crate::widgets::PillStyle::paint(&hp, pill, "已连接", &style);
                    }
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
                                            &ui.painter_at(r),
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
            if !s.status.is_empty() || s.busy || s.syncing {
                ui.add_space(6.0);
                ui.separator();
                // 图标与文字各占同高的行盒，再各自在自己的盒子里居中：
                // 交给 `horizontal` 自动排会按 baseline/顶部对齐，12px 文字与 16px
                // 转圈看起来永远差 1~2px（截图回归里最明显的一处）。
                let busy = s.busy || s.syncing;
                let status = if s.status.is_empty() {
                    if s.syncing {
                        "正在同步账户…".to_string()
                    } else {
                        "正在登录…".to_string()
                    }
                } else {
                    s.status.clone()
                };
                let row_h = 18.0;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 7.0;
                    if busy {
                        let (r, _) = ui.allocate_exact_size(Vec2::new(14.0, row_h), Sense::hover());
                        // 中文墨迹比行盒中心高约 1.2px（同 widgets 的光学补偿），
                        // 转圈按几何中心画，这里把圆心同步上移，两者才真正共线。
                        let arc = egui::Rect::from_center_size(
                            r.center() - Vec2::new(0.0, 1.2),
                            Vec2::new(14.0, 13.0),
                        );
                        let mut child = ui.child_ui(
                            arc,
                            egui::Layout::centered_and_justified(egui::Direction::TopDown),
                        );
                        // 与旁边 12px 文字同色同尺寸，避免一个深色大圈压在半行小字旁
                        child.add(egui::Spinner::new().size(13.0).color(t::MUTED));
                    }
                    let text_w = ui
                        .painter()
                        .layout_no_wrap(status.clone(), Txt::Label.font(), status_color(&status))
                        .size()
                        .x;
                    let (tr, _) =
                        ui.allocate_exact_size(Vec2::new(text_w.max(12.0), row_h), Sense::hover());
                    crate::widgets::txt(
                        &ui.painter_at(tr),
                        tr.left(),
                        tr.center().y,
                        &status,
                        crate::widgets::Txt::Label,
                        status_color(&status),
                    );
                });
            }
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
