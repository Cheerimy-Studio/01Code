//! 插件中心（Plugin）页签：模型通道类插件的启用、凭据配置与自检。
//!
//! 与「技能」页签的区别在 `plugins.rs` 顶部有说明：技能只注入提示词，
//! 插件真的会发请求，因此这里多了凭据（Key）、免费模型列表和连通性自检。

use crate::{
    icons,
    model::Model,
    plugins, theme as t,
    ui::skills::{button, Tone},
    widgets,
};
use eframe::egui::Shape;
use eframe::egui::{
    self, Align, Align2, Color32, FontId, Layout, Pos2, Rect, RichText, Rounding, Sense, Stroke,
    Vec2,
};
use std::sync::mpsc::Receiver;

const CARD_H: f32 = 112.0;
const CARD_GAP: f32 = 12.0;
const CARD_PAD: f32 = 14.0;
const BADGE: f32 = 40.0;

pub struct PluginsState {
    pub items: Vec<plugins::Plugin>,
    pub selected: Option<String>,
    pub key_draft: String,
    pub key_visible: bool,
    pub probing: bool,
    probe_rx: Option<Receiver<Result<Vec<String>, String>>>,
    pub probe_result: Option<Vec<String>>,
    pub confirm_clear: bool,
    /// 正在编辑的自定义渠道（None = 未打开编辑器）
    pub custom_edit: Option<crate::plugins_custom::CustomProvider>,
    /// 编辑器里是否已存在同名渠道（决定按钮写"保存"还是"新建"）
    pub custom_is_new: bool,
    /// Capy 面板：新账户 Cookie 草稿
    pub capy_cookie: String,
    /// Capy 面板：是否显示「如何取 Cookie」教程弹窗
    pub capy_help: bool,
    /// ClashCore 面板：订阅地址草稿
    pub clash_sub: String,
    /// ClashCore 面板：本机代理端点草稿
    pub clash_endpoint: String,
    /// ClashCore 面板：解析规则（正则 / 节点名 / us）草稿
    pub clash_route: String,
    /// ClashCore 面板：正在拉取/解析订阅
    pub clash_parsing: bool,
    clash_rx: Option<Receiver<Result<String, String>>>,
    /// FreeAIControl 面板：随包发布的说明备注草稿（只保存在本机配置，不随包分发）
    pub fai_note: String,
    /// 进入 FreeAIControl 面板时从配置读入的备注，用来判断是否有改动
    fai_note_saved: String,
}

impl PluginsState {
    pub fn new() -> Self {
        let mut s = Self {
            capy_help: false,
            items: Vec::new(),
            selected: None,
            key_draft: String::new(),
            key_visible: false,
            probing: false,
            probe_rx: None,
            probe_result: None,
            confirm_clear: false,
            custom_edit: None,
            custom_is_new: true,
            capy_cookie: String::new(),
            clash_sub: String::new(),
            clash_endpoint: String::new(),
            clash_route: String::new(),
            clash_parsing: false,
            clash_rx: None,
            fai_note: String::new(),
            fai_note_saved: String::new(),
        };
        s.refresh();
        s
    }

    pub fn refresh(&mut self) {
        self.items = plugins::list();
        if let Some(id) = &self.selected {
            if !self.items.iter().any(|p| &p.id == id) {
                self.selected = None;
            }
        }
        // 顺带在后台拉一次上游模型元数据（上下文长度），失败不影响列表
        plugins::refresh_all_meta();
    }

    pub fn note_ok(&mut self, msg: impl Into<String>) {
        crate::ui::toast::success(msg);
    }

    pub fn note_err(&mut self, msg: impl Into<String>) {
        crate::ui::toast::error(msg);
    }

    pub fn open(&mut self, id: &str) {
        self.selected = Some(id.to_string());
        self.key_draft = plugins::key(id).unwrap_or_default();
        self.key_visible = false;
        self.probe_result = None;
        self.confirm_clear = false;
        // ClashCore 草稿只在进入面板时从配置读一次。以前写在 panel 的
        // 「为空就回填」里，用户清空输入框想重输时下一帧就被旧值顶回来，
        // 表现为「删不干净 / 打不了字」。
        if id == "clashcore" {
            self.clash_sub = crate::clash::subscription();
            self.clash_endpoint = crate::clash::endpoint();
            self.clash_route = crate::clash::route();
        }
        // FreeAIControl 备注同理：只在进入面板时读一次，面板里不再用旧值回填，
        // 否则用户清空想重输时会被配置里的旧备注顶回来。
        if id == "fai" {
            self.fai_note = crate::config::fai_note();
            self.fai_note_saved = self.fai_note.clone();
        }
    }

    pub fn back(&mut self) {
        self.selected = None;
        self.key_draft.clear();
        self.key_visible = false;
        self.probe_result = None;
        self.confirm_clear = false;
    }

    pub fn item(&self) -> Option<plugins::Plugin> {
        let id = self.selected.as_ref()?;
        self.items.iter().find(|p| &p.id == id).cloned()
    }

    /// 保存 Key 并立刻自检：只有验证通过的 Key 才值得留在凭据管理器里。
    pub fn save_key(&mut self, id: &str) {
        if let Err(e) = plugins::save_key(id, &self.key_draft) {
            self.note_err(e);
            return;
        }
        if self.key_draft.trim().is_empty() {
            self.note_ok("已清除该插件的凭据");
            return;
        }
        self.note_ok("已保存到系统凭据管理器，正在验证…");
        self.probe(id);
    }

    pub fn clear_key(&mut self, id: &str) {
        match plugins::clear_key(id) {
            Ok(()) => {
                self.key_draft.clear();
                self.confirm_clear = false;
                self.probe_result = None;
                self.note_ok("已清除该插件的凭据");
            }
            Err(e) => self.note_err(e),
        }
    }

    pub fn probe(&mut self, id: &str) {
        if self.probing {
            return;
        }
        self.probing = true;
        self.probe_result = None;
        // 测试连接成功的同时也把上游元数据（上下文长度）带回来
        plugins::refresh_meta(id);
        let (tx, rx) = std::sync::mpsc::channel();
        let id = id.to_string();
        std::thread::spawn(move || {
            let _ = tx.send(plugins::probe(&id));
        });
        self.probe_rx = Some(rx);
    }

    /// 一键自检：找出本机内核与正在监听的代理端口，自动填好端点并开启「所有插件」。
    /// 端口探测都是本机回环连接，很快，直接在 UI 线程做即可。
    pub fn auto_detect_clash(&mut self) {
        let (_, port) = crate::clash::diagnose();
        if let Some(ep) = port {
            // 自动填端点并开启「所有插件」，用户不必知道端口是多少
            self.clash_endpoint = ep.clone();
            let _ = crate::clash::set_endpoint(&ep);
            let _ = crate::clash::set_mode(crate::clash::Mode::All);
            crate::ui::toast::plain(format!("代理已启用 · {ep}"));
        } else {
            self.note_err("未找到 Clash / Mihomo 请先启动");
        }
    }

    /// 拉取订阅并解析节点：网络在后台线程做，UI 只等结果。
    pub fn parse_subscription(&mut self) {
        if self.clash_parsing {
            return;
        }
        let _ = crate::clash::set_subscription(&self.clash_sub.clone());
        self.clash_parsing = true;
        crate::ui::toast::info("正在解析订阅…");
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(crate::clash::refresh());
        });
        self.clash_rx = Some(rx);
    }

    fn poll_clash(&mut self) {
        let Some(rx) = &self.clash_rx else { return };
        match rx.try_recv() {
            Ok(Ok(_)) => {
                self.clash_parsing = false;
                self.clash_rx = None;
                crate::ui::toast::success("解析成功");
            }
            Ok(Err(e)) => {
                self.clash_parsing = false;
                self.clash_rx = None;
                self.note_err(e);
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                // 等网络时保持重绘，进度条才不会停
                self.clash_parsing = true;
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.clash_parsing = false;
                self.clash_rx = None;
                self.note_err("解析线程异常结束");
            }
        }
    }

    fn poll_probe(&mut self) {
        let Some(rx) = &self.probe_rx else { return };
        match rx.try_recv() {
            Ok(Ok(models)) => {
                self.probing = false;
                self.probe_rx = None;
                self.probe_result = Some(models.clone());
                self.note_ok(format!("连接正常，可用 {} 个模型", models.len()));
            }
            Ok(Err(e)) => {
                self.probing = false;
                self.probe_rx = None;
                self.note_err(e);
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.probing = false;
                self.probe_rx = None;
                self.note_err("验证线程异常结束");
            }
        }
    }
}

/// 页签内容入口：`ui::skills::show_page` 在「插件」页签下调用。
pub fn page(ui: &mut egui::Ui, model: &mut Model) {
    let max_w = if model.plugins.selected.is_some() {
        860.0
    } else {
        1010.0
    };
    let total = ui.available_width();
    let side = ((total - max_w) * 0.5).max(22.0);
    egui::Frame::none()
        .inner_margin(egui::Margin {
            left: side,
            right: side,
            top: 14.0,
            bottom: 24.0,
        })
        .show(ui, |ui| {
            if model.skills.rescan_plugins {
                model.skills.rescan_plugins = false;
                model.plugins.refresh();
                model.plugins.note_ok(format!(
                    "已重新扫描插件目录，共 {} 个插件",
                    model.plugins.items.len()
                ));
            }
            model.plugins.poll_probe();
            model.plugins.poll_clash();
            if model.plugins.custom_edit.is_some() {
                custom_form(ui, model);
            } else if model.plugins.selected.is_some() {
                detail(ui, model);
            } else {
                market(ui, model);
            }
            if model.plugins.capy_help {
                capy_help_modal(ui.ctx(), model);
            }
        });
}

/// 「如何取 Cookie」教程弹窗：把浏览器里的操作步骤摊开讲，
/// 比在面板里塞一行提示更好照做。
use crate::widgets::Txt;

fn capy_help_modal(ctx: &egui::Context, model: &mut Model) {
    let mut open = true;
    let mut close = false;
    let mut go_login = false;
    egui::Window::new("如何取 Cookie")
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .fixed_size(Vec2::new(430.0, 0.0))
        .show(ctx, |ui| {
            ui.set_width(420.0);
            let steps = [
                (
                    "1",
                    "打开 Capy 并登录",
                    "点击下方按钮在浏览器里登录你的 Capy 账户。",
                ),
                (
                    "2",
                    "打开开发者工具",
                    "按 F12（或右键 → 检查），切到 Application / 应用 面板。",
                ),
                (
                    "3",
                    "找到 __client",
                    "左侧 Storage → Cookies → https://capy.ai，找到名为 __client 的那一行。",
                ),
                (
                    "4",
                    "复制值",
                    "双击 Value 列全选复制。只复制值本身，不必带 __client= 前缀。",
                ),
                (
                    "5",
                    "粘贴回来",
                    "回到本页「添加账户」，粘贴后点添加账户即可。",
                ),
            ];
            for (no, title, detail) in steps {
                ui.horizontal_top(|ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
                    let p = crate::widgets::clip_at(ui, r);
                    p.add(Shape::circle_filled(r.center(), 9.0, t::GOLD_CHIP_BG));
                    crate::widgets::txt(
                        &p,
                        r.center().x - 2.5,
                        r.center().y,
                        no,
                        crate::widgets::Txt::Micro,
                        t::GOLD_CHIP_TX,
                    );
                    ui.add_space(4.0);
                    ui.vertical(|ui| {
                        ui.label(RichText::new(title).size(Txt::Label.size()).color(t::TEXT));
                        ui.label(
                            RichText::new(detail)
                                .size(Txt::Caption.size())
                                .color(t::MUTED),
                        );
                    });
                });
                ui.add_space(6.0);
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if button(ui, "打开 Capy 登录页", 128.0, 30.0, Tone::Primary).clicked() {
                    go_login = true;
                }
                if button(ui, "知道了", 72.0, 30.0, Tone::Secondary).clicked() {
                    close = true;
                }
            });
        });
    if go_login {
        let _ = open::that("https://capy.ai");
    }
    if close || !open {
        model.plugins.capy_help = false;
    }
}

/// 上下文数量级：1M / 128k / 32768。
pub(super) fn fmt_ctx_num(n: u64) -> String {
    if n >= 1_000_000 {
        let m = n as f64 / 1_000_000.0;
        if (m - m.round()).abs() < 0.05 {
            format!("{}M", m.round() as u64)
        } else {
            format!("{m:.1}M")
        }
    } else if n >= 1000 {
        format!("{}k", n / 1000)
    } else {
        n.to_string()
    }
}

/// 一个带标签的输入行：标签在上、输入框在下，宽度撑满。
fn field(ui: &mut egui::Ui, label: &str, hint: &str, buf: &mut String, id: &str, mono: bool) {
    // 标签用自绘文字行（视觉中线与卡片内其它文字一致），不再用 ui.label。
    text_row(ui, label, Txt::Label, t::TEXT2);
    if !hint.is_empty() {
        text_row(ui, hint, Txt::Caption, t::FAINT);
    }
    ui.add_space(2.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 34.0), Sense::hover());
    let focused = ui.memory(|m| m.has_focus(egui::Id::new(id)));
    ui.painter().rect(
        rect.shrink(0.5),
        Rounding::same(8.5),
        t::WHITE,
        Stroke::new(1.0_f32, if focused { t::ACCENT } else { t::BORDER }),
    );
    // 输入框整高居中：容器给满高度交给 `Align::Center`，文字随字号/DPI 变化也稳居中
    // （原来上下各 shrink 6px，字号一变大文字就贴顶）。
    let mut child = ui.child_ui(
        rect.shrink2(Vec2::new(10.0, 0.0)),
        Layout::left_to_right(Align::Center),
    );
    // 说明文字已经画在输入框上方，框内不再放同样的 hint，
    // 否则会出现「说明句以灰占位符形式重复一遍」的观感。
    let edit = egui::TextEdit::singleline(buf)
        .id(egui::Id::new(id))
        .desired_width(child.available_width())
        .frame(false)
        .font(if mono {
            Txt::Mono.font()
        } else {
            Txt::Label.font()
        })
        .text_color(t::TEXT);
    child.add(edit);
    ui.add_space(6.0);
}

/// 自定义渠道编辑器：任意 OpenAI 兼容端点。
fn custom_form(ui: &mut egui::Ui, model: &mut Model) {
    let Some(mut c) = model.plugins.custom_edit.clone() else {
        return;
    };
    let is_new = model.plugins.custom_is_new;
    let mut close = false;
    let mut save = false;
    let mut remove = false;

    if button(ui, "返回列表", 84.0, 26.0, Tone::Secondary).clicked() {
        close = true;
    }
    ui.add_space(2.0);
    card(ui, |ui| {
        ui.label(
            RichText::new(if is_new {
                "添加自定义渠道"
            } else {
                "编辑自定义渠道"
            })
            .size(Txt::Title.size())
            .color(t::TEXT)
            .strong(),
        );
        ui.add_space(2.0);
        ui.label(
            RichText::new("填入 OpenAI 兼容端点即可作为模型通道使用。")
                .size(Txt::Caption.size())
                .color(t::MUTED),
        );
        ui.add_space(12.0);

        field(ui, "显示名称", "", &mut c.name, "custom-name", false);
        field(
            ui,
            "端点地址",
            "不含 /chat/completions，例如 https://api.openai.com/v1 或 http://localhost:11434/v1",
            &mut c.base_url,
            "custom-base",
            true,
        );

        // 两个路径并排，常见的两种组合给快捷按钮
        ui.horizontal(|ui| {
            let half = ((ui.available_width() - 10.0) * 0.5).max(140.0);
            ui.allocate_ui(Vec2::new(half, 70.0), |ui| {
                field(ui, "对话路径", "", &mut c.chat_path, "custom-chat", true);
            });
            ui.add_space(10.0);
            ui.allocate_ui(Vec2::new(half, 70.0), |ui| {
                field(
                    ui,
                    "模型列表路径",
                    "",
                    &mut c.models_path,
                    "custom-models",
                    true,
                );
            });
        });
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("常用组合：")
                    .size(Txt::Micro.size())
                    .color(t::FAINT),
            );
            if button(ui, "/v1 标准", 78.0, 26.0, Tone::Secondary).clicked() {
                c.chat_path = "/chat/completions".into();
                c.models_path = "/models".into();
            }
            if button(ui, "仅模型列表", 90.0, 26.0, Tone::Secondary).clicked() {
                c.chat_path = "/chat/completions".into();
                c.models_path = "/v1/models".into();
            }
        });
        ui.add_space(8.0);

        field(
            ui,
            "模型 ID",
            "多个用逗号或换行分隔，例如 gpt-4o-mini, qwen2.5:7b",
            &mut c.models,
            "custom-model-list",
            true,
        );
        ui.add_space(4.0);
        let mut no_auth = c.no_auth;
        if ui
            .checkbox(
                &mut no_auth,
                RichText::new("该端点不需要 API Key")
                    .size(Txt::Label.size())
                    .color(t::TEXT2),
            )
            .changed()
        {
            c.no_auth = no_auth;
        }
        ui.add_space(12.0);

        ui.horizontal(|ui| {
            if button(
                ui,
                if is_new {
                    "添加渠道"
                } else {
                    "保存修改"
                },
                100.0,
                30.0,
                Tone::Primary,
            )
            .clicked()
            {
                save = true;
            }
            if !is_new & button(ui, "删除渠道", 84.0, 30.0, Tone::Danger).clicked() {
                remove = true;
            }
        });
    });

    if save {
        match crate::plugins_custom::save(&c) {
            Ok(_) => {
                model.plugins.custom_edit = None;
                model.plugins.refresh();
                model.plugins.note_ok("渠道已保存，可在模型列表里选用");
            }
            Err(e) => model.plugins.note_err(e),
        }
        return;
    }
    if remove {
        let id = c.id.clone();
        match crate::plugins_custom::remove(&id) {
            Ok(()) => {
                model.plugins.custom_edit = None;
                model.plugins.refresh();
                model.plugins.note_ok("渠道已删除");
            }
            Err(e) => model.plugins.note_err(e),
        }
        return;
    }
    if close {
        model.plugins.custom_edit = None;
        return;
    }
    if model.plugins.custom_edit.is_some() {
        model.plugins.custom_edit = Some(c);
    }
}

fn market(ui: &mut egui::Ui, model: &mut Model) {
    let s = &mut model.plugins;
    if s.items.is_empty() {
        empty(ui);
        return;
    }
    let total = ui.available_width();
    // 单列在窄窗口下更好读：卡片自带 96px 高度，双列只在足够宽时启用
    let cols = if total >= 760.0 { 2 } else { 1 };
    let width = if cols == 2 {
        ((total - CARD_GAP) * 0.5).floor()
    } else {
        total
    };
    // 顶部：自定义渠道入口（任意 OpenAI 兼容地址）
    ui.horizontal(|ui| {
        if button(ui, "＋ 添加自定义渠道", 132.0, 30.0, Tone::Secondary).clicked() {
            s.custom_edit = Some(crate::plugins_custom::CustomProvider::blank());
            s.custom_is_new = true;
        }
    });
    ui.add_space(10.0);

    let items = s.items.clone();
    let mut action: Option<(String, bool)> = None;
    let mut open: Option<String> = None;
    let mut edit: Option<crate::plugins_custom::CustomProvider> = None;
    egui::Grid::new("plugin-grid")
        .num_columns(cols)
        .spacing([CARD_GAP, CARD_GAP])
        .show(ui, |ui| {
            for (i, p) in items.iter().enumerate() {
                plugin_card(ui, p, width, &mut action, &mut open);
                if (i + 1) % cols == 0 {
                    ui.end_row();
                }
            }
        });
    if let Some((id, on)) = action {
        match plugins::set_enabled(&id, on) {
            Ok(()) => {
                s.refresh();
                s.note_ok(if on {
                    "插件已启用，模型列表已刷新"
                } else {
                    "插件已停用"
                });
            }
            Err(e) => s.note_err(e),
        }
    }
    if let Some(id) = open {
        // 自定义渠道进入编辑表单，内置/磁盘插件进入凭据详情页
        if let Some(c) = crate::plugins_custom::list()
            .into_iter()
            .find(|c| c.id == id)
        {
            edit = Some(c);
        } else {
            s.open(&id);
        }
    }
    if let Some(c) = edit {
        s.custom_edit = Some(c);
        s.custom_is_new = false;
    }
}

fn plugin_card(
    ui: &mut egui::Ui,
    p: &plugins::Plugin,
    width: f32,
    action: &mut Option<(String, bool)>,
    open: &mut Option<String>,
) {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, CARD_H), Sense::click());
    let hovered = resp.hovered();
    let p_ = crate::widgets::clip_at(ui, rect);
    crate::widgets::filled_stroke_rect(
        &p_,
        rect,
        12.0,
        t::WHITE,
        1.0,
        if hovered { t::SKY_CHIP_BR } else { t::BORDER },
    );
    if hovered {
        // 悬停时加一层柔和的暖色光晕，与技能卡的交互反馈统一
        crate::widgets::stroke_rect(&p_, rect.shrink(1.0), 11.0, t::ACCENT_SOFT);
    }
    let inner = rect.shrink(CARD_PAD);
    // 徽标
    let badge = Rect::from_min_size(inner.left_top(), Vec2::splat(BADGE));
    p_.rect_filled(
        badge,
        Rounding::same(12.0),
        if p.enabled {
            t::ACCENT_SOFT
        } else {
            t::SELECTED
        },
    );
    let icon_color = if p.enabled { t::ACCENT } else { t::FAINT };
    icons::globe(&p_, badge.center(), 17.0, icon_color);

    let text_x = badge.right() + 12.0;
    let action_w = 96.0;
    let text_w = (inner.right() - action_w - 8.0 - text_x).max(90.0);
    // 标题按实测宽度排版并省略，chip 的位置直接跟着实际字形宽度走，
    // 避免"估算宽度 → chip 偏移"这类错位。
    // 标题与标签共用一条中线：标题行高 20，中线落在 inner.top() + 10。
    // 之前标题直接按 galley 顶坐标画（等于顶对齐），比标签高 2~3px；
    // 现在标题也走统一的光学居中，两者同高。
    let name_font = Txt::Title.font();
    let name_w = p_
        .layout_no_wrap(p.name.clone(), name_font.clone(), t::TEXT)
        .size()
        .x
        .min(text_w);
    let tag_cy = inner.top() + 10.0;
    widgets::draw_text_centered_clipped(&p_, text_x, tag_cy, &p.name, name_font, t::TEXT, text_w);
    let mut x = text_x + name_w + 7.0;
    if p.builtin {
        chip_at(
            &p_,
            &mut x,
            tag_cy,
            "内置",
            t::SELECTED,
            t::BORDER,
            t::MUTED,
        );
    }
    chip_at(
        &p_,
        &mut x,
        tag_cy,
        &format!("V{}", p.version),
        t::WHITE,
        t::BORDER,
        t::FAINT,
    );
    // 描述最多两行，超出交给排版引擎自己省略。
    // 之前先用按字符数估算的 clip 截断，会在第二行中间就冒出省略号。
    let mut job = egui::text::LayoutJob::single_section(
        p.description.clone(),
        egui::TextFormat {
            font_id: Txt::Caption.font(),
            color: t::MUTED,
            ..Default::default()
        },
    );
    job.wrap.max_width = text_w;
    job.wrap.max_rows = 2;
    job.wrap.break_anywhere = true;
    job.wrap.overflow_character = Some('…');
    p_.galley(
        Pos2::new(text_x, inner.top() + 21.0),
        p_.layout_job(job),
        t::MUTED,
    );

    // 底部状态
    let mut cx = text_x;
    let cy = inner.bottom() - 12.0;
    if let Some(prov) = &p.provider {
        let free = prov.models.iter().filter(|m| m.free).count();
        chip_at(
            &p_,
            &mut cx,
            cy,
            &format!("{} 个模型", prov.models.len()),
            t::WHITE,
            t::BORDER,
            t::TEXT2,
        );
        if free > 0 {
            chip_at(
                &p_,
                &mut cx,
                cy,
                &format!("{free} 个免费"),
                t::GRN_CHIP_BG,
                t::GRN_CHIP_BR,
                t::GRN_CHIP_TX,
            );
        }
        if prov.driver == "capy" {
            // 账户模式：凭据是一条条登录态 Cookie，没有「一把 Key」可填
            chip_at(
                &p_,
                &mut cx,
                cy,
                "Account",
                t::SKY_CHIP_BG,
                t::SKY_CHIP_BR,
                t::SKY_CHIP_TX,
            );
        } else {
            let has = plugins::has_key(&p.id);
            match prov.auth {
                plugins::AuthKind::Bearer => chip_at(
                    &p_,
                    &mut cx,
                    cy,
                    if has { "Key 已配置" } else { "待填 Key" },
                    if has { t::SKY_CHIP_BG } else { t::GOLD_CHIP_BG },
                    if has { t::SKY_CHIP_BR } else { t::GOLD_CHIP_BR },
                    if has { t::SKY_CHIP_TX } else { t::GOLD_CHIP_TX },
                ),
                plugins::AuthKind::None => {
                    chip_at(&p_, &mut cx, cy, "免鉴权", t::WHITE, t::BORDER, t::MUTED)
                }
            }
        }
    } else if p.kind == "fai" {
        let installed = crate::capy::installed();
        let running = crate::capy::running();
        chip_at(
            &p_,
            &mut cx,
            cy,
            if installed { "已安装" } else { "未安装" },
            if installed {
                t::GRN_CHIP_BG
            } else {
                t::GOLD_CHIP_BG
            },
            if installed {
                t::GRN_CHIP_BR
            } else {
                t::GOLD_CHIP_BR
            },
            if installed {
                t::GRN_CHIP_TX
            } else {
                t::GOLD_CHIP_TX
            },
        );
        chip_at(
            &p_,
            &mut cx,
            cy,
            if running {
                "网关运行中"
            } else {
                "网关未启动"
            },
            if running { t::SKY_CHIP_BG } else { t::WHITE },
            if running { t::SKY_CHIP_BR } else { t::BORDER },
            if running { t::SKY_CHIP_TX } else { t::MUTED },
        );
        chip_at(
            &p_,
            &mut cx,
            cy,
            &format!("端口 {}", crate::capy::PORT),
            t::WHITE,
            t::BORDER,
            t::FAINT,
        );
    } else if p.kind == "clash" {
        let mode = crate::clash::mode();
        let nodes = crate::clash::nodes().len();
        chip_at(
            &p_,
            &mut cx,
            cy,
            &format!("出口 {}", mode.label()),
            if mode == crate::clash::Mode::Off {
                t::WHITE
            } else {
                t::SKY_CHIP_BG
            },
            if mode == crate::clash::Mode::Off {
                t::BORDER
            } else {
                t::SKY_CHIP_BR
            },
            if mode == crate::clash::Mode::Off {
                t::MUTED
            } else {
                t::SKY_CHIP_TX
            },
        );
        chip_at(
            &p_,
            &mut cx,
            cy,
            &format!("{nodes} 个节点"),
            t::WHITE,
            t::BORDER,
            t::TEXT2,
        );
        chip_at(
            &p_,
            &mut cx,
            cy,
            &crate::clash::endpoint(),
            t::WHITE,
            t::BORDER,
            t::FAINT,
        );
    }

    // 右侧操作：开关 + 配置。整组在卡片内容区垂直居中（以前顶对齐，
    // 卡片下半截留出一大块空白，右侧看起来比左侧正文「高一头」）。
    const ACTION_BLOCK_H: f32 = 21.0 + 8.0 + 24.0;
    let action_top = inner.top() + ((inner.height() - ACTION_BLOCK_H) * 0.5).max(0.0);
    let mut child = ui.child_ui(
        Rect::from_min_max(
            Pos2::new(inner.right() - action_w, action_top),
            inner.right_bottom(),
        ),
        Layout::top_down(Align::Max),
    );
    child.spacing_mut().item_spacing.y = 8.0;
    let on = switch(&mut child, p.enabled);
    if on != p.enabled {
        *action = Some((p.id.clone(), on));
    }
    if button(&mut child, "配置", 62.0, 24.0, Tone::Secondary).clicked() {
        *open = Some(p.id.clone());
    }
    if resp.clicked() && !child.ui_contains_pointer() {
        *open = Some(p.id.clone());
    }
}

/// 插件详情标题栏：所有插件共用这一处绘制。
///
/// 图标 + 标题/描述 + 能力标签全部自绘，一次 allocate：
/// - 标题行（20）+ 4 + 描述行（20）= 44，与左侧图标严格等高同心；
/// - 标签行与标题区之间只留固定的 `TAGS_GAP`（6px），不再被 egui 的
///   隐式 item_spacing 撑成十几像素；
/// - 标签按宽度自行换行，仍走 `PillStyle`（描边内缩、文字光学居中）。
///   新增插件时只改 `header_tags` 的 kind 映射，不必碰布局。
fn detail_header(ui: &mut egui::Ui, p: &plugins::Plugin) {
    const ICON: f32 = 44.0;
    const TITLE_H: f32 = 20.0; // 标题行（含 20px 高 chip）
    const ROW_GAP: f32 = 4.0;
    const DESC_H: f32 = 20.0;
    const TAGS_GAP: f32 = 6.0;
    const TAG_H: f32 = 20.0;
    const TAG_GAP: f32 = 6.0;

    let width = ui.available_width().max(120.0);
    let tags = header_tags(p);
    // 先按可用宽度把能力标签分行，行高与间距确定后一次 allocate。
    // 每行元素：(文字, 是否等宽小标签, Chip 配色)
    let mut rows: Vec<Vec<(String, bool, widgets::Chip)>> = Vec::new();
    let mut cur: Vec<(String, bool, widgets::Chip)> = Vec::new();
    let mut cur_w = 0.0f32;
    let probe = ui.painter().clone();
    for tag in tags {
        let (text, mono, kind, w) = match tag {
            HeaderTag::Chip(text, kind) => {
                let (bg, br, fg) = kind.colors();
                let style = widgets::PillStyle::new(Txt::Caption.font(), bg, fg)
                    .border(br)
                    .height(TAG_H);
                let w = widgets::PillStyle::width_for(&probe, &text, &style);
                (text, false, kind, w)
            }
            HeaderTag::Mono(text) => {
                let style = mono_style(TAG_H);
                let w = widgets::PillStyle::width_for(&probe, &text, &style);
                (text, true, widgets::Chip::Plain, w)
            }
        };
        if !cur.is_empty() && cur_w + TAG_GAP + w > width {
            rows.push(std::mem::take(&mut cur));
            cur_w = 0.0;
        }
        if !cur.is_empty() {
            cur_w += TAG_GAP;
        }
        cur_w += w;
        cur.push((text, mono, kind));
    }
    if !cur.is_empty() {
        rows.push(cur);
    }
    let rows_n = rows.len() as f32;
    let tags_h = if rows.is_empty() {
        0.0
    } else {
        TAGS_GAP + rows_n * TAG_H + (rows_n - 1.0).max(0.0) * TAG_GAP
    };
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, ICON + tags_h), Sense::hover());
    let painter = crate::widgets::clip_at(ui, rect);

    let icon = Rect::from_min_size(rect.min, Vec2::splat(ICON));
    painter.rect_filled(icon, Rounding::same(12.0), t::SKY_CHIP_BG);
    icons::globe(&painter, icon.center(), 19.0, t::ACCENT);

    let x0 = icon.right() + 12.0;
    let title_cy = rect.top() + TITLE_H * 0.5;
    let desc_cy = rect.top() + TITLE_H + ROW_GAP + DESC_H * 0.5;

    // 标题行：名称（粗体）+ 内置 / 版本 / 作者 chip，共用同一条墨迹中线。
    let mut x = x0;
    let title_font = t::bold(Txt::Title.size());
    let title_w = painter
        .layout_no_wrap(p.name.clone(), title_font.clone(), t::TEXT)
        .size()
        .x;
    widgets::draw_text_centered_y(&painter, x, title_cy, &p.name, title_font, t::TEXT);
    x += title_w + 8.0;
    if p.builtin {
        header_chip_at(&painter, &mut x, title_cy, "内置", widgets::Chip::Plain);
    }
    header_chip_at(
        &painter,
        &mut x,
        title_cy,
        &format!("V{}", p.version),
        widgets::Chip::Plain,
    );
    if !p.author.is_empty() {
        header_chip_at(
            &painter,
            &mut x,
            title_cy,
            &format!("by {}", p.author),
            widgets::Chip::Plain,
        );
    }

    // 描述行：过长尾部省略，不撑破卡片。
    let desc_font = Txt::Label.font();
    let desc = widgets::ellipsize_tail(
        &painter,
        &p.description,
        &desc_font,
        (rect.right() - x0).max(40.0),
    );
    widgets::draw_text_centered_y(&painter, x0, desc_cy, &desc, desc_font, t::MUTED);

    // 能力标签行：同一行内垂直中线 shared，换行时只推进 y。
    let mut y = rect.top() + ICON + TAGS_GAP;
    for row in &rows {
        let mut cx = rect.left();
        for (text, mono, kind) in row {
            let style = if *mono {
                mono_style(TAG_H)
            } else {
                let (bg, br, fg) = kind.colors();
                widgets::PillStyle::new(Txt::Caption.font(), bg, fg)
                    .border(br)
                    .height(TAG_H)
            };
            let w = widgets::PillStyle::width_for(&painter, text, &style);
            let r = Rect::from_min_size(Pos2::new(cx, y), Vec2::new(w, TAG_H));
            widgets::PillStyle::paint(&painter, r, text, &style);
            cx += w + TAG_GAP;
        }
        y += TAG_H + TAG_GAP;
    }
}

/// 等宽小标签样式：路径 / 端点这类标识统一用它。
fn mono_style(height: f32) -> widgets::PillStyle {
    widgets::PillStyle::new(Txt::Mono.font(), t::CODE_BG, t::TEXT2)
        .rounding(6.0)
        .height(height)
        .pad_x(7.0)
}

/// 标题栏能力标签。所有标签最终都走 `PillStyle`，因此描边内缩、
/// 圆角与垂直中线的修复对全部插件同时生效。
enum HeaderTag {
    Chip(String, widgets::Chip),
    Mono(String),
}

/// 插件类型到标题栏标签的唯一映射。规范化开发插件时，
/// 新增 kind 只在这里追加分支，不必改详情页布局。
fn header_tags(p: &plugins::Plugin) -> Vec<HeaderTag> {
    let mut out = Vec::new();
    match p.kind.as_str() {
        "fai" => {
            out.push(HeaderTag::Chip("前置网关".into(), widgets::Chip::Sky));
            let running = crate::capy::running();
            out.push(HeaderTag::Chip(
                (if running { "运行中" } else { "未启动" }).into(),
                if running {
                    widgets::Chip::Green
                } else {
                    widgets::Chip::Plain
                },
            ));
            out.push(HeaderTag::Mono(format!("127.0.0.1:{}", crate::capy::PORT)));
        }
        "clash" => {
            out.push(HeaderTag::Chip("出口代理".into(), widgets::Chip::Sky));
            let off = crate::clash::mode() == crate::clash::Mode::Off;
            out.push(HeaderTag::Chip(
                format!("策略：{}", crate::clash::mode().label()),
                if off {
                    widgets::Chip::Plain
                } else {
                    widgets::Chip::BlueOutline
                },
            ));
            out.push(HeaderTag::Mono(crate::clash::endpoint()));
        }
        _ => {}
    }
    if let Some(prov) = &p.provider {
        out.push(HeaderTag::Mono(prov.base_url.clone()));
        out.push(HeaderTag::Mono(prov.chat_path.clone()));
        out.push(HeaderTag::Chip("OpenAI 兼容".into(), widgets::Chip::Sky));
        if prov.driver == "capy" {
            out.push(HeaderTag::Chip("Account".into(), widgets::Chip::Sky));
        } else if prov.driver == "ptero" {
            out.push(HeaderTag::Chip("MCP".into(), widgets::Chip::Sky));
        } else {
            match prov.auth {
                plugins::AuthKind::Bearer => {
                    out.push(HeaderTag::Chip(
                        "API Key".into(),
                        widgets::Chip::BlueOutline,
                    ));
                }
                plugins::AuthKind::None => {
                    out.push(HeaderTag::Chip("免鉴权".into(), widgets::Chip::Plain));
                }
            }
        }
    }
    out
}

fn detail(ui: &mut egui::Ui, model: &mut Model) {
    let Some(p) = model.plugins.item() else {
        return;
    };
    let s = &mut model.plugins;
    let mut back = false;
    if button(ui, "返回列表", 84.0, 26.0, Tone::Secondary).clicked() {
        back = true;
    }
    if back {
        s.back();
        return;
    }
    ui.add_space(2.0);
    // 所有插件（provider / fai / clash / capy）共用同一个标题栏绘制入口，
    // 图标、标题、描述、能力标签的垂直位置与 pill 描边因此只有一处实现。
    card(ui, |ui| detail_header(ui, &p));

    // 非模型通道插件：各自的面板（前置 / 出口代理）
    if p.kind == "fai" {
        fai_panel(ui, s);
        return;
    }
    if p.kind == "clash" {
        clash_panel(ui, s);
        return;
    }

    // 凭据
    let Some(prov) = p.provider.clone() else {
        return;
    };
    if prov.driver == "capy" {
        // Capy 走本机 FAI 前置：凭据是「账户 Cookie」而不是一把 API Key，
        // 还需要 Clash 订阅与起停控制，用专门的面板。
        capy_panel(ui, s);
    } else if prov.driver == "ptero" {
        // Ptero Guest 走本机 FAI 转发：无人工凭据，展示游客 Key 池、
        // 免费模型清单、本地 MCP 服务与依赖状态。
        ptero_panel(ui, s);
    } else {
        card(ui, |ui| {
            section_title(ui, "凭据", "只保存在系统凭据管理器，不写入配置文件");
            if prov.auth == plugins::AuthKind::Bearer {
                if !prov.auth_hint.is_empty() {
                    egui::Frame::none()
                        .fill(t::GOLD_CHIP_BG)
                        .stroke(Stroke::new(1.0_f32, t::GOLD_CHIP_BR))
                        .rounding(Rounding::same(9.0))
                        .inner_margin(egui::Margin::symmetric(11.0, 8.0))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            // 自绘一行：警告图标与说明文字共用同一条视觉中线。
                            let (row, _) = ui.allocate_exact_size(
                                Vec2::new(ui.available_width(), 20.0),
                                Sense::hover(),
                            );
                            let pr = crate::widgets::clip_at(ui, row);
                            icons::warning(
                                &pr,
                                Pos2::new(row.left() + 7.0, row.center().y),
                                6.5,
                                t::GOLD_CHIP_TX,
                            );
                            widgets::draw_text_centered_y(
                                &pr,
                                row.left() + 20.0,
                                row.center().y,
                                &prov.auth_hint,
                                Txt::Caption.font(),
                                t::GOLD_CHIP_TX,
                            );
                        });
                    ui.add_space(9.0);
                }
                let mut save = false;
                let mut probe = false;
                let mut clear = false;
                ui.horizontal(|ui| {
                    let w = (ui.available_width() - 210.0).max(160.0);
                    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 34.0), Sense::hover());
                    let focused = ui.memory(|m| m.has_focus(egui::Id::new("plugin-key")));
                    ui.painter().rect(
                        rect.shrink(0.5),
                        Rounding::same(8.5),
                        t::WHITE,
                        Stroke::new(1.0_f32, if focused { t::ACCENT } else { t::BORDER }),
                    );
                    // 输入框整高居中（与 field() 一致）：容器给满高度交给 Align::Center。
                    let mut child = ui.child_ui(
                        rect.shrink2(Vec2::new(10.0, 0.0)),
                        Layout::left_to_right(Align::Center),
                    );
                    let edit = egui::TextEdit::singleline(&mut s.key_draft)
                        .id(egui::Id::new("plugin-key"))
                        .password(!s.key_visible)
                        .desired_width(child.available_width())
                        .hint_text("粘贴 API Key")
                        .frame(false)
                        .font(Txt::Label.font())
                        .text_color(t::TEXT);
                    child.add(edit);
                    ui.add_space(6.0);
                    if button(
                        ui,
                        if s.key_visible { "隐藏" } else { "显示" },
                        48.0,
                        30.0,
                        Tone::Ghost,
                    )
                    .clicked()
                    {
                        s.key_visible = !s.key_visible;
                    }
                    if button(ui, "保存并验证", 92.0, 30.0, Tone::Primary).clicked() {
                        save = true;
                    }
                });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if button(ui, "打开申请页", 96.0, 28.0, Tone::Secondary).clicked()
                        & !prov.console_url.is_empty()
                    {
                        let _ = open::that(&prov.console_url);
                    }
                    if button(
                        ui,
                        if s.probing {
                            "验证中…"
                        } else {
                            "测试连接"
                        },
                        84.0,
                        28.0,
                        Tone::Secondary,
                    )
                    .clicked()
                    {
                        probe = true;
                    }
                    if s.confirm_clear {
                        if button(ui, "确认清除", 84.0, 28.0, Tone::Danger).clicked() {
                            clear = true;
                        }
                        if button(ui, "取消", 56.0, 28.0, Tone::Secondary).clicked() {
                            s.confirm_clear = false;
                        }
                    } else if button(ui, "清除凭据", 84.0, 28.0, Tone::Secondary).clicked() {
                        s.confirm_clear = true;
                    }
                    if s.probing {
                        ui.add(egui::Spinner::new().size(13.0).color(t::MUTED));
                    }
                });
                let id = p.id.clone();
                if save {
                    s.save_key(&id);
                } else if probe {
                    s.probe(&id);
                } else if clear {
                    s.clear_key(&id);
                }
                if let Some(list) = &s.probe_result {
                    ui.add_space(8.0);
                    ui.horizontal_wrapped(|ui| {
                        inline_text(ui, "端点报告可用：", Txt::Caption, t::MUTED);
                        for m in list.iter().take(8) {
                            mono_chip(ui, m);
                        }
                    });
                }
            } else {
                text_row(ui, "该端点免鉴权，无需配置 Key", Txt::Label, t::MUTED);
            }
        });
    }

    // 模型
    card(ui, |ui| {
        section_title(ui, "可用模型", "");
        // 上游 `/models` 报回来的真实清单优先（含名字与上下文）；
        // 拿不到时回落到插件清单里声明的模型。
        let upstream = plugins::live_models(p.domain());
        let rows: Vec<plugins::ProviderModel> = if upstream.is_empty() {
            prov.models.clone()
        } else {
            upstream
        };
        for m in &rows {
            // 用定义域拼调用名：与模型选择器里的前缀保持一致（旧 ID 前缀仍兼容）
            let id = format!("{}/{}", p.domain(), m.id);
            // 这里只展示模型清单，不提供切换：切换统一走输入框右下角的模型选择器，
            // 两个入口同时可写会让「当前模型」有两个来源。
            let selected = model.settings.model == id;
            let (r, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 34.0), Sense::hover());
            if selected {
                ui.painter()
                    .rect_filled(r, Rounding::same(8.0), t::SKY_CHIP_BG);
            }
            let pr = crate::widgets::clip_at(ui, r);
            // 名字自绘：左对齐 + 统一光学中线，hover/选中不再改变位置
            let name_font = Txt::Body.font();
            let name_w = pr
                .layout_no_wrap(m.label.clone(), name_font.clone(), t::TEXT)
                .size()
                .x;
            widgets::draw_text_centered_y(
                &pr,
                r.left() + 10.0,
                r.center().y,
                &m.label,
                name_font,
                if selected { t::SKY_CHIP_TX } else { t::TEXT },
            );
            let mut x = r.left() + 10.0 + name_w + 8.0;
            if m.free {
                // AD = 使用过程展示广告换免费额度；「限免」是原本收费、
                // 使用 01Code 才免费的模型，两者是不同机制，不能混为一谈。
                if m.ads || plugins::is_ad_model(&m.id) {
                    ad_badge(&pr, &mut x, r.center().y);
                }
                chip_at(
                    &pr,
                    &mut x,
                    r.center().y,
                    "免费",
                    t::GRN_CHIP_BG,
                    t::GRN_CHIP_BR,
                    t::GRN_CHIP_TX,
                );
            }
            if m.vision {
                chip_at(
                    &pr,
                    &mut x,
                    r.center().y,
                    "视觉",
                    t::SKY_CHIP_BG,
                    t::SKY_CHIP_BR,
                    t::SKY_CHIP_TX,
                );
            }
            // 上下文长度：清单没写就用上游实测值（有则标「实测」），
            // 两处都拿不到时写「未标注」，不编造数字。
            let declared = m.ctx;
            let live = plugins::live_ctx(&id);
            let (ctx, measured) = if declared > 0 {
                (format!("{} 上下文", fmt_ctx_num(declared)), false)
            } else if live > 0 {
                (format!("{} 上下文", fmt_ctx_num(live)), true)
            } else {
                (String::new(), false)
            };
            // 右侧从外往内：使用中 / 点击使用 → 上下文 → 实测
            let mut right_edge = r.right() - 12.0;
            let tag = selected.then_some(("使用中", t::SKY_CHIP_TX));
            if let Some((text, color)) = tag {
                let font = Txt::Micro.font();
                let w = pr
                    .layout_no_wrap(text.to_string(), font.clone(), color)
                    .size()
                    .x;
                widgets::draw_text_centered_y(&pr, right_edge - w, r.center().y, text, font, color);
                right_edge -= w + 10.0;
            }
            if !ctx.is_empty() {
                let font = Txt::Micro.font();
                let ctx_w = pr
                    .layout_no_wrap(ctx.clone(), font.clone(), t::FAINT)
                    .size()
                    .x;
                widgets::draw_text_centered_y(
                    &pr,
                    right_edge - ctx_w,
                    r.center().y,
                    &ctx,
                    font,
                    t::FAINT,
                );
                right_edge -= ctx_w + 6.0;
                if measured {
                    let style =
                        widgets::PillStyle::new(Txt::Badge.font(), t::GRN_CHIP_BG, t::GRN_CHIP_TX)
                            .rounding(8.5)
                            .height(17.0)
                            .pad_x(6.0);
                    let w = widgets::PillStyle::width_for(&pr, "实测", &style);
                    let chip = Rect::from_min_max(
                        Pos2::new(right_edge - w, r.center().y - 8.5),
                        Pos2::new(right_edge, r.center().y + 8.5),
                    );
                    widgets::PillStyle::paint(&pr, chip, "实测", &style);
                }
            }
        }
        ui.add_space(4.0);
    });
}

/// FreeAIControl 前置面板：随包发布、由 01Code 起停，不需要单独安装。
///
/// 01Code 维护的是自己的 FAI 发行版（`fai/` 与可执行文件同级），配置由本面板
/// 渲染成 `fai/plugins/capy.yml`，所以这里只做「看状态 + 起停 + 打开目录」。
fn fai_panel(ui: &mut egui::Ui, s: &mut PluginsState) {
    let installed = crate::capy::installed();
    let running = crate::capy::running();
    let ws = crate::agent::active_workspace().unwrap_or_else(crate::agent::workspace);

    card(ui, |ui| {
        section_title(ui, "前置网关", "");
        ui.horizontal_wrapped(|ui| {
            status_pill(ui, installed, "已安装", "未安装");
            status_pill(ui, running, "网关运行中", "网关未启动");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if button(ui, "打开目录", 84.0, 26.0, Tone::Ghost).clicked() {
                    let d = crate::capy::dir();
                    let _ = std::fs::create_dir_all(&d);
                    let _ = open::that(d);
                }
            });
        });
        ui.add_space(10.0);
        path_box(ui, &crate::capy::dir().display().to_string());
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if button(
                ui,
                if running {
                    "停止网关"
                } else {
                    "启动网关"
                },
                96.0,
                30.0,
                if running {
                    Tone::Secondary
                } else {
                    Tone::Primary
                },
            )
            .clicked()
            {
                if running {
                    crate::capy::stop();
                    s.note_ok("已停止 FreeAIControl 前置");
                } else if crate::capy::accounts().is_empty() {
                    s.note_err("请先在 Capy 插件里添加账户");
                } else {
                    let ws =
                        crate::agent::active_workspace().unwrap_or_else(crate::agent::workspace);
                    match crate::capy::start(&ws.display().to_string()) {
                        Ok(()) => s.note_ok(format!("网关已启动，本机端口 {}", crate::capy::PORT)),
                        Err(e) => s.note_err(e),
                    }
                }
            }
            if button(ui, "重启网关", 88.0, 30.0, Tone::Secondary).clicked() {
                crate::capy::stop();
                match crate::capy::start(&ws.display().to_string()) {
                    Ok(()) => s.note_ok("网关已按当前配置重启"),
                    Err(e) => s.note_err(e),
                }
            }
        });
    });

    card(ui, |ui| {
        section_title(ui, "挂载的工作目录", "");
        path_box(ui, &ws.display().to_string());
    });

    // 本地备注：随包发布的 FreeAIControl 使用说明由使用者自己记在本机，
    // 只保存在 config.json，不进插件清单、不进发布包。
    ui.add_space(10.0);
    let mut save_note = false;
    card(ui, |ui| {
        section_title(ui, "本地备注", "只保存在本机配置，不会随发布包分发");
        let (rect, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 72.0), Sense::hover());
        let focused = ui.memory(|m| m.has_focus(egui::Id::new("fai-note")));
        widgets::filled_stroke_rect(
            ui.painter(),
            rect,
            8.0,
            t::WHITE,
            if focused { 1.2 } else { 1.0 },
            if focused { t::ACCENT } else { t::BORDER },
        );
        let mut child = ui.child_ui(
            rect.shrink2(Vec2::new(10.0, 6.0)),
            Layout::top_down(Align::Min),
        );
        let edit = egui::TextEdit::multiline(&mut s.fai_note)
            .id(egui::Id::new("fai-note"))
            .desired_rows(2)
            .desired_width(child.available_width())
            .frame(false)
            .font(Txt::Label.font())
            .text_color(t::TEXT)
            .hint_text("随手记：启动方式、常用配置、连接问题…");
        child.add(edit);
        // 按钮放到输入框下方而不是同一行：多行 TextEdit 会把 child 的剩余高度占满，
        // 同行排按钮会被顶到卡片外面。
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let dirty = s.fai_note.trim() != s.fai_note_saved.trim();
            if button(
                ui,
                "保存备注",
                84.0,
                28.0,
                if dirty {
                    Tone::Primary
                } else {
                    Tone::Secondary
                },
            )
            .clicked()
            {
                save_note = true;
            }
            if !s.fai_note.trim().is_empty()
                && button(ui, "清空", 56.0, 28.0, Tone::Ghost).clicked()
            {
                s.fai_note.clear();
                save_note = true;
            }
        });
    });
    if save_note {
        match crate::config::set_fai_note(&s.fai_note) {
            Ok(()) => {
                s.fai_note_saved = s.fai_note.trim().to_owned();
                s.note_ok(if s.fai_note_saved.is_empty() {
                    "已清空 FreeAIControl 备注"
                } else {
                    "已保存 FreeAIControl 备注"
                });
            }
            Err(e) => s.note_err(e),
        }
    }
}

/// Capy 通道面板：登录链接 + 多账户；出口与前置分别由 ClashCore、FreeAIControl 管。
///
/// 与普通插件的差异在于凭据形态：这里没有「一把 API Key」，而是每个 Capy 账户
/// 一条 `__client` Cookie，由前置 FAI 各自注册设备；因此做成账户列表 + 添加表单。
/// Ptero Guest 面板：游客 Key 池 / 本地 MCP 服务 / 依赖（可用模型用通用栏目）。
fn ptero_panel(ui: &mut egui::Ui, s: &mut PluginsState) {
    let fai_ok = crate::ptero::fai_installed();
    let fai_on = crate::capy::running();
    let mode = crate::clash::mode();

    // 游客 Key：账户行样式与 Capy 一致（圆形序号 + 中部省略 + 右侧状态）。
    card(ui, |ui| {
        section_title(ui, "游客 Key", "");
        let keys = crate::ptero::guest_key_rows();
        if keys.is_empty() {
            widgets::chip(ui, "尚未领取游客 Key", widgets::Chip::Plain);
        }
        for (i, (mask, used, max, _remaining, status)) in keys.iter().enumerate() {
            let (r, resp) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.0), Sense::hover());
            if resp.hovered() {
                ui.painter().rect_filled(r, Rounding::same(7.0), t::HOVER);
            }
            let pr = crate::widgets::clip_at(ui, r);
            let badge =
                Rect::from_center_size(Pos2::new(r.left() + 13.0, r.center().y), Vec2::splat(18.0));
            pr.add(Shape::circle_filled(badge.center(), 9.0, t::GOLD_CHIP_BG));
            crate::widgets::text_in_rect(
                &pr,
                badge,
                &format!("{}", i + 1),
                Txt::Micro.font(),
                t::GOLD_CHIP_TX,
                crate::widgets::TextAlign::Center,
            );
            let text_x = badge.right() + 8.0;
            let limit = r.left() + r.width() * 0.65;
            let max_w = (limit - text_x).max(60.0);
            let font = Txt::Caption.font();
            let shown = mid_ellipsis(&pr, mask, &font, max_w);
            let clip = Rect::from_min_max(Pos2::new(text_x, r.top()), Pos2::new(limit, r.bottom()));
            crate::widgets::draw_text_centered_y(
                &pr.with_clip_rect(clip),
                text_x,
                r.center().y,
                &shown,
                font,
                t::TEXT2,
            );
            // 行 rect 取的是父级可用宽（约卡片内容区的 1.23 倍），
            // 直接按 r.right() 摆放会把徽章画到卡片外被裁掉。
            let right = r.left() + r.width() * 0.77;
            let mut x = right - 14.0;
            let (label, bg, br, fg) = match status {
                crate::ptero::GuestKeyStatus::Available => {
                    ("可用", t::GOLD_CHIP_BG, t::GOLD_CHIP_BR, t::GOLD_CHIP_TX)
                }
                crate::ptero::GuestKeyStatus::Active => {
                    ("已生效", t::GRN_CHIP_BG, t::GRN_CHIP_BR, t::GRN_CHIP_TX)
                }
                crate::ptero::GuestKeyStatus::Exhausted => {
                    ("额度耗尽", t::RED_CHIP_BG, t::RED_CHIP_BR, t::RED_CHIP_TX)
                }
            };
            chip_at(&pr, &mut x, r.center().y, label, bg, br, fg);
            if *max > 0 {
                chip_at(
                    &pr,
                    &mut x,
                    r.center().y,
                    &format!("已用 {used}/{max}"),
                    t::CODE_BG,
                    t::WARN_BR,
                    t::TEXT2,
                );
            }
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if button(ui, "刷新游客 Key", 112.0, 30.0, Tone::Primary).clicked() {
                match crate::ptero::refresh_all() {
                    Ok(keys) => s.note_ok(format!("已刷新游客 Key（当前 {} 个）", keys.len())),
                    Err(e) => s.note_err(format!("刷新失败：{e}")),
                }
            }
            if button(ui, "刷新可用模型", 112.0, 30.0, Tone::Secondary).clicked() {
                match crate::ptero::refresh_models() {
                    Ok(list) => {
                        crate::plugins::invalidate();
                        s.note_ok(format!("已同步 {} 个可用模型", list.len()));
                    }
                    Err(e) => s.note_err(e),
                }
            }
        });
    });

    // 本地 MCP 服务
    let (mcp_up, mcp_err) = crate::ptero::mcp_status();
    card(ui, |ui| {
        section_title(ui, "本地 MCP 服务", "");
        ui.horizontal_wrapped(|ui| {
            status_pill(ui, mcp_up, "监听中", "未启动");
            if !mcp_err.is_empty() {
                widgets::chip(ui, &mcp_err, widgets::Chip::Plain);
            }
        });
        ui.add_space(8.0);
        path_box(ui, &crate::ptero::mcp_url());
    });

    // 依赖关系：强制 FreeAIControl，可选 ClashCore（ClashCore 不感知任何插件）
    card(ui, |ui| {
        section_title(ui, "依赖", "");
        ui.horizontal_wrapped(|ui| {
            let fai_text = if !fai_ok {
                "FreeAIControl：缺少 FreeAIControl.exe / ptero.dll"
            } else if fai_on {
                "FreeAIControl：运行中"
            } else {
                "FreeAIControl：未启动"
            };
            widgets::chip(
                ui,
                fai_text,
                if fai_ok && fai_on {
                    widgets::Chip::Green
                } else {
                    widgets::Chip::Plain
                },
            );
            widgets::chip(
                ui,
                &format!("ClashCore：{}", mode.label()),
                if mode != crate::clash::Mode::Off {
                    widgets::Chip::Sky
                } else {
                    widgets::Chip::Plain
                },
            );
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if button(ui, "前往 FreeAIControl", 128.0, 26.0, Tone::Secondary).clicked() {
                s.open("fai");
            }
            if button(ui, "前往 ClashCore", 112.0, 26.0, Tone::Secondary).clicked() {
                s.open("clashcore");
            }
        });
        let err = crate::ptero::last_error();
        if !err.is_empty() {
            ui.add_space(4.0);
            widgets::chip(ui, &err, widgets::Chip::Plain);
        }
    });
}

fn capy_panel(ui: &mut egui::Ui, s: &mut PluginsState) {
    let accounts = crate::capy::accounts();

    card(ui, |ui| {
        section_title(ui, "Capy 账户", "");
        ui.horizontal_wrapped(|ui| {
            if button(ui, "打开 Capy 登录页", 118.0, 28.0, Tone::Primary).clicked() {
                let _ = open::that("https://capy.ai");
            }
            if button(ui, "如何取 Cookie", 102.0, 28.0, Tone::Secondary).clicked() {
                s.capy_help = true;
            }
        });
        // 按钮行与账户列表/添加表单之间保持紧凑（不再留已删提示语的空位）
        ui.add_space(4.0);

        let mut remove: Option<usize> = None;
        for (i, a) in accounts.iter().enumerate() {
            let (r, resp) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.0), Sense::hover());
            if resp.hovered() {
                ui.painter().rect_filled(r, Rounding::same(7.0), t::HOVER);
            }
            let pr = crate::widgets::clip_at(ui, r);
            // 序号用圆形徽章（米底棕字），和「如何取 Cookie」弹窗里的步骤编号同一形态
            let badge =
                Rect::from_center_size(Pos2::new(r.left() + 13.0, r.center().y), Vec2::splat(18.0));
            pr.add(Shape::circle_filled(badge.center(), 9.0, t::GOLD_CHIP_BG));
            crate::widgets::text_in_rect(
                &pr,
                badge,
                &format!("{}", i + 1),
                Txt::Micro.font(),
                t::GOLD_CHIP_TX,
                crate::widgets::TextAlign::Center,
            );
            // Cookie 占行宽的 80%（右边界硬性限制），超出中间省略
            let body = a.strip_prefix("__client=").unwrap_or(a);
            let text_x = badge.right() + 8.0;
            // 80% 以这一行的实际右边界为基准（Frame 的 max_rect 会给出窗口级
            // 宽度，用它算会一路画到卡片边缘）
            // 行 rect 的宽度取的是父级可用宽（比卡片内容区宽约 1.23 倍），
            // 0.65 × 行宽 ≈ 卡片宽度的 80%（截图逐像素标定）。
            let limit = r.left() + r.width() * 0.65;
            let max_w = (limit - text_x).max(60.0);
            let font = Txt::Caption.font();
            let shown = mid_ellipsis(&pr, body, &font, max_w);
            // 裁剪兜底：即使省略算法估宽有偏差，也不会画过 80% 这条线
            let clip = Rect::from_min_max(Pos2::new(text_x, r.top()), Pos2::new(limit, r.bottom()));
            crate::widgets::draw_text_centered_y(
                &pr.with_clip_rect(clip),
                text_x,
                r.center().y,
                &shown,
                font,
                t::TEXT2,
            );
            // 行 rect 比卡片内容区宽约 1.23 倍，按卡片实际右边界放删除键
            let right = r.left() + r.width() * 0.77;
            let del =
                Rect::from_center_size(Pos2::new(right - 14.0, r.center().y), Vec2::splat(18.0));
            let dresp = ui
                .interact(del, ui.id().with(("capy-del", i)), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            icons::close(
                &crate::widgets::clip_at(ui, del),
                del.center(),
                6.0,
                if dresp.hovered() { t::DEL_TX } else { t::FAINT },
            );
            if dresp.clicked() {
                remove = Some(i);
            }
        }
        if let Some(i) = remove {
            let mut list = accounts.clone();
            list.remove(i);
            match crate::capy::set_accounts(&list) {
                Ok(()) => s.note_ok("已移除该账户"),
                Err(e) => s.note_err(format!("保存失败：{e}")),
            }
        }

        ui.add_space(4.0);
        field(ui, "添加账户", "", &mut s.capy_cookie, "capy-cookie", true);
        if button(ui, "添加账户", 92.0, 28.0, Tone::Primary).clicked() {
            let v = s.capy_cookie.trim().to_string();
            if v.len() < 16 {
                s.note_err("Cookie 看起来不完整，请重新复制");
            } else {
                let mut list = crate::capy::accounts();
                let norm = if v.starts_with("__client") {
                    v.clone()
                } else {
                    format!("__client={v}")
                };
                list.push(norm);
                match crate::capy::set_accounts(&list) {
                    Ok(()) => {
                        s.capy_cookie.clear();
                        s.note_ok("账户已添加");
                    }
                    Err(e) => s.note_err(format!("保存失败：{e}")),
                }
            }
        }
    });

    // 依赖关系：前置负责转发，ClashCore 只影响广告模型的地区限制
    card(ui, |ui| {
        section_title(ui, "依赖", "");
        let fai_on = crate::capy::running();
        let mode = crate::clash::mode();
        ui.horizontal_wrapped(|ui| {
            widgets::chip(
                ui,
                &format!(
                    "FreeAIControl：{}",
                    if fai_on { "运行中" } else { "未启动" }
                ),
                if fai_on {
                    widgets::Chip::Green
                } else {
                    widgets::Chip::Plain
                },
            );
            widgets::chip(
                ui,
                &format!("ClashCore：{}", mode.label()),
                if mode != crate::clash::Mode::Off {
                    widgets::Chip::Sky
                } else {
                    widgets::Chip::Plain
                },
            );
        });
        // 前往按钮独占下一行，和状态胶囊分开，点起来不会误触
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if button(ui, "前往 FreeAIControl", 128.0, 26.0, Tone::Secondary).clicked() {
                s.open("fai");
            }
            if button(ui, "前往 ClashCore", 112.0, 26.0, Tone::Secondary).clicked() {
                s.open("clashcore");
            }
        });
        // 订阅填了但出口不可用时明确说出来，避免「配好了却没模型」的困惑
        if let Some(hint) = crate::capy::proxy_hint() {
            ui.add_space(4.0);
            widgets::chip(ui, hint, widgets::Chip::Plain);
        }
    });
}

/// ClashCore 面板：一键检测 + 订阅 + 出口策略。
///
/// 配置尽量简单：默认只要点「一键检测」，自动认出本机内核与代理端口并启用；
/// 端口、订阅、解析规则这些高级项按需展开，不用的模型（不带 -ads）无需碰。
fn clash_panel(ui: &mut egui::Ui, s: &mut PluginsState) {
    let mode = crate::clash::mode();
    let nodes = crate::clash::nodes();

    // 快速配置：把「我该填什么端口」这个最大门槛收成一次点击。
    card(ui, |ui| {
        section_title(ui, "快速配置", "");
        if button(ui, "一键检测并启用", 152.0, 30.0, Tone::Primary).clicked() {
            s.auto_detect_clash();
        }
    });

    card(ui, |ui| {
        section_title(
            ui,
            "出口代理",
            "只影响插件出口；官方网关、订阅与网页抓取始终直连",
        );
        ui.horizontal(|ui| {
            for (m, label) in [
                (crate::clash::Mode::Off, "关闭"),
                (crate::clash::Mode::All, "所有插件"),
                (crate::clash::Mode::Plugins, "指定插件"),
            ] {
                if button(
                    ui,
                    label,
                    84.0,
                    28.0,
                    if mode == m {
                        Tone::Primary
                    } else {
                        Tone::Secondary
                    },
                )
                .clicked()
                {
                    match crate::clash::set_mode(m) {
                        Ok(()) => s.note_ok(format!("出口策略已改为「{}」", m.label())),
                        Err(e) => s.note_err(format!("保存失败：{e}")),
                    }
                }
            }
        });
        // 手动端点收进折叠区：一键检测过的用户不需要看到它。
        ui.add_space(8.0);
        egui::CollapsingHeader::new(
            RichText::new("手动设置端口")
                .size(Txt::Caption.size())
                .color(t::MUTED),
        )
        .id_source("clash-endpoint-advanced")
        .show(ui, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let w = (ui.available_width() - 100.0).max(160.0);
                let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 34.0), Sense::hover());
                let focused = ui.memory(|m| m.has_focus(egui::Id::new("clash-endpoint")));
                crate::widgets::filled_stroke_rect(
                    ui.painter(),
                    rect,
                    8.5,
                    t::WHITE,
                    1.0,
                    if focused { t::ACCENT } else { t::BORDER },
                );
                // 与 field()/API Key 同一套：整高居中 + 固定 id，展开折叠区也不丢焦点
                let mut child = ui.child_ui(
                    rect.shrink2(Vec2::new(10.0, 0.0)),
                    Layout::left_to_right(Align::Center),
                );
                let mut buf = s.clash_endpoint.clone();
                child.add(
                    egui::TextEdit::singleline(&mut buf)
                        .id(egui::Id::new("clash-endpoint"))
                        .desired_width(child.available_width())
                        .frame(false)
                        .font(Txt::Mono.font())
                        .text_color(t::TEXT)
                        .hint_text("127.0.0.1:7890"),
                );
                if buf != s.clash_endpoint {
                    s.clash_endpoint = buf;
                }
                if button(ui, "保存", 68.0, 30.0, Tone::Secondary).clicked() {
                    match crate::clash::set_endpoint(&s.clash_endpoint.clone()) {
                        Ok(()) => s.note_ok("代理端点已保存"),
                        Err(e) => s.note_err(format!("保存失败：{e}")),
                    }
                }
            });
        });
    });

    card(ui, |ui| {
        section_title(ui, "订阅", "");
        field(ui, "订阅地址", "", &mut s.clash_sub, "clash-sub", true);
        ui.horizontal(|ui| {
            if button(ui, "保存订阅", 88.0, 28.0, Tone::Primary).clicked() {
                match crate::clash::set_subscription(&s.clash_sub.clone()) {
                    Ok(()) => s.note_ok("订阅已保存，重启前置后生效"),
                    Err(e) => s.note_err(format!("保存失败：{e}")),
                }
            }
            if button(
                ui,
                if s.clash_parsing {
                    "解析中…"
                } else {
                    "拉取并解析"
                },
                100.0,
                28.0,
                Tone::Secondary,
            )
            .clicked()
            {
                s.parse_subscription();
            }
            if s.clash_parsing {
                ui.add(egui::Spinner::new().size(13.0).color(t::MUTED));
            }
        });
        ui.add_space(8.0);
        field(
            ui,
            "解析规则",
            "节点名或正则；留空用默认地区 us",
            &mut s.clash_route,
            "clash-route",
            true,
        );
        if button(ui, "保存规则", 82.0, 26.0, Tone::Secondary).clicked() {
            match crate::clash::set_route(&s.clash_route.clone()) {
                Ok(()) => s.note_ok("解析规则已保存"),
                Err(e) => s.note_err(format!("保存失败：{e}")),
            }
        }
        if !nodes.is_empty() {
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                for n in nodes.iter().take(6) {
                    mono_chip(ui, &format!("{} · {}", n.proto, n.name));
                }
                if nodes.len() > 6 {
                    mono_chip(ui, &format!("+{}", nodes.len() - 6));
                }
            });
        }
    });

    if mode == crate::clash::Mode::Plugins {
        card(ui, |ui| {
            section_title(ui, "代理插件", "");
            let items: Vec<plugins::Plugin> = s
                .items
                .iter()
                .filter(|p| p.is_provider() && p.enabled)
                .cloned()
                .collect();
            if items.is_empty() {
                text_row(ui, "没有启用的模型插件", Txt::Caption, t::FAINT);
            }
            for p in items {
                let mut on = crate::clash::plugin_on(&p.id);
                ui.horizontal(|ui| {
                    // 自绘名称与开关共用同一行中线（egui label 的行盒会把文字顶偏）
                    inline_text(ui, &p.name, Txt::Label, t::TEXT);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let now = switch(ui, on);
                        if now != on {
                            on = now;
                            let _ = crate::clash::set_plugin(&p.id, on);
                        }
                    });
                });
            }
        });
    }
}

/// 状态胶囊：true 用绿色，false 用灰色（`off` 文案为空时只画绿色那个）。
/// 状态小标签。统一走 `widgets::chip`（PillStyle 自绘）：
/// 以前这里是 Frame + label，和同页其它 chip 的字号、内边距、垂直位置都对不上。
fn status_pill(ui: &mut egui::Ui, on: bool, label_on: &str, label_off: &str) {
    if !on && label_off.is_empty() {
        return;
    }
    let text = if on { label_on } else { label_off };
    let kind = if on {
        widgets::Chip::Green
    } else {
        widgets::Chip::Plain
    };
    widgets::chip(ui, text, kind);
}

/// 路径展示框：等宽字体、长路径自动换行。
fn path_box(ui: &mut egui::Ui, path: &str) {
    egui::Frame::none()
        .fill(t::CODE_BG)
        .stroke(Stroke::new(1.0_f32, t::BORDER))
        .rounding(Rounding::same(9.0))
        .inner_margin(egui::Margin::symmetric(11.0, 9.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(path)
                    .size(Txt::Caption.size())
                    .monospace()
                    .color(t::TEXT2),
            );
        });
}

/// 按可用宽度做**中间**省略：保留头尾，中间用 `...`。
///
/// 比尾部省略更适合 Cookie/路径这类标识——两端都带着账户或文件信息。
fn mid_ellipsis(p: &egui::Painter, text: &str, font: &FontId, max_w: f32) -> String {
    let w = |s: &str| {
        p.layout_no_wrap(s.to_string(), font.clone(), t::TEXT2)
            .size()
            .x
    };
    if w(text) <= max_w {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let n = chars.len();
    // 从头尾各保留一部分，二分收敛到刚好放得下
    let mut keep = n / 2;
    while keep > 2 {
        let head: String = chars[..keep].iter().collect();
        let tail: String = chars[n - keep..].iter().collect();
        let cand = format!("{head}...{tail}");
        if w(&cand) <= max_w {
            return cand;
        }
        keep -= 1;
    }
    let head: String = chars[..1].iter().collect();
    format!("{head}...")
}

/// Cookie 打码：只留下能辨认出是哪个账户的前后几位。
#[allow(dead_code)]
fn mask_cookie(c: &str) -> String {
    let body = c.strip_prefix("__client=").unwrap_or(c);
    let n = body.chars().count();
    if n <= 12 {
        return body.to_string();
    }
    let head: String = body.chars().take(6).collect();
    let tail: String = body.chars().skip(n - 4).collect();
    format!("{head}…{tail}")
}

fn empty(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 180.0), Sense::hover());
    let p = crate::widgets::clip_at(ui, rect);
    let cy = rect.center().y;

    let icon_r = Rect::from_center_size(Pos2::new(rect.center().x, cy - 36.0), Vec2::splat(44.0));
    p.add(Shape::circle_filled(icon_r.center(), 22.0, t::ACCENT_SOFT));
    icons::sparkle(
        &crate::widgets::clip_at(ui, icon_r),
        icon_r.center(),
        18.0,
        t::ACCENT,
    );

    let title = "还没有插件";
    let font = Txt::Body.font();
    let tw = p
        .layout_no_wrap(title.to_string(), font.clone(), t::TEXT2)
        .size()
        .x;
    widgets::draw_text_centered_y(
        &p,
        rect.center().x - tw * 0.5,
        cy + 2.0,
        title,
        font,
        t::TEXT2,
    );
}

fn card<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    // 宽度要在进 Frame 之前定：Frame 内 `available_width()` 会返回父级（窗口）
    // 宽度，比卡片内容区宽一大截——按它排版，卡片里的「80% 宽度」「右对齐」
    // 全部会算错，元素一路画到卡片边缘。
    const PAD: f32 = 16.0;
    let content_w = (ui.available_width() - PAD * 2.0).max(80.0);
    egui::Frame::none()
        .fill(t::WHITE)
        .stroke(Stroke::new(1.0_f32, t::BORDER))
        .rounding(Rounding::same(12.0))
        .inner_margin(egui::Margin::symmetric(PAD, 13.0))
        .show(ui, |ui| {
            // Frame 默认按内容收缩，这里强制撑满，同页卡片才能左右对齐
            ui.set_width(content_w);
            add(ui)
        })
        .inner
}

fn section_title(ui: &mut egui::Ui, title: &str, hint: &str) {
    // 自绘标题行并统一用视觉中线（`txt_in`）：`ui.label` 的行盒由字体度量决定，
    // 和卡片内其它自绘文字不是同一套基准，观感上标题总是偏高一点。
    // 没有副标题时不再预留那一行高度，只保留标题到内容的固定间距（7px）。
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 18.0), Sense::hover());
    widgets::txt_in(
        &crate::widgets::clip_at(ui, rect),
        rect,
        title,
        Txt::Body,
        t::TEXT,
        widgets::TextAlign::Left,
    );
    if !hint.is_empty() {
        ui.add_space(1.0);
        let (hr, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 16.0), Sense::hover());
        widgets::txt_in(
            &crate::widgets::clip_at(ui, hr),
            hr,
            hint,
            Txt::Caption,
            t::FAINT,
            widgets::TextAlign::Left,
        );
    }
    // allocate 之后 egui 会自动追加一次 item_spacing(3px)，这里再补 4px，
    // 合计 7px——不论有没有副标题，标题与正文的间距都一致。
    ui.add_space(4.0);
}

/// 卡片/面板里的一条普通文字行：统一视觉中线自绘，行高 = 字号 + 5。
/// 替代 `ui.label`：egui 标签的行盒由字体度量决定，和同卡片内自绘文字对不齐。
fn text_row(ui: &mut egui::Ui, text: &str, kind: Txt, color: Color32) -> egui::Rect {
    let (r, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), kind.size() + 5.0),
        Sense::hover(),
    );
    widgets::txt_in(
        &crate::widgets::clip_at(ui, r),
        r,
        text,
        kind,
        color,
        widgets::TextAlign::Left,
    );
    r
}

/// 横向排布时的一段文字（只占文字宽度）：垂直中线与同行控件保持一致。
fn inline_text(ui: &mut egui::Ui, text: &str, kind: Txt, color: Color32) {
    let font = kind.font();
    let w = ui
        .painter()
        .layout_no_wrap(text.to_string(), font.clone(), color)
        .size()
        .x;
    let (r, _) = ui.allocate_exact_size(Vec2::new(w, kind.size() + 5.0), Sense::hover());
    widgets::draw_text_centered_y(
        &crate::widgets::clip_at(ui, r),
        r.left(),
        r.center().y,
        text,
        font,
        color,
    );
}

/// 在指定中线 `cy` 上自绘一个 Chip（用于无法走 egui 布局的自绘标题行）。
fn header_chip_at(p: &egui::Painter, x: &mut f32, cy: f32, text: &str, kind: widgets::Chip) {
    let (bg, br, tx) = kind.colors();
    let style = widgets::PillStyle::new(Txt::Caption.font(), bg, tx)
        .border(br)
        .height(20.0);
    let w = widgets::PillStyle::width_for(p, text, &style);
    let r = Rect::from_min_max(Pos2::new(*x, cy - 10.0), Pos2::new(*x + w, cy + 10.0));
    widgets::PillStyle::paint(p, r, text, &style);
    *x += w + 6.0;
}

fn mono_chip(ui: &mut egui::Ui, text: &str) {
    let style = mono_style(20.0);
    let w = widgets::PillStyle::width_for(ui.painter(), text, &style);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, style.height), Sense::hover());
    widgets::PillStyle::paint(&crate::widgets::clip_at(ui, rect), rect, text, &style);
}

/// 插件页的小标签。统一走 `widgets::PillStyle`：背景、描边、文字三者用同一个 rect，
/// 描边内缩 0.5px，不会出现「顶部被切一条」；文字也自动共用全站光学中线。
fn chip_at(
    p: &egui::Painter,
    x: &mut f32,
    cy: f32,
    text: &str,
    bg: Color32,
    br: Color32,
    fg: Color32,
) {
    let style = widgets::PillStyle::new(Txt::Badge.font(), bg, fg)
        .border(br)
        .rounding(8.0)
        .height(16.0)
        .pad_x(6.0);
    let w = widgets::PillStyle::width_for(p, text, &style);
    let r = Rect::from_min_max(Pos2::new(*x, cy - 8.0), Pos2::new(*x + w, cy + 8.0));
    widgets::PillStyle::paint(p, r, text, &style);
    *x += w + 5.0;
}

/// 「AD」迷你徽章：广告免费模型专用的实心小方块（比常规标签更短、更醒目）。
fn ad_badge(p: &egui::Painter, x: &mut f32, cy: f32) {
    let style = widgets::PillStyle::new(Txt::Badge.font(), t::GOLD_CHIP_BG, t::GOLD_CHIP_TX)
        .border(t::GOLD_CHIP_BR)
        .rounding(4.0)
        .height(14.0)
        .pad_x(4.0);
    let w = widgets::PillStyle::width_for(p, "AD", &style);
    let r = Rect::from_min_max(Pos2::new(*x, cy - 7.0), Pos2::new(*x + w, cy + 7.0));
    widgets::PillStyle::paint(p, r, "AD", &style);
    *x += w + 4.0;
}

fn switch(ui: &mut egui::Ui, on: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(38.0, 21.0), Sense::click());
    let p = crate::widgets::clip_at(ui, rect);
    let bg = if on {
        t::ACCENT
    } else {
        Color32::from_rgb(0xDF, 0xD9, 0xCD)
    };
    p.rect_filled(rect, Rounding::same(rect.height() * 0.5), bg);
    let cx = if on {
        rect.right() - 10.5
    } else {
        rect.left() + 10.5
    };
    p.circle_filled(Pos2::new(cx, rect.center().y), 8.5, t::WHITE);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if resp.clicked() {
        !on
    } else {
        on
    }
}

/// 凭据弹窗：请求因 Key 缺失/失效被打回时自动出现，用户当场处理完再继续。
pub fn auth_modal(ctx: &egui::Context, model: &mut Model) {
    let Some(prompt) = model.plugin_auth.clone() else {
        return;
    };
    let mut close = false;
    let mut go_center = false;
    let mut save = false;
    let mut probe = false;
    let plugin_id = prompt.plugin.clone();
    let mut state_key = model.plugins.key_draft.clone();
    if model.plugins.selected.as_deref() != Some(plugin_id.as_str()) {
        state_key = plugins::key(&plugin_id).unwrap_or_default();
    }
    egui::Window::new("plugin-auth")
        .title_bar(false)
        .resizable(false)
        .collapsible(false)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .fixed_size(Vec2::new(372.0, 0.0))
        .frame(
            egui::Frame::none()
                .fill(t::WHITE)
                .stroke(Stroke::new(1.0_f32, t::BORDER))
                .rounding(Rounding::same(14.0))
                .inner_margin(egui::Margin::same(15.0))
                .shadow(egui::epaint::Shadow {
                    offset: Vec2::new(0.0, 8.0),
                    blur: 24.0,
                    spread: 0.0,
                    color: Color32::from_black_alpha(28),
                }),
        )
        .show(ctx, |ui| {
            // 头部：图标块与「标题 + 副标题」两行按整体中线对齐。
            // 之前图标 30px、文字两行约 36px，用 horizontal 顶对齐就差了半个行高。
            let head_h = 30.0;
            let (head, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), head_h), Sense::hover());
            let hp = crate::widgets::clip_at(ui, head);
            let tile = Rect::from_center_size(
                Pos2::new(head.left() + 15.0, head.center().y),
                Vec2::splat(30.0),
            );
            hp.rect_filled(tile, Rounding::same(9.0), t::GOLD_CHIP_BG);
            // 三角警示的墨迹重心比盒子中心高 1px，同步下移
            icons::warning(
                &hp,
                tile.center() + Vec2::new(0.0, 1.0),
                9.5,
                t::GOLD_CHIP_TX,
            );
            let tx = tile.right() + 11.0;
            // 只有一行标题：与图标块严格共用同一条中线
            crate::widgets::txt(
                &hp,
                tx,
                head.center().y,
                &format!("{} 需要授权", prompt.plugin_name),
                crate::widgets::Txt::Section,
                t::TEXT,
            );
            ui.add_space(10.0);
            let info = plugins::get(&plugin_id);
            if let Some(p) = info.as_ref().and_then(|p| p.provider.as_ref()) {
                // 说明行紧跟标题，间距收窄到 4px；空说明不留空位
                if !p.auth_hint.trim().is_empty() {
                    ui.label(
                        RichText::new(&p.auth_hint)
                            .size(Txt::Caption.size())
                            .color(t::FAINT),
                    );
                    ui.add_space(4.0);
                }
                let (rect, _) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 32.0), Sense::hover());
                ui.painter().rect(
                    rect,
                    Rounding::same(9.0),
                    t::WHITE,
                    Stroke::new(1.0_f32, t::BORDER),
                );
                let mut child = ui.child_ui(
                    rect.shrink2(Vec2::new(10.0, 6.0)),
                    Layout::left_to_right(Align::Center),
                );
                child.add(
                    egui::TextEdit::singleline(&mut state_key)
                        .id(egui::Id::new("plugin-auth-key"))
                        .password(true)
                        .desired_width(child.available_width())
                        .hint_text("粘贴 API Key")
                        .frame(false)
                        .font(Txt::Label.font())
                        .text_color(t::TEXT),
                );
                ui.add_space(9.0);
                ui.horizontal(|ui| {
                    if button(ui, "保存并继续", 100.0, 30.0, Tone::Primary).clicked() {
                        save = true;
                    }
                    if button(ui, "测试连接", 84.0, 30.0, Tone::Secondary).clicked() {
                        probe = true;
                    }
                    if button(ui, "打开申请页", 96.0, 30.0, Tone::Secondary).clicked()
                        & !p.console_url.is_empty()
                    {
                        let _ = open::that(&p.console_url);
                    }
                });
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if button(ui, "去插件中心", 92.0, 28.0, Tone::Secondary).clicked() {
                    go_center = true;
                }
                if button(ui, "稍后", 56.0, 28.0, Tone::Secondary).clicked() {
                    close = true;
                }
            });
        });
    let draft = state_key.clone();
    model.plugins.key_draft = state_key;
    if save {
        model.plugins.selected = Some(plugin_id.clone());
        model.plugins.key_draft = draft;
        model.plugins.save_key(&plugin_id);
        model.plugin_auth = None;
    } else if probe {
        model.plugins.probe(&plugin_id);
    }
    if go_center {
        model.page = crate::model::Page::Skills;
        model.plugins.open(&plugin_id);
        model.plugin_auth = None;
    }
    if close {
        model.plugin_auth = None;
    }
}
