use eframe::egui::{
    self, Button, Color32, Pos2, Rect, RichText, Rounding, Sense, Shape, Stroke, Vec2,
};

use crate::icons;
use crate::logo;
use crate::model::{Modal, Model, Page, RowEdit, Session, SidebarItem};

use crate::theme as t;
use crate::util::rel_time;

use crate::widgets::Txt;

/// 侧栏页面入口注册表：新增页面只需在此登记并实现对应的 `show_page`。
const NAV_PAGES: &[(Page, icons::Icon, &str)] = &[(Page::Skills, icons::Icon::Grid4, "能力")];

/// 延迟修改会话集合，避免在绘制分组时改变索引。
enum Action {
    Open(String),
    NewTask(String),
    Switch(String),
    ChangeDir(String),
    Edit(SidebarItem, RowEdit),
    Confirm,
    Cancel,
}

const BUTTON: f32 = 20.0;
const GAP: f32 = 2.0;

/// 从右向左分配整块点击区域。标题、编辑框和图标都以同一组边界为准。
fn action_rect(row: Rect, slot: usize) -> Rect {
    let right = row.right() - 1.0 - slot as f32 * (BUTTON + GAP);
    Rect::from_center_size(
        Pos2::new(right - BUTTON / 2.0, row.center().y),
        Vec2::splat(BUTTON),
    )
}

fn row_button(
    ui: &mut egui::Ui,
    id: egui::Id,
    rect: Rect,
    icon: icons::Icon,
    color: Color32,
    hover: Color32,
    tip: &str,
) -> bool {
    let resp = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tip);
    let p = crate::widgets::clip_at(ui, rect);
    if resp.hovered() {
        p.rect_filled(
            rect,
            Rounding::same(6.0),
            if hover == t::DEL_TX {
                t::DEL_BG
            } else {
                t::HOVER
            },
        );
    }
    icons::paint_icon(
        &p,
        icon,
        rect.center(),
        11.0,
        if resp.hovered() { hover } else { color },
    );
    resp.clicked()
}

fn edit_row(
    ui: &mut egui::Ui,
    row: Rect,
    title: &str,
    (target, edit): &mut (SidebarItem, RowEdit),
    actions: &mut Vec<Action>,
) {
    let (kind, delete_tip) = match target {
        SidebarItem::Workspace(_) => (Txt::Label, "删除工作区和其中的会话，保留磁盘文件"),
        SidebarItem::Session(_) => (Txt::Body, "删除会话"),
    };
    let ok = action_rect(row, 1);
    let cancel = action_rect(row, 0);
    let field = Rect::from_min_max(row.min, Pos2::new(ok.left() - 4.0, row.bottom()));
    let deleting = matches!(edit, RowEdit::Delete);
    let id = ui.id().with((&*target, deleting));
    let enter = match edit {
        RowEdit::Rename { draft, focus } => {
            let mut child = ui.child_ui(field, egui::Layout::left_to_right(egui::Align::Center));
            child.set_clip_rect(ui.clip_rect().intersect(field));
            let response = child.add(
                egui::TextEdit::singleline(draft)
                    .id(id.with("input"))
                    .font(kind.font())
                    .frame(false)
                    .margin(Vec2::new(1.0, 2.0))
                    .desired_width((field.width() - 2.0).max(0.0)),
            );
            if std::mem::take(focus) {
                response.request_focus();
            }
            response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
        }
        RowEdit::Delete => {
            crate::widgets::txt_clipped(
                ui.painter(),
                field.left(),
                field.center().y,
                title,
                kind,
                t::MUTED,
                field.width(),
            );
            false // 删除只接受显式点击，防止回车误删。
        }
    };
    let color = if deleting { t::DEL_TX } else { t::ACCENT };
    let yes = row_button(
        ui,
        id.with("ok"),
        ok,
        icons::Icon::Check,
        color,
        color,
        if deleting { delete_tip } else { "保存名称" },
    );
    let no = row_button(
        ui,
        id.with("cancel"),
        cancel,
        icons::Icon::Close,
        t::MUTED,
        t::TEXT2,
        "取消",
    );
    if no {
        actions.push(Action::Cancel);
    } else if yes || enter {
        actions.push(Action::Confirm);
    }
}

fn session_row(
    ui: &mut egui::Ui,
    s: &Session,
    selected: bool,
    edit: Option<&mut (SidebarItem, RowEdit)>,
    actions: &mut Vec<Action>,
) {
    let sense = if edit.is_some() {
        Sense::hover()
    } else {
        Sense::click()
    };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 34.0), sense);
    if selected || resp.hovered() {
        ui.painter().rect_filled(
            rect,
            Rounding::same(10.0),
            if selected { t::SELECTED } else { t::HOVER },
        );
    }
    let mut row = rect;
    row.min.x += 12.0;
    if let Some(edit) = edit {
        edit_row(ui, row, &s.title, edit, actions);
        return;
    }
    let cy = row.center().y;
    let p = crate::widgets::clip_at(ui, row);
    let right = row.right() - 10.0;
    let time_w = crate::widgets::txt_right(
        &p,
        right,
        cy,
        &rel_time(s.created_at),
        Txt::Caption,
        t::FAINT,
    );
    crate::widgets::txt_clipped(
        &p,
        row.left(),
        cy,
        &s.title,
        Txt::Body,
        if selected { t::TEXT } else { t::TEXT2 },
        right - time_w - 6.0 - row.left(),
    );
    if resp.clicked() {
        actions.push(Action::Switch(s.sid.clone()));
    }
    resp.context_menu(|ui| {
        if ui
            .button(RichText::new("重命名会话").color(t::TEXT2))
            .clicked()
        {
            actions.push(Action::Edit(
                SidebarItem::Session(s.sid.clone()),
                RowEdit::Rename {
                    draft: s.title.clone(),
                    focus: true,
                },
            ));
            ui.close_menu();
        }
        if ui
            .button(RichText::new("删除会话").color(t::DEL_TX))
            .clicked()
        {
            actions.push(Action::Edit(
                SidebarItem::Session(s.sid.clone()),
                RowEdit::Delete,
            ));
            ui.close_menu();
        }
    });
}

fn workspace_row(
    ui: &mut egui::Ui,
    name: &str,
    edit: Option<&mut (SidebarItem, RowEdit)>,
    actions: &mut Vec<Action>,
) {
    let (mut row, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 26.0), Sense::hover());
    let id = ui.id().with(("workspace", name));
    let folder = Rect::from_center_size(
        Pos2::new(row.left() + 11.0, row.center().y),
        Vec2::splat(BUTTON),
    );
    let tip = crate::config::project_dir(name)
        .map(|path| path.display().to_string())
        .unwrap_or_else(|| "默认工作区目录".to_owned());
    if row_button(
        ui,
        id.with("open"),
        folder,
        icons::Icon::Folder,
        t::MUTED,
        t::TEXT2,
        &tip,
    ) {
        actions.push(Action::Open(name.to_owned()));
    }
    row.min.x = folder.right() + 3.0;
    if let Some(edit) = edit {
        edit_row(ui, row, name, edit, actions);
        return;
    }
    let is_default = name == crate::model::DEFAULT_WORKSPACE;
    let text_right = action_rect(row, if is_default { 0 } else { 3 }).left() - 4.0;
    crate::widgets::txt_clipped(
        ui.painter(),
        row.left(),
        row.center().y,
        name,
        Txt::Label,
        t::TEXT2,
        text_right - row.left(),
    );
    if row_button(
        ui,
        id.with("new"),
        action_rect(row, 0),
        icons::Icon::Plus,
        t::MUTED,
        t::TEXT,
        "在此工作区新建会话",
    ) {
        actions.push(Action::NewTask(name.to_owned()));
    }
    if is_default {
        return;
    }
    if row_button(
        ui,
        id.with("delete"),
        action_rect(row, 1),
        icons::Icon::Trash,
        t::FAINT,
        t::DEL_TX,
        "删除工作区",
    ) {
        actions.push(Action::Edit(
            SidebarItem::Workspace(name.to_owned()),
            RowEdit::Delete,
        ));
    }
    if row_button(
        ui,
        id.with("dir"),
        action_rect(row, 2),
        icons::Icon::Folder,
        t::FAINT,
        t::TEXT2,
        "更改工作目录",
    ) {
        actions.push(Action::ChangeDir(name.to_owned()));
    }
    if row_button(
        ui,
        id.with("rename"),
        action_rect(row, 3),
        icons::Icon::Pencil,
        t::FAINT,
        t::TEXT2,
        "重命名工作区",
    ) {
        actions.push(Action::Edit(
            SidebarItem::Workspace(name.to_owned()),
            RowEdit::Rename {
                draft: name.to_owned(),
                focus: true,
            },
        ));
    }
}

fn menu_row(ui: &mut egui::Ui, label: &str, icon: crate::icons::Icon, selected: bool) -> bool {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 38.0), Sense::click());
    if selected || resp.hovered() {
        ui.painter().add(Shape::rect_filled(
            rect,
            Rounding::same(10.0),
            if selected { t::SELECTED } else { t::HOVER },
        ));
    }
    let p = crate::widgets::clip_at(ui, rect);
    let cy = rect.center().y;
    crate::icons::paint_icon(
        &p,
        icon,
        Pos2::new(rect.left() + 12.0, cy),
        14.0,
        if selected { t::TEXT } else { t::MUTED },
    );
    crate::widgets::txt(
        &p,
        rect.left() + 28.0,
        cy,
        label,
        crate::widgets::Txt::Section,
        if selected { t::TEXT } else { t::TEXT2 },
    );
    resp.clicked()
}

/// 小图标按钮(工作区头部)：图标以按钮几何中心为锚点，不做垂直微调。
fn icon_button_sized(
    ui: &mut egui::Ui,
    icon: crate::icons::Icon,
    size: Vec2,
    bg: Option<Color32>,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    if let Some(fill) = bg {
        ui.painter()
            .add(Shape::rect_filled(rect, Rounding::same(6.0), fill));
    } else if resp.hovered() {
        ui.painter()
            .add(Shape::rect_filled(rect, Rounding::same(6.0), t::HOVER));
    }
    crate::icons::paint_icon(
        &crate::widgets::clip_at(ui, rect),
        icon,
        rect.center(),
        13.0,
        t::MUTED,
    );
    resp.clicked()
}

fn icon_button(ui: &mut egui::Ui, icon: crate::icons::Icon) -> bool {
    icon_button_sized(ui, icon, Vec2::splat(22.0), None)
}

fn rows(ui: &mut egui::Ui, model: &mut Model, actions: &mut Vec<Action>) {
    let groups = model.groups();
    if groups.is_empty() {
        ui.add_space(10.0);
        let label = if model.sessions.is_empty() {
            "暂无会话"
        } else {
            "没有匹配的会话"
        };
        ui.label(RichText::new(label).size(Txt::Label.size()).color(t::FAINT));
    }
    for (workspace, indexes) in groups {
        ui.add_space(4.0);
        let edit = model.sidebar_edit.as_mut().filter(
            |(target, _)| matches!(target, SidebarItem::Workspace(name) if name == &workspace),
        );
        workspace_row(ui, &workspace, edit, actions);
        for index in indexes {
            let s = &model.sessions[index];
            let edit = model
                .sidebar_edit
                .as_mut()
                .filter(|(target, _)| matches!(target, SidebarItem::Session(sid) if sid == &s.sid));
            session_row(ui, s, s.sid == model.active_sid, edit, actions);
        }
    }
}

fn confirm(model: &mut Model) {
    let Some((target, edit)) = model.sidebar_edit.take() else {
        return;
    };
    match edit {
        RowEdit::Rename { draft, .. } => match &target {
            SidebarItem::Session(sid) => model.set_session_title(sid, &draft),
            SidebarItem::Workspace(name) => {
                if let Err(err) = model.rename_workspace(name, &draft) {
                    super::toast::error(err);
                    model.sidebar_edit = Some((target, RowEdit::Rename { draft, focus: true }));
                }
            }
        },
        RowEdit::Delete => {
            if model.is_busy() {
                super::toast::info("任务正在运行，请结束后再删除");
                return;
            }
            match target {
                SidebarItem::Workspace(name) => model.delete_workspace(&name),
                SidebarItem::Session(sid) => model.delete_session(&sid),
            }
        }
    }
}

const USER_H: f32 = 64.0;

fn account_row(ui: &mut egui::Ui, model: &Model) -> bool {
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), USER_H), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let p = crate::widgets::clip_at(ui, rect);
    let cy = rect.center().y;
    if resp.hovered() {
        p.rect_filled(
            rect.shrink2(Vec2::new(0.0, 4.0)),
            Rounding::same(10.0),
            t::HOVER,
        );
    }
    p.hline(
        rect.x_range(),
        rect.top() + 0.5,
        Stroke::new(1.0_f32, t::BORDER),
    );
    let start = rect.left() + 6.0;
    let gear = Pos2::new(rect.right() - 12.0, cy);
    let tx = start + 38.0;
    let text_w = gear.x - 16.0 - tx;
    let connected = model.settings.key_configured;
    let host = model.settings.gateway_host();
    let name = if connected {
        if host.is_empty() {
            "已连接模型服务".to_string()
        } else {
            host
        }
    } else {
        "未连接模型服务".to_string()
    };
    let sub = if connected {
        if model.settings.syncing_models {
            "正在同步模型…"
        } else {
            "已配置 API Key"
        }
    } else {
        "请在设置中配置API 地址和密钥"
    };

    let ax = start + 15.0;
    p.add(Shape::circle_filled(
        Pos2::new(ax, cy),
        15.0,
        if connected { t::ACCENT } else { t::SELECTED },
    ));
    icons::user(
        &p,
        Pos2::new(ax, cy),
        15.0,
        if connected { Color32::WHITE } else { t::MUTED },
    );
    // 连接状态点：仅在线时显示，白描边压住头像边缘
    if connected {
        let dot = Pos2::new(ax + 10.5, cy + 10.5);
        p.add(Shape::circle_filled(dot, 4.8, t::PANEL));
        p.add(Shape::circle_filled(dot, 3.1, t::GRN));
    }

    crate::widgets::txt_clipped(&p, tx, cy - 9.0, &name, Txt::Section, t::TEXT, text_w);
    crate::widgets::txt_clipped(&p, tx, cy + 10.0, sub, Txt::Caption, t::FAINT, text_w);
    icons::gear(
        &p,
        gear,
        14.0,
        if resp.hovered() { t::TEXT2 } else { t::MUTED },
    );
    let resp = if resp.hover_pos().is_some_and(|pos| pos.x >= gear.x - 15.0) {
        resp.on_hover_text("设置")
    } else if p
        .layout_no_wrap(name.clone(), Txt::Section.font(), t::TEXT)
        .size()
        .x
        > text_w
    {
        resp.on_hover_text(name)
    } else {
        resp
    };
    resp.clicked()
}

fn header(ui: &mut egui::Ui, model: &mut Model) {
    // 品牌行:手动绘制,logo / 名称 / 徽标全部垂直居中
    let (brand_rect, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.0), Sense::hover());
    {
        let p = crate::widgets::clip_at(ui, brand_rect);
        let cy = brand_rect.center().y;
        logo::paint_tile(
            &p,
            egui::Rect::from_min_size(Pos2::new(brand_rect.left(), cy - 13.0), Vec2::splat(26.0)),
        );
        let name = p.layout_no_wrap("01 编码".into(), t::bold(15.5), t::TEXT);
        let tx = brand_rect.left() + 34.0;
        let ty = cy - name.size().y * 0.5;
        p.galley(Pos2::new(tx, ty), name.clone(), t::TEXT);
        // Code 徽标(整体下移 1px,与文字视觉对齐)
        let bg = p.layout_no_wrap("Code".into(), Txt::Badge.font(), Color32::WHITE);
        let bw = bg.size().x + 10.0;
        let bh = 16.0;
        let bx = tx + name.size().x + 8.0;
        let brect =
            egui::Rect::from_min_size(Pos2::new(bx, cy - bh * 0.5 + 1.0), Vec2::new(bw, bh));
        p.add(Shape::rect_filled(
            brect,
            Rounding::same(3.5),
            Color32::from_rgb(0x2B, 0x24, 0x18),
        ));
        p.galley(
            Pos2::new(bx + 5.0, cy - bg.size().y * 0.5 + 1.0),
            bg,
            Color32::WHITE,
        );
    }
    ui.add_space(10.0);

    // 新会话
    let w = ui.available_width();
    if ui
        .add_sized(
            [w, 42.0],
            Button::new(
                RichText::new("＋  新会话")
                    .size(Txt::Section.size())
                    .color(t::TEXT),
            )
            .fill(Color32::from_rgb(0xFD, 0xFB, 0xF7))
            .stroke(Stroke::new(1.0_f32, t::BORDER))
            .rounding(Rounding::same(11.0)),
        )
        .clicked()
    {
        model.new_task();
    }
    ui.add_space(8.0);

    for &(page, icon, label) in NAV_PAGES {
        if menu_row(ui, label, icon, model.page == page) {
            model.model_picker_open = false;
            model.modal = None;
            model.settings.clear_status();
            match page {
                Page::Skills => {
                    model.page = Page::Skills;
                    model.skills.show_market();
                }
                Page::Chat => model.page = Page::Chat,
            }
        }
    }
    if menu_row(ui, "设置", icons::Icon::Gear, false) {
        model.settings.clear_status();
        model.modal = Some(Modal::Settings);
    }
    ui.add_space(6.0);

    // 工作区头部：标题与两个图标按钮共用同一条中线。
    // 标题原来用 `ui.label`（egui 行盒排版），和右侧 22px 图标按钮的
    // 中心不同源，所以标题总是显得偏高；这里改成先定一行固定高度，
    // 标题自绘在该行中线，按钮也在这条线上。
    const HEAD_H: f32 = 26.0;
    let (head, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), HEAD_H), Sense::hover());
    crate::widgets::txt_in(
        &crate::widgets::clip_at(ui, head),
        Rect::from_min_max(
            Pos2::new(head.left() + 2.0, head.top()),
            Pos2::new(head.right() - 56.0, head.bottom()),
        ),
        "工作区",
        crate::widgets::Txt::Caption,
        t::FAINT,
        crate::widgets::TextAlign::Left,
    );
    let mut child = ui.child_ui(
        Rect::from_min_max(
            Pos2::new(head.right() - 52.0, head.center().y - 11.0),
            Pos2::new(head.right(), head.center().y + 11.0),
        ),
        egui::Layout::right_to_left(egui::Align::Center),
    );
    if icon_button(&mut child, icons::Icon::Search) {
        model.show_search = !model.show_search;
        if !model.show_search {
            model.search.clear();
        }
    }
    if icon_button(&mut child, icons::Icon::Plus) {
        model.workspace_editor = !model.workspace_editor;
        model.workspace_input.clear();
        model.workspace_dir_draft = None;
        model.workspace_focus = model.workspace_editor;
    }

    if model.workspace_editor {
        ui.add_space(3.0);
        let mut create = false;
        let mut cancel = false;
        let mut pick = false;
        const ROW_H: f32 = 26.0;
        // 整行自绘 + 固定布局：输入框、文件夹按钮、创建/取消按钮全部共用
        // 同一条中线（行几何中心），不再靠「TextEdit 顶部画字再下移」的
        // 经验偏移。文件夹按钮是 26px 的方形块，图标在块内上下居中。
        egui::Frame::none()
            .fill(t::WHITE)
            .stroke(Stroke::new(1.0_f32, t::BORDER))
            .rounding(Rounding::same(9.0))
            .inner_margin(egui::Margin::symmetric(9.0, 3.0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let w = ui.available_width();
                let (row, _) = ui.allocate_exact_size(Vec2::new(w, ROW_H), Sense::hover());
                // 左→右：文件夹按钮 / 输入框 / 创建 / 取消；取消贴右边缘
                let cancel_r = Rect::from_min_size(
                    Pos2::new(row.right() - 42.0, row.top()),
                    Vec2::new(42.0, ROW_H),
                );
                let create_r = Rect::from_min_size(
                    Pos2::new(cancel_r.left() - 46.0, row.top()),
                    Vec2::new(42.0, ROW_H),
                );
                let folder_r = Rect::from_min_size(row.min, Vec2::new(ROW_H, ROW_H));
                // 输入框占满中间剩余空间（比原来略宽）
                let input_r = Rect::from_min_max(
                    Pos2::new(folder_r.right() + 4.0, row.top()),
                    Pos2::new(create_r.left() - 4.0, row.bottom()),
                );

                // 文件夹按钮：默认无底色，悬停/按下才出现底色（与工作区行一致）；
                // 图标以块几何中心为锚点，paint_icon 按墨迹包围盒居中，无需手工偏移。
                let fresp = ui.interact(folder_r, ui.id().with("workspace-folder"), Sense::click());
                let fdown = fresp.is_pointer_button_down_on();
                if fresp.hovered() || fdown {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                let fp = crate::widgets::clip_at(ui, folder_r);
                if fresp.hovered() || fdown {
                    fp.add(Shape::rect_filled(
                        folder_r,
                        Rounding::same(6.0),
                        if fdown { t::SELECTED } else { t::HOVER },
                    ));
                }
                icons::paint_icon(
                    &fp,
                    icons::Icon::Folder,
                    folder_r.center(),
                    13.0,
                    if fresp.hovered() || fdown {
                        t::TEXT2
                    } else {
                        t::MUTED
                    },
                );
                if fresp.clicked() {
                    pick = true;
                }

                // 输入框：TextEdit 在 `Align::Center` 子 UI 里由 egui 把整块控件
                // 在行高内居中；外层再给 1px 垂直内边距让单行编辑框的响应盒
                // 与 26px 行高对齐，文字自然落在行中线上（不再需要手工 TEXT_DY）。
                let input_inner = Rect::from_min_max(
                    Pos2::new(input_r.left(), input_r.top() + 1.0),
                    Pos2::new(input_r.right(), input_r.bottom() - 1.0),
                );
                let mut field = ui.child_ui(
                    input_inner,
                    egui::Layout::left_to_right(egui::Align::Center),
                );
                let resp = field
                    .add(
                        egui::TextEdit::singleline(&mut model.workspace_input)
                            .hint_text("项目/工作区名称")
                            .frame(false)
                            .margin(Vec2::new(0.0, 0.0))
                            .desired_width(input_r.width()),
                    )
                    .on_hover_text("输入项目名后选择文件夹");

                // 创建按钮：自绘圆角块，文字用统一光学中线居中
                let crp = ui.interact(create_r, ui.id().with("workspace-create"), Sense::click());
                if crp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                let cpainter = crate::widgets::clip_at(ui, create_r);
                cpainter.add(Shape::rect_filled(
                    create_r,
                    Rounding::same(7.0),
                    if crp.hovered() {
                        t::ACCENT_DEEP
                    } else {
                        t::ACCENT
                    },
                ));
                let cw = cpainter
                    .layout_no_wrap("创建".into(), Txt::Caption.font(), Color32::WHITE)
                    .size()
                    .x;
                crate::widgets::draw_text_centered_y(
                    &cpainter,
                    create_r.center().x - cw * 0.5,
                    create_r.center().y,
                    "创建",
                    Txt::Caption.font(),
                    Color32::WHITE,
                );
                if crp.clicked() {
                    create = true;
                }

                // 取消按钮：白底 + 细边，文字同样走统一中线
                let xrp = ui.interact(cancel_r, ui.id().with("workspace-cancel"), Sense::click());
                if xrp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                let xp = crate::widgets::clip_at(ui, cancel_r);
                crate::widgets::filled_stroke_rect(
                    &xp,
                    cancel_r,
                    7.0,
                    if xrp.hovered() { t::HOVER } else { t::WHITE },
                    1.0,
                    t::BORDER,
                );
                let xw = xp
                    .layout_no_wrap("取消".into(), Txt::Caption.font(), t::TEXT2)
                    .size()
                    .x;
                crate::widgets::draw_text_centered_y(
                    &xp,
                    cancel_r.center().x - xw * 0.5,
                    cancel_r.center().y,
                    "取消",
                    Txt::Caption.font(),
                    t::TEXT2,
                );
                if xrp.clicked() {
                    cancel = true;
                }

                if std::mem::take(&mut model.workspace_focus) {
                    resp.request_focus();
                }
                if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    create = true;
                }
            });
        // 已选目录时补一行真实路径；未选时不再写引导语，
        // 文件夹图标本身就是入口，多一句提示只会把这一行撑高
        if let Some(d) = &model.workspace_dir_draft {
            ui.add_space(2.0);
            let path = d.display().to_string();
            let label = crate::widgets::ellipsize_tail(
                ui.painter(),
                &path,
                &Txt::Micro.font(),
                ui.available_width(),
            );
            ui.label(RichText::new(label).size(Txt::Micro.size()).color(t::MUTED))
                .on_hover_text(path);
        }
        if pick {
            if let Some(dir) = rfd::FileDialog::new()
                .set_title("选择工作目录")
                .pick_folder()
            {
                if model.workspace_input.trim().is_empty() {
                    model.workspace_input = dir
                        .file_name()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_default();
                }
                model.workspace_dir_draft = Some(dir);
            }
        }
        if create {
            // 未选目录就直接创建 → 先补选，一次点击不用来回点两次
            if model.workspace_dir_draft.is_none() {
                if let Some(dir) = rfd::FileDialog::new()
                    .set_title("选择工作目录")
                    .pick_folder()
                {
                    model.workspace_dir_draft = Some(dir);
                }
            }
            if let Some(dir) = model.workspace_dir_draft.clone() {
                let name = if model.workspace_input.trim().is_empty() {
                    dir.file_name()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_else(|| "新工作区".into())
                } else {
                    model.workspace_input.clone()
                };
                model.create_workspace(&name, &dir);
                model.workspace_dir_draft = None;
            } else {
                model.settings.status = "请先选择工作目录".into();
            }
        }
        if cancel {
            model.workspace_editor = false;
            model.workspace_input.clear();
            model.workspace_dir_draft = None;
            model.workspace_focus = false;
        }
        ui.add_space(4.0);
    }

    if model.show_search {
        egui::Frame::none()
            .fill(t::WHITE)
            .stroke(Stroke::new(1.0_f32, t::BORDER))
            .rounding(Rounding::same(9.0))
            .inner_margin(egui::Margin::symmetric(9.0, 5.0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(
                    egui::TextEdit::singleline(&mut model.search)
                        .hint_text("搜索会话")
                        .frame(false)
                        .desired_width(f32::INFINITY),
                );
            });
        ui.add_space(2.0);
    }
}

pub fn show(ctx: &egui::Context, model: &mut Model) {
    let mut actions = Vec::new();
    if model.modal.is_none() && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        model.sidebar_edit = None;
    }
    egui::SidePanel::left("left")
        .exact_width(248.0)
        .resizable(false)
        .frame(
            egui::Frame::none()
                .fill(t::PANEL)
                .stroke(Stroke::new(1.0_f32, t::BORDER))
                .inner_margin(egui::Margin {
                    left: 14.0,
                    right: 14.0,
                    top: 14.0,
                    bottom: 6.0,
                }),
        )
        .show(ctx, |ui| {
            // 先由 egui 在面板内部划出底栏。滚动区只拿剩余空间，不再反算间距或下推底栏。
            egui::TopBottomPanel::bottom("sidebar-account")
                .frame(egui::Frame::none())
                .show_separator_line(false)
                .exact_height(USER_H)
                .show_inside(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;

                    if account_row(ui, model) {
                        model.settings.clear_status();
                        model.modal = Some(Modal::Settings);
                    }
                });
            // 矮窗口下将导航与列表一起滚动，给新建工作区、路径和搜索框留出展开空间。
            let compact = ui.available_height() < 410.0;
            if !compact {
                header(ui, model);
            }
            egui::ScrollArea::vertical()
                .id_source(("sidebar-list", compact))
                .min_scrolled_height(0.0)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if compact {
                        header(ui, model);
                    }
                    rows(ui, model, &mut actions);
                });
        });
    for action in actions {
        match action {
            Action::Open(name) => {
                // 默认工作区没有目录映射，打开的就是默认工作目录（workspace/），
                // 之前误用了 agent::workspace()，会带上别的会话残留的 active 目录。
                let dir = crate::config::project_dir(&name)
                    .or_else(|| {
                        (name == crate::model::DEFAULT_WORKSPACE)
                            .then(crate::agent::default_workspace)
                    })
                    .unwrap_or_else(crate::agent::workspace);
                let _ = std::fs::create_dir_all(&dir);
                if let Err(e) = open::that(&dir) {
                    model.settings.status = format!("打开目录失败：{e}");
                }
            }
            Action::NewTask(name) => {
                model.new_task_in(&name);
                model.settings.clear_status();
            }
            Action::ChangeDir(name) => {
                if let Some(dir) = rfd::FileDialog::new()
                    .set_title("选择工作目录")
                    .pick_folder()
                {
                    model.set_workspace_dir(&name, &dir);
                    model.settings.status = format!("已将「{name}」指向 {}", dir.display());
                }
            }

            Action::Switch(sid) => model.switch_session(&sid),
            Action::Edit(target, edit) => model.sidebar_edit = Some((target, edit)),
            Action::Confirm => confirm(model),
            Action::Cancel => model.sidebar_edit = None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_row_buttons_click_only_the_intended_action() {
        for workspace in [false, true] {
            for deleting in [false, true] {
                for slot in 0..=1 {
                    let ctx = egui::Context::default();
                    let name = "文件夹和会话的长标题".repeat(40);
                    let target = if workspace {
                        SidebarItem::Workspace(name.clone())
                    } else {
                        SidebarItem::Session(name.clone())
                    };
                    let edit = if deleting {
                        RowEdit::Delete
                    } else {
                        RowEdit::Rename {
                            draft: name.clone(),
                            focus: true,
                        }
                    };
                    let mut state = (target, edit);
                    let mut actions = Vec::new();
                    let row = Rect::from_min_size(Pos2::new(14., 24.), Vec2::new(175., 28.));
                    let pos = action_rect(row, slot).center();
                    assert!(row.contains_rect(action_rect(row, slot)));
                    assert!(!action_rect(row, 0).intersects(action_rect(row, 1)));
                    assert_eq!(action_rect(row, 0).right(), row.right() - 1.);
                    for pressed in [None, Some(true), Some(false)] {
                        let mut input = egui::RawInput::default();
                        input.events.push(egui::Event::PointerMoved(pos));
                        if let Some(pressed) = pressed {
                            input.events.push(egui::Event::PointerButton {
                                pos,
                                button: egui::PointerButton::Primary,
                                pressed,
                                modifiers: egui::Modifiers::default(),
                            });
                        }
                        let _ = ctx.run(input, |ctx| {
                            egui::CentralPanel::default().show(ctx, |ui| {
                                edit_row(ui, row, &name, &mut state, &mut actions);
                            });
                        });
                    }
                    assert!(matches!(
                        (slot, actions.as_slice()),
                        (0, [Action::Cancel]) | (1, [Action::Confirm])
                    ));
                }
            }
        }
    }
}
