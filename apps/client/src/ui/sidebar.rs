use eframe::egui::{
    self, Button, Color32, Pos2, Rect, RichText, Rounding, Sense, Shape, Stroke, Vec2,
};

use crate::icons;
use crate::logo;
use crate::model::{Modal, Model, Page, Session};

use crate::theme as t;
use crate::util::rel_time;

use crate::widgets::Txt;

/// 侧栏页面入口注册表：新增页面只需在此登记并实现对应的 `show_page`。
const NAV_PAGES: &[(Page, icons::Icon, &str)] = &[(Page::Skills, icons::Icon::Grid4, "能力")];

/// 会话行:状态点 + 标题(裁切) + 相对时间
#[allow(clippy::too_many_arguments)]
fn session_row(
    ui: &mut egui::Ui,
    s: &Session,
    selected: bool,
    clicks: &mut Vec<String>,
    deletes: &mut Vec<String>,
    renames: &mut Vec<String>,
    rename: &mut Option<(String, String, bool)>,
    commits: &mut Vec<(String, String)>,
) {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 34.0), Sense::click());
    let bg = if selected {
        t::SELECTED
    } else if resp.hovered() {
        t::HOVER
    } else {
        Color32::TRANSPARENT
    };
    if bg != Color32::TRANSPARENT {
        ui.painter()
            .add(Shape::rect_filled(rect, Rounding::same(10.0), bg));
    }
    // 重命名态：整行就地变输入框，Enter 提交、Esc 放弃
    if let Some((sid, draft, focus)) = rename.as_mut() {
        if sid == &s.sid {
            let field = egui::Rect::from_min_max(
                Pos2::new(rect.left() + 8.0, rect.top() + 3.0),
                Pos2::new(rect.right() - 8.0, rect.bottom() - 3.0),
            );
            // 右侧留 26px 给「保存」勾：输入框不再占满整行
            let ok_r = Rect::from_center_size(
                Pos2::new(field.right() - 11.0, field.center().y),
                Vec2::splat(20.0),
            );
            let text_rect = Rect::from_min_max(
                field.min + Vec2::new(2.0, 2.0),
                Pos2::new(ok_r.left() - 4.0, field.max.y - 2.0),
            );
            let mut child =
                ui.child_ui(text_rect, egui::Layout::left_to_right(egui::Align::Center));
            let resp = child.add(
                egui::TextEdit::singleline(draft)
                    .frame(false)
                    .margin(Vec2::new(2.0, 3.0))
                    .desired_width(text_rect.width())
                    .font(Txt::Body.font()),
            );
            if std::mem::take(focus) {
                resp.request_focus();
            }
            // 保存（勾）：点它等同 Enter
            let oresp = ui.interact(ok_r, ui.id().with(("rename-ok", &s.sid)), Sense::click());
            if oresp.hovered() {
                ui.painter()
                    .add(Shape::rect_filled(ok_r, Rounding::same(6.0), t::HOVER));
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            icons::check(
                &crate::widgets::clip_at(ui, ok_r),
                ok_r.center(),
                9.0,
                if oresp.hovered() { t::ACCENT } else { t::MUTED },
            );
            let enter = (resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                || oresp.clicked();
            let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
            if enter {
                commits.push((s.sid.clone(), draft.clone()));
            } else if esc {
                commits.push((String::new(), String::new()));
            }
            return;
        }
    }

    // 选中只靠底色区分：左侧竖杠和状态圆点都已去掉，
    // 列表更安静，也少两处容易错位的元素。
    let cy = rect.center().y;
    // 标题区域裁切到时间标签之前,避免长标题压住时间
    let title_clip = egui::Rect::from_min_max(
        Pos2::new(rect.left() + 12.0, rect.top()),
        Pos2::new(rect.right() - 56.0, rect.bottom()),
    );
    let p_title = crate::widgets::clip_at(ui, title_clip);
    // 长标题字符级截断补「…」，不再让裁剪矩形硬切掉半个字
    let shown = super::model_picker::ellipsize_if_needed(
        &p_title,
        &s.title,
        &Txt::Body.font(),
        title_clip.width() - 2.0,
    );
    crate::widgets::txt(
        &p_title,
        rect.left() + 12.0,
        cy,
        &shown,
        crate::widgets::Txt::Body,
        if selected { t::TEXT } else { t::TEXT2 },
    );
    let p_time = crate::widgets::clip_at(ui, rect);
    // 右对齐：先测宽再按左端绘制，才能用同一套光学补偿
    let time = rel_time(s.created_at);
    let tw = p_time
        .layout_no_wrap(time.clone(), Txt::Caption.font(), t::FAINT)
        .size()
        .x;
    crate::widgets::txt(
        &p_time,
        rect.right() - 10.0 - tw,
        cy,
        &time,
        crate::widgets::Txt::Caption,
        t::FAINT,
    );
    if resp.clicked() {
        clicks.push(s.sid.clone());
    }
    resp.context_menu(|ui| {
        if ui
            .button(RichText::new("重命名会话").color(t::TEXT2))
            .clicked()
        {
            renames.push(s.sid.clone());
            ui.close_menu();
        }
        if ui
            .button(RichText::new("删除会话").color(t::DEL_TX))
            .clicked()
        {
            deletes.push(s.sid.clone());
            ui.close_menu();
        }
    });
}

/// 工作区行上的操作：全部延迟到列表绘制结束后再执行，
/// 免得在遍历会话时同时可变借用 `model`。
enum WsAct {
    Open(String),
    NewTask(String),
    RenameSession(String),
    Rename(String),
    CommitRename,
    CancelRename,
    ChangeDir(String),
    Delete(String),
    ConfirmDelete,
    CancelDelete,
}

const WS_ROW_H: f32 = 26.0;
const WS_BTN: f32 = 20.0;

/// 工作区标题行：左侧文件夹按钮点击即打开目录，右侧三个小按钮
/// 分别对应重命名 / 改目录 / 删除（默认工作区不显示）。
/// 重命名与删除确认都就地展开，不弹二级窗口。
fn workspace_row(
    ui: &mut egui::Ui,
    name: &str,
    dir: Option<&std::path::Path>,
    is_default: bool,
    rename: &mut Option<(String, String, bool)>,
    confirm: &mut Option<String>,
    acts: &mut Vec<WsAct>,
) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, WS_ROW_H), Sense::hover());
    let p = crate::widgets::clip_at(ui, rect);
    let cy = rect.center().y;

    // 文件夹按钮：整块 20×20 都可点，悬停给底色，指针变手型
    let fbtn = Rect::from_center_size(Pos2::new(rect.left() + 11.0, cy), Vec2::splat(WS_BTN));
    let f_id = ui.id().with(("ws-open", name));
    let fresp = ui.interact(fbtn, f_id, Sense::click());
    if fresp.hovered() {
        p.rect_filled(fbtn, Rounding::same(6.0), t::HOVER);
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let fcolor = if fresp.hovered() { t::TEXT2 } else { t::MUTED };
    // 图标自身已保证「锚点 = 墨迹重心」，这里直接给几何中心，不做任何手工微调
    icons::folder(&p, fbtn.center(), 12.0, fcolor);
    // 悬停显示真实路径：一眼能确认这个工作区指向哪个文件夹
    let fresp = fresp.on_hover_text(match dir {
        Some(d) => d.display().to_string(),
        None => "默认工作区目录".to_string(),
    });
    if fresp.clicked() {
        acts.push(WsAct::Open(name.to_string()));
    }

    // 重命名：整行变成输入框 + 对勾/叉，Enter 提交、Esc 取消
    if let Some((old, draft, focus)) = rename.as_mut() {
        if old == name {
            // 右侧让出两个按钮的位置（对勾 + 叉），输入框到按钮左侧为止；
            // 之前直接减 44 又按 right_bottom 算，输入框会把按钮区域盖住。
            let field = Rect::from_min_max(
                Pos2::new(rect.left() + 24.0, rect.top() + 2.0),
                Pos2::new(rect.right() - 52.0, rect.bottom() - 2.0),
            );
            let mut child = ui.child_ui(field, egui::Layout::left_to_right(egui::Align::Center));
            let resp = child.add(
                egui::TextEdit::singleline(draft)
                    .frame(false)
                    .margin(Vec2::new(2.0, 4.0))
                    .desired_width(field.width() - 4.0)
                    .font(Txt::Label.font()),
            );
            if std::mem::take(focus) {
                resp.request_focus();
            }
            let mut commit = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                acts.push(WsAct::CancelRename);
            }
            let ok =
                Rect::from_center_size(Pos2::new(rect.right() - 26.0, cy), Vec2::splat(WS_BTN));
            let ok_resp = ui.interact(ok, ui.id().with(("ws-ok", name)), Sense::click());
            let ok_bg = if ok_resp.hovered() {
                t::SELECTED
            } else {
                Color32::TRANSPARENT
            };
            p.rect_filled(ok, Rounding::same(6.0), ok_bg);
            icons::check(&p, ok.center(), 11.0, t::ACCENT);
            if ok_resp.clicked() {
                commit = true;
            }
            let no = Rect::from_center_size(Pos2::new(rect.right() - 8.0, cy), Vec2::splat(WS_BTN));
            let no_resp = ui.interact(no, ui.id().with(("ws-no", name)), Sense::click());
            if no_resp.hovered() {
                p.rect_filled(no, Rounding::same(6.0), t::HOVER);
            }
            icons::close(&p, no.center(), 9.0, t::MUTED);
            if no_resp.clicked() {
                acts.push(WsAct::CancelRename);
            }
            if commit {
                acts.push(WsAct::CommitRename);
            }
            return;
        }
    }

    // 删除确认：名字变灰，右侧换成「删除 / 取消」两个小按钮
    let confirming = confirm.as_deref() == Some(name);
    let btn_count = if is_default { 0 } else { 3 };
    let text_right = rect.right()
        - if confirming {
            96.0
        } else {
            btn_count as f32 * 22.0 + 4.0
        };
    let clip = Rect::from_min_max(
        Pos2::new(rect.left() + 24.0, rect.top()),
        Pos2::new(text_right, rect.bottom()),
    );
    crate::widgets::txt(
        &crate::widgets::clip_at(ui, clip),
        rect.left() + 24.0,
        cy,
        name,
        crate::widgets::Txt::Label,
        if confirming { t::MUTED } else { t::TEXT2 },
    );

    if confirming {
        let del = Rect::from_min_size(
            Pos2::new(rect.right() - 110.0, cy - 11.0),
            Vec2::new(44.0, 22.0),
        );
        let dresp = ui.interact(del, ui.id().with(("ws-del-yes", name)), Sense::click());
        p.rect_filled(del, Rounding::same(6.0), t::DEL_BG);
        let dw = p
            .layout_no_wrap("删除".into(), Txt::Micro.font(), t::DEL_TX)
            .size()
            .x;
        crate::widgets::txt(
            &p,
            del.center().x - dw * 0.5,
            del.center().y,
            "删除",
            crate::widgets::Txt::Micro,
            t::DEL_TX,
        );
        if dresp.clicked() {
            acts.push(WsAct::ConfirmDelete);
        }
        let no = Rect::from_min_size(
            Pos2::new(rect.right() - 64.0, cy - 11.0),
            Vec2::new(38.0, 22.0),
        );
        let nresp = ui.interact(no, ui.id().with(("ws-del-no", name)), Sense::click());
        p.rect_filled(
            no,
            Rounding::same(6.0),
            if nresp.hovered() {
                t::HOVER
            } else {
                Color32::WHITE
            },
        );
        let nw = p
            .layout_no_wrap("取消".into(), Txt::Micro.font(), t::TEXT2)
            .size()
            .x;
        crate::widgets::txt(
            &p,
            no.center().x - nw * 0.5,
            no.center().y,
            "取消",
            crate::widgets::Txt::Micro,
            t::TEXT2,
        );
        if nresp.clicked() {
            acts.push(WsAct::CancelDelete);
        }
        return;
    }

    // 最右侧的 ＋：在该工作区下新建会话（默认工作区也有）
    {
        let pr = Rect::from_center_size(Pos2::new(rect.right() - 11.0, cy), Vec2::splat(WS_BTN));
        let presp = ui.interact(pr, ui.id().with(("ws-new", name)), Sense::click());
        if presp.hovered() {
            p.rect_filled(pr, Rounding::same(6.0), t::HOVER);
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        icons::plus(
            &p,
            pr.center(),
            11.0,
            if presp.hovered() { t::TEXT } else { t::MUTED },
        );
        let presp = presp.on_hover_text("在此工作区新建会话");
        if presp.clicked() {
            acts.push(WsAct::NewTask(name.to_string()));
        }
    }

    if is_default {
        return;
    }
    // 右侧三个小按钮：重命名 / 改目录 / 删除，悬停才点亮
    for (i, (icon, id, tip)) in [
        (icons::Icon::Pencil, "ws-rename", "重命名工作区"),
        (icons::Icon::Folder, "ws-dir", "更改工作目录"),
        (icons::Icon::Trash, "ws-delete", "删除工作区"),
    ]
    .into_iter()
    .enumerate()
    {
        let cx = rect.right() - 33.0 - (btn_count - 1 - i) as f32 * 22.0;
        let br = Rect::from_center_size(Pos2::new(cx, cy), Vec2::splat(WS_BTN));
        let resp = ui.interact(br, ui.id().with((id, name)), Sense::click());
        if resp.hovered() {
            p.rect_filled(br, Rounding::same(6.0), t::HOVER);
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let color = if resp.hovered() {
            if id == "ws-delete" {
                t::DEL_TX
            } else {
                t::TEXT2
            }
        } else {
            t::FAINT
        };
        crate::icons::paint_icon(&p, icon, br.center(), 11.5, color);
        let resp = resp.on_hover_text(tip);
        if resp.clicked() {
            acts.push(match id {
                "ws-rename" => WsAct::Rename(name.to_string()),
                "ws-dir" => WsAct::ChangeDir(name.to_string()),
                _ => WsAct::Delete(name.to_string()),
            });
        }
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

pub fn show(ctx: &egui::Context, model: &mut Model) {
    let mut clicks: Vec<String> = Vec::new();
    let mut deletes: Vec<String> = Vec::new();
    let mut open_account = false;
    // 就地编辑状态先取出，避免遍历会话时再可变借用 model
    let mut ws_rename = model.ws_rename.take();
    let mut ws_delete = model.ws_delete.take();
    let mut ws_acts: Vec<WsAct> = Vec::new();
    let mut session_renames: Vec<String> = Vec::new();
    let mut session_rename = model.rename_session.take();
    let mut session_commits: Vec<(String, String)> = Vec::new();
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
                    bottom: 0.0,
                }),
        )
        .show(ctx, |ui| {
            // 品牌行:手动绘制,logo / 名称 / 徽标全部垂直居中
            let (brand_rect, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.0), Sense::hover());
            {
                let p = crate::widgets::clip_at(ui, brand_rect);
                let cy = brand_rect.center().y;
                logo::paint_tile(
                    &p,
                    egui::Rect::from_min_size(
                        Pos2::new(brand_rect.left(), cy - 13.0),
                        Vec2::splat(26.0),
                    ),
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
                let brect = egui::Rect::from_min_size(
                    Pos2::new(bx, cy - bh * 0.5 + 1.0),
                    Vec2::new(bw, bh),
                );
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
            let (head, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), HEAD_H), Sense::hover());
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
                        let fresp =
                            ui.interact(folder_r, ui.id().with("workspace-folder"), Sense::click());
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
                        let crp =
                            ui.interact(create_r, ui.id().with("workspace-create"), Sense::click());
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
                        let xrp =
                            ui.interact(cancel_r, ui.id().with("workspace-cancel"), Sense::click());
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
                    ui.label(
                        RichText::new(d.display().to_string())
                            .size(Txt::Micro.size())
                            .color(t::MUTED),
                    );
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
                let w = ui.available_width();
                egui::Frame::none()
                    .fill(t::WHITE)
                    .stroke(Stroke::new(1.0_f32, t::BORDER))
                    .rounding(Rounding::same(9.0))
                    .inner_margin(egui::Margin::symmetric(9.0, 5.0))
                    .show(ui, |ui| {
                        ui.set_width(w - 20.0);
                        ui.add(
                            egui::TextEdit::singleline(&mut model.search)
                                .hint_text("搜索会话")
                                .frame(false)
                                .desired_width(f32::INFINITY),
                        );
                    });
                ui.add_space(2.0);
            }

            // 会话列表(为底部用户行预留高度,避免被挤压截断)
            const USER_H: f32 = 66.0;
            let user_h = USER_H;
            let scroll_h = (ui.available_height() - user_h).max(60.0);
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .max_height(scroll_h)
                .show(ui, |ui| {
                    let groups = model.groups();
                    let sessions = &model.sessions;
                    for (ws_name, idxs) in groups {
                        ui.add_space(4.0);
                        let dir = crate::config::project_dir(&ws_name);
                        workspace_row(
                            ui,
                            &ws_name,
                            dir.as_deref(),
                            ws_name == crate::model::DEFAULT_WORKSPACE,
                            &mut ws_rename,
                            &mut ws_delete,
                            &mut ws_acts,
                        );
                        for idx in idxs {
                            let s = &sessions[idx];
                            let selected = s.sid == model.active_sid;
                            session_row(
                                ui,
                                s,
                                selected,
                                &mut clicks,
                                &mut deletes,
                                &mut session_renames,
                                &mut session_rename,
                                &mut session_commits,
                            );
                        }
                    }
                    if sessions.is_empty() {
                        ui.add_space(10.0);
                        ui.label(
                            RichText::new("暂无会话")
                                .size(Txt::Label.size())
                                .color(t::FAINT),
                        );
                    }
                });

            // 底部用户行：整行可点击，头像、两行文字与齿轮整体左右居中
            let (rect, resp) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), USER_H), Sense::click());
            let p = crate::widgets::clip_at(ui, rect);
            if resp.hovered() {
                p.add(Shape::rect_filled(
                    rect.shrink2(Vec2::new(6.0, 4.0)),
                    Rounding::same(10.0),
                    t::HOVER,
                ));
            }
            let sep_y = rect.top() + 0.5;
            p.hline(rect.x_range(), sep_y, Stroke::new(1.0_f32, t::BORDER));
            let cy = (sep_y + rect.bottom() - 8.0) * 0.5;
            let connected = model.settings.key_configured;
            let host = model.settings.gateway_host();
            let name = if connected {
                if host.is_empty() {
                    "已连接网关".to_string()
                } else {
                    host
                }
            } else {
                "未连接网关".to_string()
            };
            let sub = if connected {
                if model.settings.syncing_models {
                    "正在同步模型…".to_string()
                } else {
                    "已配置 API Key".to_string()
                }
            } else {
                "请在设置中配置网关与 API Key".to_string()
            };
            let name_gal = p.layout_no_wrap(name, Txt::Section.font(), t::TEXT);
            let sub_gal = p.layout_no_wrap(sub.to_string(), Txt::Caption.font(), t::FAINT);
            let text_w = name_gal.size().x.max(sub_gal.size().x);
            let content_w = 30.0 + 10.0 + text_w + 10.0 + 13.0;
            let start = rect.left() + ((rect.width() - content_w) * 0.5).max(8.0);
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
            let tx = start + 40.0;
            let clip = egui::Rect::from_min_max(
                Pos2::new(tx, rect.top()),
                Pos2::new(rect.right() - 6.0, rect.bottom()),
            );
            let pt = crate::widgets::clip_at(ui, clip);
            // 按实际字形高度居中两行文字，避免固定偏移在不同字号/缩放下偏低
            let gap = 3.0;
            let total = name_gal.size().y + gap + sub_gal.size().y;
            let top = cy - total * 0.5;
            pt.galley(Pos2::new(tx, top), name_gal.clone(), t::TEXT);
            pt.galley(
                Pos2::new(tx, top + name_gal.size().y + gap),
                sub_gal,
                t::FAINT,
            );
            icons::gear(
                &p,
                Pos2::new(start + content_w - 6.5, cy),
                13.0,
                if resp.hovered() { t::MUTED } else { t::FAINT },
            );
            if resp.clicked() {
                open_account = true;
            }
        });

    model.ws_rename = ws_rename;
    model.ws_delete = ws_delete;
    // 提交或放弃会话重命名
    for (sid, title) in session_commits.drain(..) {
        if sid.is_empty() {
            session_rename = None;
        } else {
            model.set_session_title(&sid, &title);
            session_rename = None;
        }
    }
    model.rename_session = session_rename;
    for sid in session_renames {
        ws_acts.push(WsAct::RenameSession(sid));
    }
    for act in ws_acts {
        match act {
            WsAct::Open(name) => {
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
            WsAct::NewTask(name) => {
                model.new_task_in(&name);
                model.settings.clear_status();
            }
            WsAct::RenameSession(sid) => {
                let title = model
                    .sessions
                    .iter()
                    .find(|s| s.sid == sid)
                    .map(|s| s.title.clone())
                    .unwrap_or_default();
                model.rename_session = Some((sid.clone(), title, true));
            }
            WsAct::Rename(name) => {
                model.ws_delete = None;
                model.ws_rename = Some((name.clone(), name, true));
            }
            WsAct::CommitRename => {
                if let Some((old, draft, _)) = model.ws_rename.clone() {
                    match model.rename_workspace(&old, &draft) {
                        Ok(()) => model.ws_rename = None,
                        Err(e) => {
                            model.settings.status = e;
                            // 出错时保持编辑态，光标留在输入框里改
                            if let Some(state) = model.ws_rename.as_mut() {
                                state.2 = true;
                            }
                        }
                    }
                }
            }
            WsAct::CancelRename => model.ws_rename = None,
            WsAct::ChangeDir(name) => {
                if let Some(dir) = rfd::FileDialog::new()
                    .set_title("选择工作目录")
                    .pick_folder()
                {
                    model.set_workspace_dir(&name, &dir);
                    model.settings.status = format!("已将「{name}」指向 {}", dir.display());
                }
            }
            WsAct::Delete(name) => {
                model.ws_rename = None;
                model.ws_delete = Some(name);
            }
            WsAct::ConfirmDelete => {
                if let Some(name) = model.ws_delete.clone() {
                    model.delete_workspace(&name);
                    model.ws_delete = None;
                }
            }
            WsAct::CancelDelete => model.ws_delete = None,
        }
    }
    if open_account {
        model.settings.clear_status();
        model.modal = Some(Modal::Settings);
    }
    for sid in clicks {
        model.switch_session(&sid);
    }
    for sid in deletes {
        model.delete_session(&sid);
    }
}
