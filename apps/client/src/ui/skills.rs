//! 插件中心 — 市场 / 详情 / 编辑器
//!
//! 布局约束：卡片按「可用宽度」分列，文本列宽度由徽标 + 操作列反推，
//! 所有文字都先测宽再截断，避免长名称/版本号顶到按钮上。

use crate::{
    icons,
    model::{Model, Page},
    skills, theme as t,
    widgets::{self},
};
use eframe::egui::{
    self, Align2, Color32, FontId, Painter, Pos2, Rect, RichText, Rounding, Sense, Shape, Stroke,
    Vec2,
};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::{Duration, Instant};

const CARD_H: f32 = 96.0;
const CARD_GAP: f32 = 12.0;
const CARD_PAD: f32 = 12.0;
const ACTION_W: f32 = 56.0;
const BADGE: f32 = 38.0;
const PAGE_PAD: f32 = 22.0;
const MARKET_MAX: f32 = 1010.0;
const DETAIL_MAX: f32 = 900.0;
const FORM_MAX: f32 = 1080.0;

pub struct SkillsState {
    /// 页签：0 = 技能（只注入提示词）1 = 插件（可执行能力）
    pub tab: u8,
    pub items: Vec<skills::Skill>,
    pub status: String,
    pub status_at: Option<Instant>,
    pub status_bad: bool,
    pub show_create: bool,
    pub editing: Option<String>,
    pub name: String,
    pub description: String,
    pub instructions: String,
    pub focus_name: bool,
    pub search: String,
    pub filter: usize,
    pub confirm_remove: Option<String>,
    pub selected: Option<String>,
    pub manage: bool,
    pub config_draft: HashMap<String, Value>,
    pub config_json: String,
    /// 插件页签请求重新扫描插件目录
    pub rescan_plugins: bool,
}

impl SkillsState {
    pub fn new() -> Self {
        let mut s = Self {
            tab: 0,
            items: Vec::new(),
            status: String::new(),
            status_at: None,
            status_bad: false,
            show_create: false,
            editing: None,
            name: String::new(),
            description: String::new(),
            instructions: String::new(),
            focus_name: false,
            search: String::new(),
            filter: 0,
            confirm_remove: None,
            selected: None,
            manage: false,
            config_draft: HashMap::new(),
            config_json: String::new(),
            rescan_plugins: false,
        };
        skills::ensure_builtins();
        s.refresh();
        s
    }

    pub fn refresh(&mut self) {
        self.items = skills::list();
        if let Some(folder) = &self.confirm_remove {
            if !self.items.iter().any(|s| &s.folder == folder) {
                self.confirm_remove = None;
            }
        }
        if let Some(folder) = &self.selected {
            if !self.items.iter().any(|s| &s.folder == folder) {
                self.selected = None;
            }
        }
    }

    pub fn note_ok(&mut self, msg: impl Into<String>) {
        self.status = msg.into();
        self.status_at = Some(Instant::now());
        self.status_bad = false;
    }

    fn note_err(&mut self, msg: impl Into<String>) {
        self.status = msg.into();
        self.status_at = Some(Instant::now());
        self.status_bad = true;
    }

    pub fn install_folder(&mut self) {
        let Some(dir) = rfd::FileDialog::new()
            .set_title("选择 Skill / 插件文件夹")
            .pick_folder()
        else {
            return;
        };
        match skills::install_from_dir(&dir) {
            Ok(name) => {
                self.refresh();
                self.note_ok(format!("已安装插件：{name}"));
                self.start_detail(&name);
            }
            Err(e) => self.note_err(format!("安装失败：{e}")),
        }
    }

    pub fn install_zip(&mut self) {
        let Some(file) = rfd::FileDialog::new()
            .set_title("选择 Skill / 插件 ZIP")
            .add_filter("Skill 插件", &["zip"])
            .pick_file()
        else {
            return;
        };
        match skills::install_from_zip(&file) {
            Ok(name) => {
                self.refresh();
                self.note_ok(format!("已安装插件：{name}"));
                self.start_detail(&name);
            }
            Err(e) => self.note_err(format!("安装失败：{e}")),
        }
    }

    pub fn start_create(&mut self) {
        self.show_create = true;
        self.editing = None;
        self.selected = None;
        self.name.clear();
        self.description.clear();
        self.instructions.clear();
        self.focus_name = true;
        self.confirm_remove = None;
    }

    pub fn start_edit(&mut self, folder: &str) {
        let Some(item) = self.items.iter().find(|s| s.folder == folder).cloned() else {
            return;
        };
        self.show_create = true;
        self.editing = Some(item.folder.clone());
        self.selected = Some(item.folder);
        self.name = item.meta.name;
        self.description = item.meta.description;
        self.instructions = item.instructions;
        self.focus_name = false;
        self.confirm_remove = None;
    }

    pub fn start_detail(&mut self, folder: &str) {
        if !self.items.iter().any(|s| s.folder == folder) {
            return;
        }
        self.selected = Some(folder.to_string());
        self.show_create = false;
        self.confirm_remove = None;
        self.load_config();
    }

    pub fn back_market(&mut self) {
        self.selected = None;
        self.show_create = false;
    }

    /// 从侧栏进入插件市场时回到列表根页，避免停留在上次的详情/表单。
    pub fn show_market(&mut self) {
        self.selected = None;
        self.show_create = false;
        self.editing = None;
        self.confirm_remove = None;
        self.focus_name = false;
        self.name.clear();
        self.description.clear();
        self.instructions.clear();
        self.refresh();
    }

    pub fn cancel_form(&mut self) {
        self.show_create = false;
        self.editing = None;
        self.name.clear();
        self.description.clear();
        self.instructions.clear();
        self.focus_name = false;
    }

    pub fn save(&mut self) -> bool {
        if self.name.trim().is_empty() {
            self.note_err("请填写插件名称");
            return false;
        }
        if self.instructions.trim().is_empty() {
            self.note_err("请填写插件说明");
            return false;
        }
        if self.editing.is_none() {
            if let Ok(folder) = skills::sanitize_name(&self.name) {
                if self.items.iter().any(|s| s.folder == folder) {
                    self.note_err(format!("已存在同名 Skill「{folder}」，请直接编辑或先移除"));
                    return false;
                }
            }
        }
        let result = if let Some(folder) = &self.editing {
            let enabled = self
                .items
                .iter()
                .find(|s| &s.folder == folder)
                .map(|s| s.meta.enabled)
                .unwrap_or(true);
            skills::update(folder, &self.description, &self.instructions, enabled)
                .map(|_| format!("已保存插件：{}", self.name.trim()))
        } else {
            skills::install(&self.name, &self.description, &self.instructions, true)
                .map(|_| format!("已创建插件：{}", self.name.trim()))
        };
        match result {
            Ok(msg) => {
                self.show_create = false;
                self.editing = None;
                self.name.clear();
                self.description.clear();
                self.instructions.clear();
                self.refresh();
                if self.selected.is_some() {
                    self.load_config();
                }
                self.note_ok(msg);
                true
            }
            Err(e) => {
                self.note_err(format!("保存失败：{e}"));
                false
            }
        }
    }

    pub fn remove(&mut self, folder: &str) {
        match skills::remove(folder) {
            Ok(()) => {
                if self.selected.as_deref() == Some(folder) {
                    self.selected = None;
                }
                if self.editing.as_deref() == Some(folder) {
                    self.cancel_form();
                }
                self.confirm_remove = None;
                self.refresh();
                self.note_ok(format!("已移除插件：{folder}"));
            }
            Err(e) => self.note_err(format!("移除失败：{e}")),
        }
    }

    pub fn set_enabled(&mut self, folder: &str, enabled: bool) {
        match skills::set_enabled(folder, enabled) {
            Ok(()) => {
                self.refresh();
                self.note_ok(if enabled {
                    format!("已启用插件：{folder}")
                } else {
                    format!("已停用插件：{folder}")
                });
            }
            Err(e) => self.note_err(format!("更新失败：{e}")),
        }
    }

    fn install_template(&mut self, template: &skills::BuiltinSkill) {
        if self.items.iter().any(|s| s.folder == template.id) {
            self.start_detail(template.id);
            return;
        }
        match skills::install(template.id, template.desc, template.instructions, true) {
            Ok(_) => {
                self.refresh();
                self.start_detail(template.id);
                self.note_ok(format!("已安装模板：{}", template.name));
            }
            Err(e) => self.note_err(format!("安装失败：{e}")),
        }
    }

    pub fn selected_skill(&self) -> Option<skills::Skill> {
        let folder = self.selected.as_ref()?;
        self.items.iter().find(|s| &s.folder == folder).cloned()
    }

    pub fn load_config(&mut self) {
        let Some(item) = self.selected_skill() else {
            self.config_draft.clear();
            self.config_json.clear();
            return;
        };
        self.config_draft = item.meta.config.clone();
        for field in &item.meta.config_schema {
            self.config_draft
                .entry(field.key.clone())
                .or_insert_with(|| field.default.clone());
        }
        self.config_json = serde_json::to_string_pretty(&Value::Object(
            self.config_draft
                .iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
        ))
        .unwrap_or_else(|_| "{}".into());
    }

    pub fn save_config(&mut self) {
        let Some(folder) = self.selected.clone() else {
            return;
        };
        let Some(item) = self.selected_skill() else {
            return;
        };
        let value = if item.meta.config_schema.is_empty() {
            match serde_json::from_str::<Value>(&self.config_json) {
                Ok(v) if v.is_object() => v,
                _ => {
                    self.note_err("配置必须是 JSON 对象");
                    return;
                }
            }
        } else {
            Value::Object(
                self.config_draft
                    .iter()
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect(),
            )
        };
        match skills::save_config(&folder, &value) {
            Ok(()) => {
                self.refresh();
                self.load_config();
                self.note_ok("插件配置已保存");
            }
            Err(e) => self.note_err(format!("配置保存失败：{e}")),
        }
    }

    fn visible(&self) -> Vec<SkillRow> {
        let query = self.search.trim().to_lowercase();
        self.items
            .iter()
            .filter(|s| match self.filter {
                1 => s.meta.enabled,
                2 => !s.meta.enabled,
                _ => true,
            })
            .filter(|s| {
                query.is_empty()
                    || s.meta.name.to_lowercase().contains(&query)
                    || s.meta.description.to_lowercase().contains(&query)
                    || s.instructions.to_lowercase().contains(&query)
            })
            .map(|s| SkillRow {
                folder: s.folder.clone(),
                name: s.meta.name.clone(),
                description: s.meta.description.clone(),
                version: s.meta.version.clone(),
                enabled: s.meta.enabled,
                builtin: s.meta.builtin,
                preview: preview(&s.instructions),
                has_schema: !s.meta.config_schema.is_empty(),
            })
            .collect()
    }

    fn templates(&self) -> Vec<&'static skills::BuiltinSkill> {
        let query = self.search.trim().to_lowercase();
        skills::TEMPLATES
            .iter()
            .filter(|t| {
                query.is_empty()
                    || t.name.to_lowercase().contains(&query)
                    || t.desc.to_lowercase().contains(&query)
            })
            .collect()
    }
}

struct SkillRow {
    folder: String,
    name: String,
    description: String,
    version: String,
    enabled: bool,
    builtin: bool,
    preview: String,
    has_schema: bool,
}

// ───────────────────────── 绘制原语 ─────────────────────────

#[derive(Clone, Copy, PartialEq)]
pub enum Tone {
    Primary,
    Secondary,
    Danger,
    Ghost,
}

pub fn button(ui: &mut egui::Ui, label: &str, w: f32, h: f32, tone: Tone) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click());
    let hovered = resp.hovered();
    let p = ui.painter_at(rect);
    let (fill, border, tx) = match tone {
        Tone::Primary => (
            if hovered { t::ACCENT_DEEP } else { t::ACCENT },
            Stroke::NONE,
            Color32::WHITE,
        ),
        Tone::Secondary => (
            if hovered { t::HOVER } else { t::WHITE },
            Stroke::new(1.0_f32, if hovered { t::BORDER_CARD } else { t::BORDER }),
            t::TEXT2,
        ),
        Tone::Danger => (
            if hovered { t::DEL_BG } else { t::WHITE },
            Stroke::new(1.0_f32, if hovered { t::DEL_TX } else { t::BORDER }),
            t::DEL_TX,
        ),
        Tone::Ghost => (
            if hovered {
                t::HOVER
            } else {
                Color32::TRANSPARENT
            },
            Stroke::NONE,
            if hovered { t::TEXT } else { t::MUTED },
        ),
    };
    p.add(Shape::rect_filled(rect, Rounding::same(8.0), fill));
    if border != Stroke::NONE {
        // 描边内缩 0.5px：`rect_stroke` 以路径为中心画线，贴着 rect 边缘会有
        // 半个像素落在外面，带边框的按钮视觉高度比无边框的大 1px，
        // 文字看着就像「偏上」。
        p.add(Shape::rect_stroke(
            rect.shrink(0.5),
            Rounding::same(8.0),
            border,
        ));
    }
    // 居中的胶囊文字：按墨迹宽度定位，再走统一的光学居中。
    //
    // 白底深字比深底白字在视觉上偏高约 2px（浅色笔画在深底上被抗锯齿"加粗"，
    // 深色笔画在白底上显细、重心偏上）。这不是逐按钮的手调，而是按底色
    // 给的统一规则：带边框（浅底）的按钮文字统一压 2px。
    let visual_dy = if border == Stroke::NONE { 0.0 } else { 2.0 };
    {
        let font = Txt::Caption.font();
        let w = p
            .layout_no_wrap(label.to_string(), font.clone(), tx)
            .size()
            .x;
        crate::widgets::draw_text_centered_y(
            &p,
            rect.center().x - w * 0.5,
            rect.center().y + visual_dy,
            label,
            font,
            tx,
        );
    }
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

/// 禁用态按钮：外形与 `Tone::Danger` 一致，但灰字灰边、无悬停反馈也不可点。
/// 内置技能用它表示「同款按钮，只是不能移除」，比另起一句「不可移除」更省地方。
use crate::widgets::Txt;

fn disabled_button(ui: &mut egui::Ui, label: &str, w: f32, h: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
    let p = ui.painter_at(rect);
    p.add(Shape::rect_filled(rect, Rounding::same(8.0), t::WHITE));
    p.add(Shape::rect_stroke(
        rect.shrink(0.5),
        Rounding::same(8.0),
        Stroke::new(1.0_f32, t::BORDER),
    ));
    let font = Txt::Caption.font();
    let w = p
        .layout_no_wrap(label.to_string(), font.clone(), t::FAINT)
        .size()
        .x;
    crate::widgets::draw_text_centered_y(
        &p,
        rect.center().x - w * 0.5,
        rect.center().y,
        label,
        font,
        t::FAINT,
    );
}

/// 顶栏分段页签：技能 / 插件。
fn tab(ui: &mut egui::Ui, s: &mut SkillsState, idx: u8, label: &str) -> bool {
    let font = Txt::Label.font();
    let w = text_width(ui, label, 12.0) + 24.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 26.0), Sense::click());
    let on = s.tab == idx;
    let hovered = resp.hovered();
    let p = ui.painter_at(rect);
    let fill = if on {
        t::SKY_CHIP_BG
    } else if hovered {
        t::HOVER
    } else {
        Color32::TRANSPARENT
    };
    p.add(Shape::rect_filled(rect, Rounding::same(7.0), fill));
    if on {
        p.add(Shape::rect_stroke(
            rect,
            Rounding::same(7.0),
            Stroke::new(1.0_f32, t::SKY_CHIP_BR),
        ));
    }
    crate::widgets::text_in_rect(
        &p,
        rect,
        label,
        font,
        if on { t::SKY_CHIP_TX } else { t::MUTED },
        crate::widgets::TextAlign::Center,
    );
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if resp.clicked() && !on {
        s.tab = idx;
        s.selected = None;
        s.show_create = false;
        s.confirm_remove = None;
        return true;
    }
    false
}

fn icon_btn(
    ui: &mut egui::Ui,
    icon: fn(&Painter, Pos2, f32, Color32),
    active: bool,
    tip: &str,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
    let p = ui.painter_at(rect);
    if resp.hovered() || active {
        p.add(Shape::rect_filled(
            rect,
            Rounding::same(7.0),
            if active { t::ACCENT_SOFT } else { t::HOVER },
        ));
    }
    let color = if active {
        t::ACCENT_DEEP
    } else if resp.hovered() {
        t::TEXT
    } else {
        t::TEXT2
    };
    icon(&p, rect.center(), 15.0, color);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.on_hover_text(tip)
}

pub fn text_width(ui: &egui::Ui, text: &str, size: f32) -> f32 {
    ui.fonts(|f| {
        f.layout_no_wrap(text.to_owned(), FontId::proportional(size), t::TEXT)
            .size()
            .x
    })
}

fn hairline(ui: &mut egui::Ui) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 1.0), Sense::hover());
    ui.painter().hline(
        rect.x_range(),
        rect.center().y,
        Stroke::new(1.0_f32, t::BORDER),
    );
}

fn chip_text(ui: &mut egui::Ui, text: &str, size: f32, bg: Color32, br: Color32, tx: Color32) {
    let w = text_width(ui, text, size) + 12.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, size + 7.0), Sense::hover());
    let p = ui.painter_at(rect);
    p.add(Shape::rect_filled(rect, Rounding::same(5.0), bg));
    if br != Color32::TRANSPARENT {
        p.add(Shape::rect_stroke(
            rect,
            Rounding::same(5.0),
            Stroke::new(1.0_f32, br),
        ));
    }
    crate::widgets::text_in_rect(
        &p,
        rect,
        text,
        FontId::proportional(size),
        tx,
        crate::widgets::TextAlign::Center,
    );
}

fn builtin_chip(ui: &mut egui::Ui) {
    chip_text(ui, "内置", 8.5, t::SELECTED, Color32::TRANSPARENT, t::MUTED);
}

fn version_chip(ui: &mut egui::Ui, version: &str) {
    chip_text(
        ui,
        &format!("V{version}"),
        8.5,
        t::PANEL,
        Color32::TRANSPARENT,
        t::FAINT,
    );
}

fn filter_chip(ui: &mut egui::Ui, label: &str, selected: bool) -> bool {
    let font = Txt::Caption.font();
    let w = text_width(ui, label, 11.5) + 24.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 28.0), Sense::click());
    let p = ui.painter_at(rect);
    p.add(Shape::rect_filled(
        rect,
        Rounding::same(14.0),
        if selected {
            t::SKY_CHIP_BG
        } else if resp.hovered() {
            t::HOVER
        } else {
            t::WHITE
        },
    ));
    p.add(Shape::rect_stroke(
        rect,
        Rounding::same(14.0),
        Stroke::new(1.0_f32, if selected { t::SKY_CHIP_BR } else { t::BORDER }),
    ));
    crate::widgets::text_in_rect(
        &p,
        rect,
        label,
        font,
        if selected { t::SKY_CHIP_TX } else { t::MUTED },
        crate::widgets::TextAlign::Center,
    );
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.clicked()
}

fn toggle_switch(ui: &mut egui::Ui, on: bool) -> bool {
    let size = Vec2::new(36.0, 20.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let k = ui.ctx().animate_bool(resp.id, on);
    let p = ui.painter_at(rect);
    let off = Color32::from_rgb(0xDF, 0xD9, 0xCD);
    // 开启态用主题琥珀，与整站配色统一（绿色只留给"成功/产物"语义）
    let bg = widgets::lerp(off, t::ACCENT, k);
    p.add(Shape::rect_filled(rect, Rounding::same(10.0), bg));
    let knob = Pos2::new(
        rect.left() + 10.0 + (rect.width() - 20.0) * k,
        rect.center().y,
    );
    p.circle_filled(
        knob + Vec2::new(0.0, 1.0),
        7.6,
        Color32::from_black_alpha(20),
    );
    p.circle_filled(knob, 7.6, t::WHITE);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.clicked()
}

fn skill_badge(ui: &mut egui::Ui, name: &str, size: f32) {
    // 暖色系徽标：与整站琥珀主题同族，避免冷色跳出来
    let palette = [
        Color32::from_rgb(0xC0, 0x8A, 0x2E),
        Color32::from_rgb(0xA8, 0x6A, 0x2C),
        Color32::from_rgb(0x8E, 0x7A, 0x3A),
        Color32::from_rgb(0xB5, 0x62, 0x3C),
        Color32::from_rgb(0x97, 0x6E, 0x52),
    ];
    let hash = name.bytes().fold(0usize, |acc, b| {
        acc.wrapping_mul(31).wrapping_add(b as usize)
    });
    let color = palette[hash % palette.len()];
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let p = ui.painter_at(rect);
    let rounding = Rounding::same(size * 0.32);
    p.add(Shape::rect_filled(rect, rounding, color));
    let initial = name
        .chars()
        .next()
        .unwrap_or('S')
        .to_uppercase()
        .to_string();
    crate::widgets::text_in_rect(
        &p,
        rect,
        &initial,
        Txt::from_size(size * 0.4).font(),
        Color32::WHITE,
        crate::widgets::TextAlign::Center,
    );
}

fn preview(text: &str) -> String {
    let joined = text
        .lines()
        .map(|l| {
            l.trim()
                .trim_start_matches(['#', '-', '*', '>', ' '])
                .trim()
        })
        .filter(|l| !l.is_empty() && !l.starts_with('|'))
        .take(2)
        .collect::<Vec<_>>()
        .join(" · ");
    let joined = if joined.is_empty() {
        text.trim().to_string()
    } else {
        joined
    };
    let out: String = joined.chars().take(140).collect();
    if joined.chars().count() > 140 {
        format!("{out}…")
    } else {
        out
    }
}

// ───────────────────────── 页面骨架 ─────────────────────────

pub fn show_page(ctx: &egui::Context, model: &mut Model) {
    let mut back_to_chat = false;
    let mut back_plugin = false;
    egui::CentralPanel::default()
        .frame(egui::Frame::none().fill(t::BG_PAGE).inner_margin(0.0))
        .show(ctx, |ui| {
            let plugin_detail = model.skills.tab == 1 && model.plugins.selected.is_some();
            let rect = header(
                ui,
                &mut model.skills,
                plugin_detail,
                &mut back_to_chat,
                &mut back_plugin,
            );
            ui.painter().hline(
                rect.x_range(),
                rect.bottom(),
                Stroke::new(1.0_f32, t::BORDER),
            );
            let max_w = if model.skills.show_create {
                FORM_MAX
            } else if model.skills.selected.is_some() {
                DETAIL_MAX
            } else {
                MARKET_MAX
            };
            if model.skills.tab == 1 {
                // 插件页签自带边距与分栏，交给 ui::plugins 绘制
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        crate::ui::plugins::page(ui, model);
                    });
                return;
            }
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let total = ui.available_width();
                    let side = ((total - max_w) * 0.5).max(PAGE_PAD);
                    egui::Frame::none()
                        .inner_margin(egui::Margin {
                            left: side,
                            right: side,
                            top: 14.0,
                            bottom: 24.0,
                        })
                        .show(ui, |ui| {
                            let s = &mut model.skills;
                            toast(ui, s);
                            if s.show_create {
                                form(ui, s);
                            } else if let Some(item) = s.selected_skill() {
                                detail(ui, s, &item);
                            } else {
                                market(ui, s);
                            }
                        });
                });
        });
    if back_plugin {
        model.plugins.back();
    }
    if back_to_chat {
        model.page = Page::Chat;
    }
}

fn header(
    ui: &mut egui::Ui,
    s: &mut SkillsState,
    plugin_detail: bool,
    back_to_chat: &mut bool,
    back_plugin: &mut bool,
) -> Rect {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 50.0), Sense::hover());
    ui.painter().rect_filled(rect, Rounding::ZERO, t::WHITE);
    let mut bar = ui.child_ui(
        rect.shrink2(Vec2::new(18.0, 10.0)),
        egui::Layout::left_to_right(egui::Align::Center),
    );
    bar.spacing_mut().item_spacing.x = 6.0;

    if icon_btn(&mut bar, icons::arrow_left, false, "返回").clicked() {
        if s.show_create {
            s.cancel_form();
        } else if plugin_detail {
            *back_plugin = true;
        } else if s.selected.is_some() {
            s.back_market();
        } else {
            *back_to_chat = true;
        }
    }
    bar.add_space(4.0);
    let title = if s.show_create {
        if s.editing.is_some() {
            "编辑 Skill"
        } else {
            "新建 Skill"
        }
    } else if plugin_detail || (s.tab == 0 && s.selected.is_some()) {
        if s.tab == 1 {
            "插件详情"
        } else {
            "技能详情"
        }
    } else {
        "插件中心"
    };
    bar.label(
        RichText::new(title)
            .size(Txt::Title.size())
            .color(t::TEXT)
            .strong(),
    );
    if s.show_create {
        // 标题已写明「新建 / 编辑 Skill」，不再叠一个类型胶囊
    } else if s.selected.is_none() {
        bar.add_space(10.0);
        tab(&mut bar, s, 0, "技能");
        tab(&mut bar, s, 1, "插件");
    }

    let menu_id = bar.id().with("skills-add-menu");
    let mut anchor: Option<Rect> = None;
    if s.selected.is_none() && !s.show_create {
        bar.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            if s.tab == 1 {
                // 插件是清单 + 凭据，没有"新建"入口，只保留目录与重扫
                if icon_btn(ui, icons::refresh, false, "重新扫描插件").clicked() {
                    s.rescan_plugins = true;
                }
                if icon_btn(ui, icons::folder, false, "打开插件目录").clicked() {
                    crate::plugins::open_dir();
                }
                return;
            }
            let plus = icon_btn(ui, icons::plus, false, "添加技能");
            let anchor_rect = plus.rect;
            if plus.clicked() {
                if ui.memory(|m| m.is_popup_open(menu_id)) {
                    ui.memory_mut(|m| m.close_popup());
                } else {
                    ui.memory_mut(|m| m.open_popup(menu_id));
                }
            }
            if icon_btn(ui, icons::gear, s.manage, "管理技能").clicked() {
                s.manage = !s.manage;
                s.confirm_remove = None;
            }
            if icon_btn(ui, icons::folder, false, "打开技能目录").clicked() {
                skills::open_dir();
            }
            if icon_btn(ui, icons::refresh, false, "重新扫描").clicked() {
                s.refresh();
                s.note_ok("已重新扫描技能目录");
            }
            anchor = Some(anchor_rect);
        });
    }

    if let Some(anchor) = anchor {
        if bar.memory(|m| m.is_popup_open(menu_id)) {
            add_menu(&bar, menu_id, anchor, s);
        }
    }
    rect
}

/// 右上角“添加插件”菜单：贴右对齐，确保在窗口边缘也不会被裁掉。
fn add_menu(ui: &egui::Ui, menu_id: egui::Id, anchor: Rect, s: &mut SkillsState) {
    let ctx = ui.ctx().clone();
    let area = egui::Area::new(menu_id.with("area"))
        .order(egui::Order::Foreground)
        .fixed_pos(Pos2::new(anchor.right() - 6.0, anchor.bottom() + 6.0))
        .pivot(Align2::RIGHT_TOP)
        .constrain(true)
        .show(&ctx, |ui| {
            egui::Frame::popup(ui.style())
                .fill(t::WHITE)
                .stroke(Stroke::new(1.0_f32, t::BORDER))
                .rounding(Rounding::same(10.0))
                .inner_margin(egui::Margin::symmetric(6.0, 6.0))
                .show(ui, |ui| {
                    ui.set_width(196.0);
                    ui.spacing_mut().item_spacing.y = 1.0;
                    if menu_item(ui, "新建 Skill", "") {
                        s.start_create();
                        ctx.memory_mut(|m| m.close_popup());
                    }
                    if menu_item(ui, "安装文件夹", "") {
                        s.install_folder();
                        ctx.memory_mut(|m| m.close_popup());
                    }
                    if menu_item(ui, "导入压缩包", "") {
                        s.install_zip();
                        ctx.memory_mut(|m| m.close_popup());
                    }
                    ui.add_space(4.0);
                    hairline(ui);
                    ui.add_space(4.0);
                    if menu_item(ui, "打开插件目录", "") {
                        skills::open_dir();
                        ctx.memory_mut(|m| m.close_popup());
                    }
                });
        });
    let inside = ctx
        .input(|i| i.pointer.interact_pos())
        .is_some_and(|p| area.response.rect.contains(p) || anchor.contains(p));
    if (ctx.input(|i| i.pointer.any_pressed()) && !inside)
        || ctx.input(|i| i.key_pressed(egui::Key::Escape))
    {
        ctx.memory_mut(|m| m.close_popup());
    }
}

fn menu_item(ui: &mut egui::Ui, label: &str, hint: &str) -> bool {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 30.0), Sense::click());
    let p = ui.painter_at(rect);
    if resp.hovered() {
        p.add(Shape::rect_filled(
            rect.shrink2(Vec2::new(3.0, 1.0)),
            Rounding::same(6.0),
            t::HOVER,
        ));
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    crate::widgets::txt(
        &p,
        rect.left() + 8.0,
        rect.center().y,
        label,
        crate::widgets::Txt::Label,
        t::TEXT2,
    );
    if !hint.is_empty() {
        let font = Txt::Badge.font();
        let w = p
            .layout_no_wrap(hint.to_string(), font.clone(), t::FAINT)
            .size()
            .x;
        crate::widgets::draw_text_centered_y(
            &p,
            rect.right() - 8.0 - w,
            rect.center().y,
            hint,
            font,
            t::FAINT,
        );
    }
    resp.clicked()
}

/// 成功/失败提示：3.6 秒后自动消失，也可点右侧关闭。
fn toast(ui: &mut egui::Ui, s: &mut SkillsState) {
    let Some(at) = s.status_at else { return };
    if s.status.is_empty() {
        return;
    }
    if at.elapsed() > Duration::from_millis(3600) {
        s.status.clear();
        s.status_at = None;
        return;
    }
    ui.ctx().request_repaint_after(Duration::from_millis(250));
    let (bg, br, tx) = if s.status_bad {
        (t::DEL_BG, Color32::from_rgb(0xF3, 0xC7, 0xC7), t::DEL_TX)
    } else {
        (t::GRN_CHIP_BG, t::GRN_CHIP_BR, t::GRN_CHIP_TX)
    };
    let icon: fn(&Painter, Pos2, f32, Color32) = if s.status_bad {
        icons::warning
    } else {
        icons::check
    };
    // 提示条按内容自适应宽度（不再铺满整行），文字、勾选与关闭统一落在同一条中线上。
    // 逐像素看，底部铺满的圆角框 + 左对齐文字容易显得文字偏高，所以全部改为按中线绘制。
    const PAD_L: f32 = 12.0;
    const ICON: f32 = 13.0;
    const GAP: f32 = 7.0;
    const GAP_CLOSE: f32 = 10.0;
    const CLOSE: f32 = 18.0;
    let font = Txt::Caption.font();
    let text_w = ui
        .painter()
        .layout_no_wrap(s.status.clone(), font.clone(), tx)
        .size()
        .x;
    let want = PAD_L + ICON + GAP + text_w + GAP_CLOSE + CLOSE + PAD_L;
    let w = want.min(ui.available_width()).max(PAD_L * 2.0 + ICON + GAP);
    let h = 30.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
    let p = ui.painter_at(rect);
    p.add(Shape::rect_filled(rect, Rounding::same(9.0), bg));
    p.add(Shape::rect_stroke(
        rect,
        Rounding::same(9.0),
        Stroke::new(1.0_f32, br),
    ));
    let cy = rect.center().y;
    icon(
        &p,
        Pos2::new(rect.left() + PAD_L + ICON * 0.5, cy),
        12.0,
        tx,
    );
    let text_x = rect.left() + PAD_L + ICON + GAP;
    widgets::draw_text_centered_y(&p, text_x, cy, &s.status, font, tx);
    let close_r = Rect::from_center_size(
        Pos2::new(rect.right() - PAD_L - CLOSE * 0.5, cy),
        Vec2::splat(CLOSE),
    );
    let cresp = ui
        .interact(close_r, ui.id().with("skill-toast-close"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    icons::close(
        &ui.painter_at(close_r),
        close_r.center(),
        7.0,
        if cresp.hovered() { t::TEXT2 } else { tx },
    );
    let mut close = false;
    if cresp.clicked() {
        close = true;
    }
    if close {
        s.status.clear();
        s.status_at = None;
    }
    ui.add_space(12.0);
}

// ───────────────────────── 市场 ─────────────────────────

fn market(ui: &mut egui::Ui, s: &mut SkillsState) {
    toolbar(ui, s);
    ui.add_space(16.0);

    let items = s.visible();
    section_header(ui, "已安装", s.items.len());
    ui.add_space(10.0);
    if items.is_empty() {
        empty_state(ui, s);
    } else {
        let (cols, card_w) = grid_metrics(ui.available_width());
        for chunk in items.chunks(cols) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = CARD_GAP;
                for item in chunk {
                    installed_card(ui, item, card_w, s);
                }
            });
            ui.add_space(CARD_GAP);
        }
    }

    ui.add_space(8.0);
    let templates = s.templates();
    if templates.is_empty() {
        return;
    }
    section_header(ui, "技能模板", skills::TEMPLATES.len());
    ui.add_space(10.0);
    let (cols, card_w) = grid_metrics(ui.available_width());
    for chunk in templates.chunks(cols) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = CARD_GAP;
            for template in chunk {
                template_card(ui, template, card_w, s);
            }
        });
        ui.add_space(CARD_GAP);
    }
}

fn toolbar(ui: &mut egui::Ui, s: &mut SkillsState) {
    let all = s.items.len();
    let enabled = s.items.iter().filter(|x| x.meta.enabled).count();
    let disabled = all - enabled;
    let avail = ui.available_width();
    let search_w = (avail * 0.3).clamp(180.0, 260.0);
    let labels = [
        format!("全部 {all}"),
        format!("已启用 {enabled}"),
        format!("已停用 {disabled}"),
    ];
    let filters_w: f32 = labels
        .iter()
        .map(|l| text_width(ui, l, 11.5) + 24.0)
        .sum::<f32>()
        + 12.0;
    let one_row = avail >= filters_w + search_w + 24.0;

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        for (i, label) in labels.iter().enumerate() {
            if filter_chip(ui, label, s.filter == i) {
                s.filter = i;
            }
        }
        if one_row {
            ui.add_space((avail - filters_w - search_w).max(8.0));
            search_box(ui, &mut s.search, search_w);
        }
    });
    if !one_row {
        ui.add_space(8.0);
        search_box(ui, &mut s.search, avail);
    }
}

fn search_box(ui: &mut egui::Ui, text: &mut String, width: f32) {
    egui::Frame::none()
        .fill(t::WHITE)
        .stroke(Stroke::new(1.0_f32, t::BORDER))
        .rounding(Rounding::same(9.0))
        .inner_margin(egui::Margin::symmetric(9.0, 5.0))
        .show(ui, |ui| {
            ui.set_width(width - 18.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                let (r, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                icons::search(&ui.painter_at(r), r.center(), 12.0, t::FAINT);
                let clear_w = if text.is_empty() { 0.0 } else { 20.0 };
                ui.add(
                    egui::TextEdit::singleline(text)
                        .hint_text("搜索技能名称或说明")
                        .frame(false)
                        .margin(egui::Margin::symmetric(0.0, 0.0))
                        .desired_width((ui.available_width() - clear_w).max(16.0)),
                );
                if !text.is_empty() & clear_x(ui) {
                    text.clear();
                }
            });
        });
}

fn clear_x(ui: &mut egui::Ui) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::click());
    let p = ui.painter_at(rect);
    if resp.hovered() {
        p.add(Shape::rect_filled(rect, Rounding::same(8.0), t::HOVER));
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    icons::close(&p, rect.center(), 9.0, t::FAINT);
    resp.clicked()
}

fn section_header(ui: &mut egui::Ui, title: &str, count: usize) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 7.0;
        ui.label(
            RichText::new(title)
                .size(Txt::Section.size())
                .color(t::TEXT)
                .strong(),
        );
        // 计数做成淡淡的圆角小胶囊，比裸数字更能看出是"数量"而不是标题的一部分
        let (r, _) = ui.allocate_exact_size(Vec2::new(22.0, 17.0), Sense::hover());
        let p = ui.painter_at(r);
        p.add(Shape::rect_filled(r, Rounding::same(8.5), t::HOVER));
        crate::widgets::text_in_rect(
            &p,
            r,
            &count.to_string(),
            Txt::Micro.font(),
            t::MUTED,
            crate::widgets::TextAlign::Center,
        );
    });
    ui.add_space(2.0);
}

fn grid_metrics(available: f32) -> (usize, f32) {
    if available >= 620.0 {
        (2, ((available - CARD_GAP) * 0.5).floor())
    } else {
        (1, available.max(240.0))
    }
}

fn empty_state(ui: &mut egui::Ui, s: &mut SkillsState) {
    egui::Frame::none()
        .fill(t::WHITE)
        .stroke(Stroke::new(1.0_f32, t::BORDER))
        .rounding(Rounding::same(14.0))
        .inner_margin(egui::Margin::symmetric(24.0, 22.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.vertical_centered(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(44.0), Sense::hover());
                ui.painter().circle_filled(r.center(), 22.0, t::ACCENT_SOFT);
                icons::sparkle(&ui.painter_at(r), r.center(), 18.0, t::ACCENT);
                ui.add_space(8.0);
                ui.label(
                    RichText::new(if s.items.is_empty() {
                        "还没有安装任何插件"
                    } else {
                        "没有匹配的插件"
                    })
                    .size(Txt::Body.size())
                    .color(t::TEXT)
                    .strong(),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new(if s.items.is_empty() {
                        "从文件夹 / ZIP 安装，或直接安装下方模板"
                    } else {
                        "换个关键词，或把筛选切回「全部」"
                    })
                    .size(Txt::Caption.size())
                    .color(t::MUTED),
                );
                if s.items.is_empty() {
                    ui.add_space(10.0);
                    if button(ui, "安装文件夹", 96.0, 30.0, Tone::Secondary).clicked() {
                        s.install_folder();
                    }
                }
            });
        });
    ui.add_space(CARD_GAP);
}

fn card_shell<R>(
    ui: &mut egui::Ui,
    width: f32,
    id: egui::Id,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, CARD_H), Sense::hover());
    let hovered = ui.rect_contains_pointer(rect);
    let k = ui.ctx().animate_bool_with_time(id, hovered, 0.12);
    let p = ui.painter();
    p.add(Shape::rect_filled(rect, Rounding::same(12.0), t::WHITE));
    p.add(Shape::rect_stroke(
        rect,
        Rounding::same(12.0),
        Stroke::new(1.0_f32, widgets::lerp(t::BORDER, t::SKY_CHIP_BR, k)),
    ));
    let mut child = ui.child_ui(
        rect.shrink(CARD_PAD),
        egui::Layout::top_down(egui::Align::Min),
    );
    child.spacing_mut().item_spacing = Vec2::ZERO;
    add(&mut child)
}

fn installed_card(ui: &mut egui::Ui, item: &SkillRow, width: f32, s: &mut SkillsState) {
    card_shell(
        ui,
        width,
        ui.id().with(("card", item.folder.as_str())),
        |ui| {
            let inner_h = CARD_H - CARD_PAD * 2.0;
            let text_w = (width - CARD_PAD * 2.0 - BADGE - 10.0 - ACTION_W - 10.0).max(80.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.allocate_ui_with_layout(
                    Vec2::new(BADGE, inner_h),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_width(BADGE);
                        ui.add_space(((inner_h - BADGE) * 0.5).max(0.0));
                        skill_badge(ui, &item.name, BADGE);
                    },
                );
                ui.add_space(10.0);
                let h_name = ui.fonts(|f| f.row_height(&Txt::Body.font()));
                let h_desc = ui.fonts(|f| f.row_height(&Txt::Caption.font()));
                let h_prev = ui.fonts(|f| f.row_height(&Txt::Micro.font()));
                let text_h = h_name + 3.0 + h_desc + 3.0 + h_prev;
                ui.allocate_ui_with_layout(
                    Vec2::new(text_w, inner_h),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_width(text_w);
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.add_space(((inner_h - text_h) * 0.5).max(0.0));
                        name_row(ui, item, text_w);
                        ui.add_space(3.0);
                        ui.add(
                            egui::Label::new(
                                RichText::new(item.description.trim())
                                    .size(Txt::Caption.size())
                                    .color(t::MUTED),
                            )
                            .truncate(true),
                        );
                        ui.add_space(3.0);
                        ui.add(
                            egui::Label::new(
                                RichText::new(&item.preview)
                                    .size(Txt::Micro.size())
                                    .color(t::FAINT),
                            )
                            .truncate(true),
                        );
                    },
                );
                ui.add_space(10.0);
                ui.allocate_ui_with_layout(
                    Vec2::new(ACTION_W, inner_h),
                    egui::Layout::top_down(egui::Align::Max),
                    |ui| {
                        ui.set_width(ACTION_W);
                        ui.spacing_mut().item_spacing.y = 5.0;
                        ui.add_space(7.0);
                        if toggle_switch(ui, item.enabled) {
                            s.set_enabled(&item.folder, !item.enabled);
                        }
                        if s.manage {
                            if item.builtin {
                                // 内置技能与其它卡片同构，只把移除按钮画成禁用态
                                disabled_button(ui, "移除", ACTION_W, 26.0);
                            } else if s.confirm_remove.as_deref() == Some(item.folder.as_str()) {
                                if button(ui, "确认", ACTION_W, 26.0, Tone::Danger).clicked() {
                                    s.remove(&item.folder);
                                }
                            } else if button(ui, "移除", ACTION_W, 26.0, Tone::Danger).clicked() {
                                s.confirm_remove = Some(item.folder.clone());
                            }
                        } else if button(
                            ui,
                            if item.has_schema { "配置" } else { "打开" },
                            ACTION_W,
                            26.0,
                            Tone::Secondary,
                        )
                        .clicked()
                        {
                            s.start_detail(&item.folder);
                        }
                    },
                );
            });
        },
    );
}

fn name_row(ui: &mut egui::Ui, item: &SkillRow, text_w: f32) {
    let ver_w = text_width(ui, &format!("V{}", item.version), 8.5) + 12.0;
    let chip_w = if item.builtin {
        text_width(ui, "内置", 8.5) + 12.0
    } else {
        0.0
    };
    let reserve = ver_w + 6.0 + chip_w + if item.builtin { 6.0 } else { 0.0 };
    let name_w = (text_w - reserve).max(48.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.allocate_ui_with_layout(
            Vec2::new(name_w, 19.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_max_width(name_w);
                ui.add(
                    egui::Label::new(
                        RichText::new(&item.name)
                            .size(Txt::Body.size())
                            .color(t::TEXT)
                            .strong(),
                    )
                    .truncate(true),
                );
            },
        );
        if name_w + reserve <= text_w {
            version_chip(ui, &item.version);
            if item.builtin {
                builtin_chip(ui);
            }
        }
    });
}

fn template_card(
    ui: &mut egui::Ui,
    template: &skills::BuiltinSkill,
    width: f32,
    s: &mut SkillsState,
) {
    let installed = s.items.iter().any(|x| x.folder == template.id);
    card_shell(ui, width, ui.id().with(("tpl", template.id)), |ui| {
        let inner_h = CARD_H - CARD_PAD * 2.0;
        let text_w = (width - CARD_PAD * 2.0 - BADGE - 10.0 - ACTION_W - 10.0).max(80.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.allocate_ui_with_layout(
                Vec2::new(BADGE, inner_h),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(BADGE);
                    ui.add_space(((inner_h - BADGE) * 0.5).max(0.0));
                    skill_badge(ui, template.name, BADGE);
                },
            );
            ui.add_space(10.0);
            let h_name = ui.fonts(|f| f.row_height(&Txt::Body.font()));
            let h_desc = ui.fonts(|f| f.row_height(&Txt::Caption.font()));
            let h_prev = ui.fonts(|f| f.row_height(&Txt::Micro.font()));
            let text_h = h_name + 2.0 + h_desc + 2.0 + h_prev;
            ui.allocate_ui_with_layout(
                Vec2::new(text_w, inner_h),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(text_w);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.add_space(((inner_h - text_h) * 0.5).max(0.0));
                    ui.add(
                        egui::Label::new(
                            RichText::new(template.name)
                                .size(Txt::Body.size())
                                .color(t::TEXT)
                                .strong(),
                        )
                        .truncate(true),
                    );
                    ui.add_space(2.0);
                    ui.add(
                        egui::Label::new(
                            RichText::new(template.desc)
                                .size(Txt::Caption.size())
                                .color(t::MUTED),
                        )
                        .truncate(true),
                    );
                    ui.add_space(2.0);
                    ui.add(
                        egui::Label::new(
                            RichText::new(preview(template.instructions))
                                .size(Txt::Micro.size())
                                .color(t::FAINT),
                        )
                        .truncate(true),
                    );
                },
            );
            ui.add_space(10.0);
            ui.allocate_ui_with_layout(
                Vec2::new(ACTION_W, inner_h),
                egui::Layout::top_down(egui::Align::Max),
                |ui| {
                    ui.set_width(ACTION_W);
                    ui.add_space(((inner_h - 26.0) * 0.5).max(0.0));
                    if installed {
                        if button(ui, "查看", ACTION_W, 26.0, Tone::Secondary).clicked() {
                            s.start_detail(template.id);
                        }
                    } else if button(ui, "安装", ACTION_W, 26.0, Tone::Primary).clicked() {
                        s.install_template(template);
                    }
                },
            );
        });
    });
}

fn detail(ui: &mut egui::Ui, s: &mut SkillsState, item: &skills::Skill) {
    hero_card(ui, s, item);
    ui.add_space(14.0);
    config_card(ui, s, item);
    ui.add_space(14.0);
    instructions_card(ui, item);
}

fn hero_card(ui: &mut egui::Ui, s: &mut SkillsState, item: &skills::Skill) {
    egui::Frame::none()
        .fill(t::WHITE)
        .stroke(Stroke::new(1.0_f32, t::BORDER))
        .rounding(Rounding::same(14.0))
        .inner_margin(egui::Margin::symmetric(18.0, 16.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                skill_badge(ui, &item.meta.name, 44.0);
                ui.add_space(12.0);
                let right_w = 108.0;
                let text_w = (ui.available_width() - right_w - 8.0).max(160.0);
                ui.allocate_ui_with_layout(
                    Vec2::new(text_w, 0.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_width(text_w);
                        ui.spacing_mut().item_spacing.y = 5.0;
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 7.0;
                            ui.label(
                                RichText::new(&item.meta.name)
                                    .size(Txt::Title.size())
                                    .color(t::TEXT)
                                    .strong(),
                            );
                            version_chip(ui, &item.meta.version);
                            if item.meta.builtin {
                                builtin_chip(ui);
                            }
                            if !item.meta.author.trim().is_empty() {
                                ui.label(
                                    RichText::new(&item.meta.author)
                                        .size(Txt::Micro.size())
                                        .color(t::FAINT),
                                );
                            }
                        });
                        if !item.meta.description.trim().is_empty() {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(item.meta.description.trim())
                                        .size(Txt::Label.size())
                                        .color(t::MUTED),
                                )
                                .wrap(true),
                            );
                        }
                        ui.label(
                            RichText::new(&item.folder)
                                .size(Txt::Badge.size())
                                .color(t::FAINT)
                                .monospace(),
                        );
                    },
                );
                ui.allocate_ui_with_layout(
                    Vec2::new(right_w, 0.0),
                    egui::Layout::top_down(egui::Align::Max),
                    |ui| {
                        ui.set_width(right_w);
                        ui.spacing_mut().item_spacing.y = 5.0;
                        if toggle_switch(ui, item.meta.enabled) {
                            s.set_enabled(&item.folder, !item.meta.enabled);
                        }
                        ui.label(
                            RichText::new(if item.meta.enabled {
                                "已启用"
                            } else {
                                "已停用"
                            })
                            .size(Txt::Badge.size())
                            .color(if item.meta.enabled {
                                t::GRN_CHIP_TX
                            } else {
                                t::FAINT
                            }),
                        );
                    },
                );
            });
            ui.add_space(12.0);
            hairline(ui);
            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.spacing_mut().item_spacing.y = 8.0;
                if !item.meta.builtin
                    & button(ui, "编辑说明", 86.0, 30.0, Tone::Secondary).clicked()
                {
                    s.start_edit(&item.folder);
                }
                if button(ui, "打开目录", 86.0, 30.0, Tone::Secondary).clicked() {
                    let _ = open::that(&item.dir);
                }
                if item.meta.builtin {
                    ui.label(
                        RichText::new("内置插件由客户端维护，不可编辑或卸载")
                            .size(Txt::Micro.size())
                            .color(t::FAINT),
                    );
                } else if s.confirm_remove.as_deref() == Some(item.folder.as_str()) {
                    if button(ui, "确认卸载", 86.0, 30.0, Tone::Danger).clicked() {
                        s.remove(&item.folder);
                    }
                    if button(ui, "取消", 64.0, 30.0, Tone::Ghost).clicked() {
                        s.confirm_remove = None;
                    }
                } else if button(ui, "卸载插件", 80.0, 30.0, Tone::Ghost).clicked() {
                    s.confirm_remove = Some(item.folder.clone());
                }
            });
        });
}

fn config_card(ui: &mut egui::Ui, s: &mut SkillsState, item: &skills::Skill) {
    egui::Frame::none()
        .fill(t::WHITE)
        .stroke(Stroke::new(1.0_f32, t::BORDER))
        .rounding(Rounding::same(14.0))
        .inner_margin(egui::Margin::symmetric(18.0, 16.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new("插件配置").size(Txt::Section.size()).strong());
                ui.label(
                    RichText::new("保存后随 Skill 注入 Agent")
                        .size(Txt::Micro.size())
                        .color(t::FAINT),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    chip_text(
                        ui,
                        if item.meta.config_schema.is_empty() {
                            "JSON"
                        } else {
                            "表单"
                        },
                        8.5,
                        t::CODE_BG,
                        Color32::TRANSPARENT,
                        t::MUTED,
                    );
                });
            });
            ui.add_space(10.0);

            if item.meta.config_schema.is_empty() {
                let valid = serde_json::from_str::<Value>(&s.config_json)
                    .map(|v| v.is_object())
                    .unwrap_or(false);
                egui::Frame::none()
                    .fill(t::CODE_BG)
                    .stroke(Stroke::new(
                        1.0_f32,
                        if valid {
                            t::BORDER
                        } else {
                            Color32::from_rgb(0xF3, 0xC7, 0xC7)
                        },
                    ))
                    .rounding(Rounding::same(9.0))
                    .inner_margin(egui::Margin::symmetric(10.0, 8.0))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(
                            egui::TextEdit::multiline(&mut s.config_json)
                                .desired_rows(4)
                                .desired_width(f32::INFINITY)
                                .frame(false)
                                .font(egui::TextStyle::Monospace),
                        );
                    });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if valid {
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
                        icons::check(&ui.painter_at(r), r.center(), 9.0, t::GRN_CHIP_TX);
                        ui.label(
                            RichText::new("JSON 对象合法")
                                .size(Txt::Micro.size())
                                .color(t::GRN_CHIP_TX),
                        );
                    } else {
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
                        icons::warning(&ui.painter_at(r), r.center(), 9.0, t::DEL_TX);
                        ui.label(
                            RichText::new("需要合法的 JSON 对象，否则无法保存")
                                .size(Txt::Micro.size())
                                .color(t::DEL_TX),
                        );
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if button(ui, "格式化", 64.0, 26.0, Tone::Ghost).clicked() {
                            if let Ok(v) = serde_json::from_str::<Value>(&s.config_json) {
                                if let Ok(text) = serde_json::to_string_pretty(&v) {
                                    s.config_json = text;
                                }
                            }
                        }
                    });
                });
            } else {
                let schema = item.meta.config_schema.clone();
                for field in &schema {
                    let label = if field.label.trim().is_empty() {
                        field.key.as_str()
                    } else {
                        field.label.as_str()
                    };
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(label)
                                .size(Txt::Caption.size())
                                .color(t::TEXT)
                                .strong(),
                        );
                        if !field.description.trim().is_empty() {
                            ui.label(
                                RichText::new(field.description.trim())
                                    .size(Txt::Micro.size())
                                    .color(t::FAINT),
                            );
                        }
                    });
                    ui.add_space(4.0);
                    let current = s
                        .config_draft
                        .entry(field.key.clone())
                        .or_insert_with(|| field.default.clone());
                    match field.kind.as_str() {
                        "bool" => {
                            let mut b = current.as_bool().unwrap_or(false);
                            ui.horizontal(|ui| {
                                if toggle_switch(ui, b) {
                                    b = !b;
                                    *current = json!(b);
                                }
                                ui.label(
                                    RichText::new(if b { "启用" } else { "关闭" })
                                        .size(Txt::Micro.size())
                                        .color(t::MUTED),
                                );
                            });
                        }
                        "number" => {
                            let mut n = current.as_f64().unwrap_or(0.0);
                            if ui
                                .add_sized([140.0, 28.0], egui::DragValue::new(&mut n).speed(1.0))
                                .changed()
                            {
                                *current = json!(n);
                            }
                        }
                        "select" => {
                            let current_s = current.as_str().unwrap_or("").to_string();
                            egui::ComboBox::from_id_source((
                                "skill-config",
                                item.folder.as_str(),
                                field.key.as_str(),
                            ))
                            .width(220.0)
                            .selected_text(if current_s.is_empty() {
                                "请选择".to_string()
                            } else {
                                current_s.clone()
                            })
                            .show_ui(ui, |ui| {
                                for opt in &field.options {
                                    if ui.selectable_label(&current_s == opt, opt).clicked() {
                                        *current = json!(opt);
                                    }
                                }
                            });
                        }
                        "multiline" => {
                            let mut text = current.as_str().unwrap_or("").to_string();
                            if input_box(ui, &mut text, "每行一个值", 4).changed() {
                                *current = json!(text);
                            }
                        }
                        _ => {
                            let mut text = current.as_str().unwrap_or("").to_string();
                            if input_box(ui, &mut text, "填写配置值", 1).changed() {
                                *current = json!(text);
                            }
                        }
                    }
                    ui.add_space(9.0);
                }
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if button(ui, "保存配置", 96.0, 32.0, Tone::Primary).clicked() {
                    s.save_config();
                }
                if button(ui, "恢复已保存", 92.0, 32.0, Tone::Ghost).clicked() {
                    s.load_config();
                }
            });
        });
}

fn instructions_card(ui: &mut egui::Ui, item: &skills::Skill) {
    egui::Frame::none()
        .fill(t::WHITE)
        .stroke(Stroke::new(1.0_f32, t::BORDER))
        .rounding(Rounding::same(14.0))
        .inner_margin(egui::Margin::symmetric(18.0, 16.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("说明 / 指令")
                        .size(Txt::Section.size())
                        .strong(),
                );
                ui.label(
                    RichText::new(format!("{} 字符", item.instructions.chars().count()))
                        .size(Txt::Micro.size())
                        .color(t::FAINT),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if button(ui, "复制", 62.0, 26.0, Tone::Secondary).clicked() {
                        ui.ctx().copy_text(item.instructions.clone());
                    }
                });
            });
            ui.add_space(10.0);
            egui::Frame::none()
                .fill(t::CODE_BG)
                .rounding(Rounding::same(9.0))
                .inner_margin(egui::Margin::symmetric(12.0, 10.0))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    egui::ScrollArea::vertical()
                        .id_source(("skill-instructions", item.folder.as_str()))
                        .max_height(320.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&item.instructions)
                                        .size(Txt::Caption.size())
                                        .monospace()
                                        .color(t::TEXT2),
                                )
                                .selectable(true)
                                .wrap(true),
                            );
                        });
                });
        });
}

// ───────────────────────── 编辑器 ─────────────────────────

fn form(ui: &mut egui::Ui, s: &mut SkillsState) {
    let total = ui.available_width();
    let gap = 16.0;
    if total >= 740.0 {
        let left = ((total - gap) * 0.6).clamp(420.0, total - gap - 300.0);
        let right = (total - gap - left).max(300.0);
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(
                Vec2::new(left, 0.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| form_card(ui, s),
            );
            ui.add_space(gap);
            ui.allocate_ui_with_layout(
                Vec2::new(right, 0.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| preview_card(ui, s),
            );
        });
    } else {
        form_card(ui, s);
        ui.add_space(14.0);
        preview_card(ui, s);
    }
}

fn form_card(ui: &mut egui::Ui, s: &mut SkillsState) {
    egui::Frame::none()
        .fill(t::WHITE)
        .stroke(Stroke::new(1.0_f32, t::BORDER))
        .rounding(Rounding::same(14.0))
        .inner_margin(egui::Margin::symmetric(20.0, 16.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("基本信息")
                            .size(Txt::Title.size())
                            .color(t::TEXT)
                            .strong(),
                    );
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new("提示词型插件：说明与配置会注入 Agent 系统提示词，不执行本地代码")
                            .size(Txt::Micro.size())
                            .color(t::MUTED),
                    );
                });
            });
            ui.add_space(10.0);
            hairline(ui);
            ui.add_space(10.0);

            if s.editing.is_none() {
                ui.label(RichText::new("从模板开始").size(Txt::Micro.size()).color(t::FAINT));
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.spacing_mut().item_spacing.y = 6.0;
                    template_chip(
                        ui,
                        "代码审查",
                        "# 代码审查\n\n- 先运行测试/构建\n- 检查错误处理、边界和所有权\n- 给出最小修改并再次验证",
                        s,
                    );
                    template_chip(
                        ui,
                        "测试",
                        "# 测试\n\n- 先运行现有测试\n- 覆盖边界和失败路径\n- 修改后重新运行并报告真实结果",
                        s,
                    );
                    template_chip(
                        ui,
                        "文档",
                        "# 文档\n\n- 先阅读项目结构和现有文档\n- 保持术语一致\n- 修改后检查链接与示例",
                        s,
                    );
                });
                ui.add_space(10.0);
            }

            field_label(ui, "名称", true);
            let hint = "例如 review";
            let resp = if s.editing.is_some() {
                ui.add_enabled_ui(false, |ui| input_box(ui, &mut s.name, hint, 1))
                    .inner
            } else {
                input_box(ui, &mut s.name, hint, 1)
            };
            if std::mem::take(&mut s.focus_name) {
                resp.request_focus();
            }
            ui.horizontal(|ui| {
                if s.editing.is_some() {
                    ui.label(
                        RichText::new("目录名创建后不可修改")
                            .size(Txt::Badge.size())
                            .color(t::FAINT),
                    );
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    counter(ui, char_count(&s.name), 48);
                });
            });
            ui.add_space(10.0);

            field_label(ui, "描述", false);
            input_box(ui, &mut s.description, "一句话说明用途，显示在插件卡片上", 1);
            ui.add_space(10.0);

            ui.horizontal(|ui| {
                ui.label(RichText::new("说明 / 指令").size(Txt::Caption.size()).color(t::TEXT).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    counter(ui, char_count(&s.instructions), 16_000);
                });
            });
            ui.add_space(5.0);
            input_box(
                ui,
                &mut s.instructions,
                "写入 SKILL.md 的内容，例如工作流程、检查清单、命令约定",
                6,
            );
            let n = char_count(&s.instructions);
            if n > 8_000 {
                ui.add_space(4.0);
                ui.label(
                    RichText::new("超过 8,000 字符的部分不会注入 Agent（仍会保存）")
                        .size(Txt::Badge.size())
                        .color(t::MUTED),
                );
            }

            ui.add_space(10.0);
            hairline(ui);
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                let label = if s.editing.is_some() {
                    "保存修改"
                } else {
                    "创建 Skill"
                };
                if button(ui, label, 108.0, 34.0, Tone::Primary).clicked() {
                    s.save();
                }
                if button(ui, "取消", 72.0, 34.0, Tone::Ghost).clicked() {
                    s.cancel_form();
                }
            });
        });
}

fn counter(ui: &mut egui::Ui, n: usize, max: usize) {
    let over = n > max;
    ui.label(
        RichText::new(format!("{n} / {max}"))
            .size(Txt::Badge.size())
            .color(if over { t::DEL_TX } else { t::FAINT }),
    );
}

fn field_label(ui: &mut egui::Ui, text: &str, required: bool) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(text)
                .size(Txt::Caption.size())
                .color(t::TEXT)
                .strong(),
        );
        if required {
            ui.label(
                RichText::new("必填")
                    .size(Txt::Badge.size())
                    .color(t::ACCENT),
            );
        }
    });
    ui.add_space(5.0);
}

fn input_box(ui: &mut egui::Ui, text: &mut String, hint: &str, rows: usize) -> egui::Response {
    let multiline = rows > 1;
    let inner = egui::Frame::none()
        .fill(Color32::from_rgb(0xFB, 0xFC, 0xFE))
        .stroke(Stroke::new(1.0_f32, t::BORDER))
        .rounding(Rounding::same(9.0))
        .inner_margin(egui::Margin::symmetric(
            10.0,
            if multiline { 8.0 } else { 7.0 },
        ))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let edit = if multiline {
                egui::TextEdit::multiline(text)
                    .hint_text(hint)
                    .desired_rows(rows)
                    .desired_width(f32::INFINITY)
                    .frame(false)
                    .margin(egui::Margin::symmetric(1.0, 1.0))
                    .font(egui::TextStyle::Monospace)
            } else {
                egui::TextEdit::singleline(text)
                    .hint_text(hint)
                    .desired_width(f32::INFINITY)
                    .frame(false)
                    .margin(egui::Margin::symmetric(1.0, 1.0))
            };
            ui.add(edit)
        });
    if inner.inner.has_focus() {
        ui.painter().rect_stroke(
            inner.response.rect,
            Rounding::same(9.0),
            Stroke::new(1.2_f32, t::ACCENT),
        );
    }
    inner.inner
}

fn template_chip(ui: &mut egui::Ui, label: &str, body: &str, s: &mut SkillsState) {
    let w = text_width(ui, label, 11.0) + 26.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w.max(72.0), 28.0), Sense::click());
    let p = ui.painter_at(rect);
    p.add(Shape::rect_filled(
        rect,
        Rounding::same(8.0),
        if resp.hovered() { t::HOVER } else { t::PANEL },
    ));
    p.add(Shape::rect_stroke(
        rect,
        Rounding::same(8.0),
        Stroke::new(
            1.0_f32,
            if resp.hovered() {
                t::SKY_CHIP_BR
            } else {
                t::BORDER
            },
        ),
    ));
    crate::widgets::text_in_rect(
        &p,
        rect,
        label,
        Txt::Caption.font(),
        t::TEXT2,
        crate::widgets::TextAlign::Center,
    );
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if resp.clicked() {
        s.instructions = body.into();
    }
}

fn preview_card(ui: &mut egui::Ui, s: &SkillsState) {
    egui::Frame::none()
        .fill(t::WHITE)
        .stroke(Stroke::new(1.0_f32, t::BORDER))
        .rounding(Rounding::same(14.0))
        .inner_margin(egui::Margin::symmetric(18.0, 16.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Agent 注入预览")
                        .size(Txt::Section.size())
                        .color(t::TEXT)
                        .strong(),
                );
                chip_text(
                    ui,
                    "预览",
                    8.5,
                    t::GRN_CHIP_BG,
                    t::GRN_CHIP_BR,
                    t::GRN_CHIP_TX,
                );
            });
            ui.add_space(10.0);

            let name = if s.name.trim().is_empty() {
                "review"
            } else {
                s.name.trim()
            };
            let desc = if s.description.trim().is_empty() {
                "一句话说明插件用途。"
            } else {
                s.description.trim()
            };
            let body: String = if s.instructions.trim().is_empty() {
                "# 工作流程\n\n- 先运行测试或构建\n- 检查边界与错误处理\n- 修改后再次验证"
                    .to_string()
            } else {
                s.instructions.trim().chars().take(1200).collect()
            };
            let text = format!("### Skill: {name}\n{desc}\n\n{body}");
            egui::Frame::none()
                .fill(t::CODE_BG)
                .rounding(Rounding::same(9.0))
                .inner_margin(egui::Margin::symmetric(11.0, 9.0))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    egui::ScrollArea::vertical()
                        .id_source("skill-form-preview")
                        .max_height(280.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(text)
                                        .size(Txt::Badge.size())
                                        .monospace()
                                        .color(t::TEXT2),
                                )
                                .selectable(true)
                                .wrap(true),
                            );
                        });
                });
            ui.add_space(6.0);
            // 注入量计数器：当前草稿 / 全部启用项上限，超限变红
            let n = char_count(&s.instructions);
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("{n} / 24000"))
                            .size(Txt::Badge.size())
                            .color(if n > 24_000 { t::DEL_TX } else { t::FAINT }),
                    );
                });
            });
        });
}

fn char_count(text: &str) -> usize {
    text.chars().count()
}
