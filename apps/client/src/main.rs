#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod ads;
mod agent;
mod attest;
mod browser;
mod capy;
mod clash;
mod config;
mod events;
mod gateway;
mod history;
mod icons;
mod logo;
mod memory;
mod model;
mod plugins;
mod plugins_custom;
mod render;
mod settings;
mod skills;
mod theme;
mod transport;
mod ui;
mod util;
mod widgets;

use eframe::egui;
use model::Model;
use transport::Transport;

struct App {
    model: Model,
    transport: Box<dyn Transport>,
    requested_size: [f32; 2],
    resized: bool,
    /// 测试钩子:环境变量 CODING01_SEND 启动后自动提交一条消息
    autosend: Option<String>,
    autosend_at: Option<std::time::Instant>,
    /// 测试钩子:启动后自动执行一次设置保存
    test_save: bool,
    test_save_at: Option<std::time::Instant>,
    /// 测试钩子:启动后附加一个文件/图片
    attach_path: Option<std::path::PathBuf>,
    /// 测试钩子:启动完成后自动发起网页登录
    auto_login: bool,
    auto_login_at: Option<std::time::Instant>,
    /// 测试钩子:启动后切到空会话(等模拟器初始事件结束)
    new_task_at: Option<std::time::Instant>,
    screenshot_at: std::time::Instant,
    screenshot_requested: bool,
    history_at: std::time::Instant,
    /// IME 预编辑是否仍在缓冲里（配合 `normalize_ime_events` 判断空上屏）
    ime_preedit: bool,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        setup_style(&cc.egui_ctx);
        setup_fonts(&cc.egui_ctx);
        let use_sim = std::env::var("CODING01_SIM").is_ok();
        let transport: Box<dyn Transport> = if use_sim {
            Box::new(transport::sim::Sim::new())
        } else {
            Box::new(agent::Agent::new())
        };
        let [w, h] = if std::env::var("CODING01_NARROW").is_ok() {
            [760.0, 560.0]
        } else {
            fit_size(1150.0, 660.0)
        };
        let mut model = Model::new(use_sim);
        if let Ok(text) = std::env::var("CODING01_INPUT") {
            model.input = text;
            model.focus_input = true;
        }
        if std::env::var("CODING01_PICKER").is_ok() {
            model.open_model_picker = true;
        }
        if let Ok(list) = std::env::var("C01_ATTACH") {
            model.page = model::Page::Chat;
            for one in list.split(';').filter(|x| !x.is_empty()) {
                let path = std::path::PathBuf::from(one);
                if path.is_file() {
                    model.add_attachment(&cc.egui_ctx, path);
                }
            }
        }
        if std::env::var("C01_BUBBLE").is_ok() && !model.pending.is_empty() {
            // 仅用于截图核对：把待发送附件直接落成一条用户消息
            let files: Vec<crate::model::FileRef> = model
                .pending
                .iter()
                .map(|a| crate::model::FileRef {
                    path: a.path.clone(),
                    name: a.name.clone(),
                })
                .collect();
            let images = model
                .pending
                .iter()
                .filter(|a| a.texture.is_some())
                .map(|a| crate::model::ImageAttachment {
                    texture: a.texture.clone(),
                    path: a.path.clone(),
                    name: a.name.clone(),
                    tried: true,
                })
                .collect();
            model.new_task();
            let sid = model.active_sid.clone();
            model
                .transcripts
                .entry(sid)
                .or_default()
                .push(crate::model::Item::User(crate::model::UserMsg {
                    text: "看看这些附件，先读 PDF 再说".into(),
                    time: "14:20".into(),
                    images,
                    files,
                }));
            model.pending.clear();
        }
        if std::env::var("CODING01_MODEL_DEMO").is_ok() {
            use crate::settings::ModelMeta;
            let demo = [
                ("auto/deepseek-flash", 128000u64, true, false, 0.0f64),
                ("deepseek-v4-pro", 256000, false, true, 50.0),
                ("free-chat", 64000, true, false, 0.0),
                ("paid-chat", 128000, false, true, 0.0),
            ];
            model.settings.models.clear();
            model.settings.model_meta.clear();
            for (id, ctx, limited_free, paid, discount) in demo {
                model.settings.models.push(id.to_string());
                model.settings.model_meta.insert(
                    id.to_string(),
                    ModelMeta {
                        ctx,
                        out: 8192,
                        tps: 55,
                        free: !paid,
                        paid,
                        limited_free,
                        discount,
                    },
                );
            }
            model.settings.model = "auto/deepseek-flash".into();
            model.model_name = "auto/deepseek-flash".into();
            model.settings.key_configured = true;
            model.model_picker_open = true;
        }
        // 任何演示钩子都置 demo 标记：这份会话不写 history.json，
        // 否则下次正常启动会看到一条假的「执行记录」。
        if [
            "C01_DEMO",
            "C01_BUSY",
            "C01_TOOL_UI",
            "C01_ERR",
            "C01_ATTACH_DEMO",
        ]
        .iter()
        .any(|k| std::env::var(k).is_ok())
        {
            model.demo = true;
        }
        // 对话流演示：C01_DEMO=chat 造一段「用户提问 + 助手回复 + 步骤」的会话
        if std::env::var("C01_DEMO").is_ok() {
            use crate::model::{Item, Stream, ToolNode, ToolState};
            model.sessions.clear();
            model.transcripts.clear();
            model.new_task();
            let sid = model.active_sid.clone();
            let t = model.transcripts.entry(sid).or_default();
            t.push(Item::User(crate::model::UserMsg {
                text: "这个页面在窄窗口下缩略图被裁掉了，帮我看下是哪里撑开的".into(),
                time: "16:20".into(),
                images: Vec::new(),
                files: Vec::new(),
            }));
            t.push(Item::Ai(Stream {
                text: "缩略图的上下一共被裁掉太多，楼栋名也跟着切掉了。我把缩略图改高一点，\n并在缩略图里隐藏容易重叠的绿地名称。".into(),
                done: true,
                time: "16:20".into(),
                typed: 9999,
                think: String::new(),
            }));
            // 第二段带思考过程，用来核对折叠块
            if let Some(Item::Ai(st)) = t.last_mut() {
                st.think = "用户说的是窄窗口下缩略图被裁掉。先确认是容器比例问题还是图片本身的裁切策略。\n看到 mini 模式用了 4:3 固定比例，横向铺满时上下各裁掉约 11%，这就是楼栋名被切掉的原因。\n方案：放开成自适应高度，让地图按完整区域显示。".into();
            }
            t.push(Item::Tool(ToolNode {
                call: "demo-1".into(),
                tool: "read_file".into(),
                meta: "map.css".into(),
                detail: String::new(),
                state: ToolState::Ok,
                live: String::new(),
            }));
            t.push(Item::Ai(Stream {
                text: "成因是 `mini` 缩略图模式下容器用了 4:3 固定比例，横向铺满时上下各裁 11%。\n把比例放开成自适应高度即可，地图按完整区域显示。".into(),
                done: true,
                time: "16:20".into(),
                typed: 9999,
                think: String::new(),
            }));
            t.push(Item::Tool(ToolNode {
                call: "demo-2".into(),
                tool: "replace_in_file".into(),
                meta: "map.css".into(),
                detail: String::new(),
                state: ToolState::Ok,
                live: String::new(),
            }));
        }
        // 执行中状态块演示：C01_BUSY=1，核对「01Code + 已处理 Ns + 运行」
        if std::env::var("C01_BUSY").is_ok() {
            model.new_task();
            let sid = model.active_sid.clone();
            model
                .transcripts
                .entry(sid.clone())
                .or_default()
                .push(crate::model::Item::User(crate::model::UserMsg {
                    text: "整理一下项目结构并跑一遍构建".into(),
                    time: "20:00".into(),
                    images: Vec::new(),
                    files: Vec::new(),
                }));
            model.demo_busy(71);
        }
        // 工具/思考块 UI 演示：C01_TOOL_UI=1 造一组完成/执行/命令/图片工具 + 思考块
        if std::env::var("C01_TOOL_UI").is_ok() {
            use crate::model::{Item, Stream, ToolNode, ToolState};
            model.sessions.clear();
            model.transcripts.clear();
            model.new_task();
            let sid = model.active_sid.clone();
            let t = model.transcripts.entry(sid).or_default();
            t.push(Item::User(crate::model::UserMsg {
                text: "整理一下项目结构并跑一遍构建".into(),
                time: "20:00".into(),
                images: Vec::new(),
                files: Vec::new(),
            }));
            // 生成中的思考块默认展开，便于核对「深度思考」展开样式
            t.push(Item::Ai(Stream {
                text: "正在整理项目结构。".into(),
                done: false,
                time: "20:00".into(),
                typed: 0,
                think: "先列出目录确认项目结构，再跑一次构建验证。需要留意依赖目录不要递归展开，避免结果被 node_modules 淹没。".into(),
            }));
            let listing: Vec<String> = (1..=40)
                .map(|i| format!("src/module_{:02}.rs", i))
                .collect();
            t.push(Item::Tool(ToolNode {
                call: "tool-ui-list".into(),
                tool: "list_files".into(),
                meta: "已读取 40 项文件列表".into(),
                detail: format!("目录：.\n{}", listing.join("\n")),
                state: ToolState::Ok,
                live: String::new(),
            }));
            t.push(Item::Tool(ToolNode {
                call: "tool-ui-read".into(),
                tool: "read_file".into(),
                meta: "已读取 12 行".into(),
                detail: "文件：src/main.rs\n   1  fn main() {\n   2      app.run();\n   3  }"
                    .into(),
                state: ToolState::Ok,
                live: String::new(),
            }));
            t.push(Item::Tool(ToolNode {
                call: "tool-ui-cmd".into(),
                tool: "run_command".into(),
                meta: "已执行命令 · 退出 0 · 1.2s".into(),
                detail: "bash\ncd /c/Users/PC/Desktop/01/apps/client && cargo fmt --all\nChecking coding01 v0.0.2\n    Finished `dev` profile in 1.20s".into(),
                state: ToolState::Ok,
                live: String::new(),
            }));
            t.push(Item::Tool(ToolNode {
                call: "tool-ui-run".into(),
                tool: "run_command".into(),
                meta: "cargo test --locked".into(),
                detail: String::new(),
                state: ToolState::Running,
                live: "running 4 tests\ntest tool_read ... ok\ntest tool_write ... ok".into(),
            }));
        }
        // 多行输入演示：C01_MULTI=1 预填 8 行文本，核对输入框向上延伸、不截断
        if std::env::var("C01_MULTI").is_ok() {
            model.input = (1..=8)
                .map(|i| format!("第 {i} 行：这是用来核对输入框高度与向上延伸的示例文本。"))
                .collect::<Vec<_>>()
                .join("\n");
        }
        // 报错卡片演示：C01_ERR=1 在会话里放一条模型报错，核对折叠形态与配色
        if std::env::var("C01_ERR").is_ok() {
            model.apply(crate::events::Event::Sys {
                sid: model.active_sid.clone(),
                text: "模型请求失败：HTTP 502，上游网关暂时不可用（model: EAC/agnes-3.0-flash）"
                    .into(),
            });
        }
        // 提示模式演示：C01_PROMPT_MODE=1 切到模拟协议
        if let Ok(v) = std::env::var("C01_PROMPT_MODE") {
            model.settings.prompt_mode = v.parse::<u8>().unwrap_or(0).min(1);
        }
        // 自定义渠道编辑器演示：C01_CUSTOM_FORM=1
        if std::env::var("C01_CUSTOM_FORM").is_ok() {
            model.page = model::Page::Skills;
            model.skills.tab = 1;
            model.settings.key_configured = true;
            model.plugins.refresh();
            model.plugins.custom_edit = Some(crate::plugins_custom::CustomProvider::blank());
            model.plugins.custom_is_new = true;
        }
        // 设置页演示：C01_SETTINGS=1；C01_SETTINGS=syncing 顺带展示同步中的提示行
        if let Ok(v) = std::env::var("C01_SETTINGS") {
            model.settings.key_configured = true;
            model.settings.syncing = v == "syncing";
            model.modal = Some(model::Modal::Settings);
        }
        // 终端实时输出演示：C01_TERM_DEMO=1
        if std::env::var("C01_TERM_DEMO").is_ok() {
            use crate::model::{Item, ToolNode, ToolState};
            model.sessions.clear();
            model.transcripts.clear();
            model.new_task();
            let sid = model.active_sid.clone();
            let t = model.transcripts.entry(sid).or_default();
            t.push(Item::User(crate::model::UserMsg {
                text: "跑一下测试".into(),
                time: "21:00".into(),
                images: Vec::new(),
                files: Vec::new(),
            }));
            t.push(Item::Tool(ToolNode {
                call: "term-1".into(),
                tool: "run_command".into(),
                meta: "执行中".into(),
                detail: String::new(),
                state: ToolState::Running,
                live: "   Compiling coding01 v0.0.2\nwarning: unused variable: `end`\n    Finished `dev` profile in 12.4s\n     Running tests/agent.rs\nrunning 4 tests\ntest tool_read ... ok\ntest tool_write ... ok".into(),
            }));
        }
        // 工作区行演示：CODING01_WS_DEMO=1 造一个绑定目录的工作区（截图核对右侧小按钮）
        // =rename / =delete 顺带进入重命名、删除确认状态
        if let Ok(v) = std::env::var("CODING01_WS_DEMO") {
            let dir = crate::agent::workspace();
            let _ = std::fs::create_dir_all(&dir);
            model.create_workspace("示例项目", &dir);
            match v.as_str() {
                "rename" => model.ws_rename = Some(("示例项目".into(), "示例项目".into(), true)),
                "delete" => model.ws_delete = Some("示例项目".into()),
                _ => {}
            }
        }
        // 放在 WS_DEMO 之后：create_workspace 会重置编辑器状态，
        // 之前的顺序会让 CODING01_WORKSPACE_EDITOR 被悄悄关掉。
        if std::env::var("CODING01_WORKSPACE_EDITOR").is_ok() {
            model.workspace_editor = true;
            model.workspace_focus = true;
            if model.workspace_input.trim().is_empty() {
                model.workspace_input = "示例项目".into();
            }
        }
        if std::env::var("CODING01_SKILL_CREATE").is_ok() {
            model.page = model::Page::Skills;
            model.skills.tab = 0;
            model.skills.show_create = true;
            model.skills.focus_name = true;
        }
        if std::env::var("CODING01_SKILL_MANAGE").is_ok() {
            model.page = model::Page::Skills;
            model.skills.tab = 0;
            model.skills.refresh();
            model.skills.manage = true;
        }
        // 提示条演示：核对宽度与文字/图标是否同一条中线
        if std::env::var("CODING01_TOAST").is_ok() {
            model.page = model::Page::Skills;
            model.skills.refresh();
            model.skills.note_ok("已重新扫描技能目录");
        }
        // 插件页签：C01_PLUGIN=1 打开列表，C01_PLUGIN=zai 直接进详情
        if let Ok(v) = std::env::var("C01_PLUGIN") {
            model.page = model::Page::Skills;
            model.skills.tab = 1;
            model.settings.key_configured = true;
            model.plugins.refresh();
            if v != "1" && !v.is_empty() {
                model.plugins.open(&v);
            }
        }
        // 右下角 toast 演示：C01_TOAST_DEMO=1 一次投喂四种颜色（截图核对用）
        if std::env::var("C01_TOAST_DEMO").is_ok() {
            crate::ui::toast::plain("代理已启用 · 127.0.0.1:7890");
            crate::ui::toast::info("正在解析订阅…");
            crate::ui::toast::success("解析成功");
            crate::ui::toast::error("未找到 Clash / Mihomo 请先启动");
        }
        // 凭据弹窗演示：C01_PLUGIN_AUTH=zai
        if let Ok(v) = std::env::var("C01_PLUGIN_AUTH") {
            model.page = model::Page::Chat;
            model.settings.key_configured = true;
            model.plugin_auth = Some(crate::plugins::AuthPrompt {
                plugin: v.clone(),
                plugin_name: crate::plugins::get(&v)
                    .map(|p| p.name)
                    .unwrap_or_else(|| v.clone()),
                reason: "插件凭据无效或已过期（HTTP 401）".into(),
            });
        }
        if let Ok(folder) = std::env::var("CODING01_SKILL_DETAIL") {
            model.page = model::Page::Skills;
            model.skills.refresh();
            model.skills.start_detail(&folder);
        }
        if std::env::var("CODING01_CTX_POPUP").is_ok() {
            model.settings.key_configured = true;
            model.ctx_used = 858_000.0;
            model.ctx_limit = 1_000_000.0;
            model.ctx_messages = 817_000.0;
            model.ctx_tools = 26_000.0;
            model.ctx_skills = 2_500.0;
            model.ctx_system = 1_700.0;
            model.ctx_cache_hit = Some(97.8);
            model.ctx_popup_last = 1e18;
        }
        if std::env::var("CODING01_MD_DEMO").is_ok() {
            let md = "# Markdown 渲染\n\n| 组件 | 状态 | 说明 |\n|:---|:---:|---:|\n| Agent | 可用 | 工具调用与审批 |\n| Skills | 可用 | 内置插件 + 配置 GUI |\n| 表格 | 新增 | 对齐、换行与边框 |\n\n1. 列表项一\n2. 列表项二\n\n> 引用：只安装可信来源的 Skill。\n\n```rust\nfn main() { println!(\"01Code\"); }\n```\n";
            if let Some(list) = model.transcripts.get_mut(&model.active_sid) {
                list.push(model::Item::Ai(model::Stream {
                    text: md.into(),
                    done: true,
                    time: String::new(),
                    typed: md.chars().count(),
                    think: String::new(),
                }));
            }
        }
        if let Ok(placement) = std::env::var("CODING01_AD") {
            let placement = match placement.trim() {
                "corner" | "inline" | "tool" => placement.trim().to_string(),
                _ => "modal".to_string(),
            };
            model.ads.current = Some(crate::ads::Ad {
                id: "demo-ad".into(),
                title: format!("{} · 01Code 专属优惠", theme::GATEWAY_NAME),
                body: "通过 01Code 调用模型可享专属折扣。活动期间使用官方客户端发起请求，费用自动按优惠价结算。".into(),
                badge: "01Code 专属".into(),
                cta: "查看活动".into(),
                url: "https://ai.gzmath.cn".into(),
                accent: "#315FE9".into(),
                weight: 1,
                max_displays: 1,
                cooldown_secs: 86400,
                starts_at: 0,
                ends_at: 0,
                min_version: String::new(),
                placement: placement.clone(),
                dismiss_secs: 0,
                free_only: false,
                models: Vec::new(),
                image: std::env::var("CODING01_AD_IMAGE").unwrap_or_default(),
                layout: std::env::var("CODING01_AD_LAYOUT").unwrap_or_else(|_| "card".into()),
                image_ratio: std::env::var("CODING01_AD_RATIO").unwrap_or_else(|_| "wide".into()),
                enabled: true,
            });
            if placement == "modal" {
                model.modal = Some(model::Modal::Ad);
            }
        }
        match std::env::var("CODING01_MODAL").as_deref() {
            Ok("settings") => model.modal = Some(model::Modal::Settings),
            Ok("skills") => {
                model.skills.refresh();
                model.page = model::Page::Skills;
            }
            _ => {}
        }
        if std::env::var("CODING01_PLUGIN_SETTINGS").is_ok() {
            model.skills.refresh();
            model.page = model::Page::Skills;
            model.modal = Some(model::Modal::Settings);
        }
        // 已装好插件模型通道时不再强推开登录弹窗：用户可以直接用插件模型对话
        let plugin_ready = !crate::plugins::model_ids().is_empty();
        if !use_sim {
            if !model.settings.key_configured {
                if plugin_ready {
                    model.settings.clear_status();
                } else {
                    model.modal = Some(model::Modal::Settings);
                    model.settings.clear_status();
                }
            } else {
                // 账户与模型列表并行同步；内置 Agent 无需额外运行时
                model.settings.sync();
            }
        }
        Self {
            model,
            transport,
            requested_size: [w, h],
            resized: false,
            autosend: std::env::var("CODING01_SEND").ok(),
            autosend_at: None,
            test_save: std::env::var("CODING01_TEST_SAVE").is_ok(),
            test_save_at: None,
            screenshot_at: std::time::Instant::now(),
            screenshot_requested: false,
            history_at: std::time::Instant::now(),
            attach_path: std::env::var("CODING01_ATTACH")
                .ok()
                .map(std::path::PathBuf::from),
            auto_login: std::env::var("CODING01_LOGIN").is_ok(),
            auto_login_at: None,
            new_task_at: std::env::var("CODING01_NEW")
                .is_ok()
                .then(std::time::Instant::now),
            ime_preedit: false,
        }
    }
}

/// 绕过 winit,直接把 OS 窗口客户区调整为 winit 认知的物理尺寸
/// (创建期 DPI 感知切换使 winit 的 resize 通道失灵,只能用 SetWindowPos 硬同步)
#[cfg(windows)]
fn force_window_size(client_w: f32, client_h: f32) {
    #[link(name = "user32")]
    extern "system" {
        fn FindWindowW(cls: *const u16, title: *const u16) -> isize;
        fn GetClientRect(h: isize, r: *mut RectI) -> i32;
        fn GetWindowRect(h: isize, r: *mut RectI) -> i32;
        fn SetWindowPos(
            h: isize,
            after: isize,
            x: i32,
            y: i32,
            cx: i32,
            cy: i32,
            flags: u32,
        ) -> i32;
    }
    #[repr(C)]
    struct RectI {
        l: i32,
        t: i32,
        r: i32,
        b: i32,
    }
    unsafe {
        let mut title: Vec<u16> = "01 编码".encode_utf16().collect();
        title.push(0);
        let hwnd = FindWindowW(std::ptr::null(), title.as_ptr());
        if hwnd == 0 {
            return;
        }
        let mut cli = RectI {
            l: 0,
            t: 0,
            r: 0,
            b: 0,
        };
        let mut outer = RectI {
            l: 0,
            t: 0,
            r: 0,
            b: 0,
        };
        if GetClientRect(hwnd, &mut cli) == 0 || GetWindowRect(hwnd, &mut outer) == 0 {
            return;
        }
        // 外框与客户区的边框差(标题栏 + 边缘)
        let dx = (outer.r - outer.l) - (cli.r - cli.l);
        let dy = (outer.b - outer.t) - (cli.b - cli.t);
        const SWP_NOZORDER: u32 = 0x0004;
        SetWindowPos(
            hwnd,
            0,
            120,
            60,
            (client_w + dx as f32) as i32,
            (client_h + dy as f32) as i32,
            SWP_NOZORDER,
        );
    }
}

#[cfg(not(windows))]
fn force_window_size(_w: f32, _h: f32) {}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // 进入任何界面之前先把 IME 上屏事件改写掉：egui 0.27 的 CompositionEnd
        // 游标判断会在粘贴/Unicode 输入后吞字（详见 `normalize_ime_events`）。
        ctx.input_mut(|i| ui::chat::normalize_ime_events(&mut i.events, &mut self.ime_preedit));
        if let Ok(path) = std::env::var("CODING01_SCREENSHOT") {
            let delay = std::env::var("CODING01_SCREENSHOT_DELAY")
                .ok()
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(3);
            if !self.screenshot_requested && self.screenshot_at.elapsed().as_secs() >= delay {
                self.screenshot_requested = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot);
            }
            for event in ctx.input(|i| i.events.clone()) {
                if let egui::Event::Screenshot { image, .. } = event {
                    let bytes: Vec<u8> = image.pixels.iter().flat_map(|p| p.to_array()).collect();
                    let _ = image::save_buffer(
                        &path,
                        &bytes,
                        image.size[0] as u32,
                        image.size[1] as u32,
                        image::ColorType::Rgba8,
                    );
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }
        self.model.settings.tick();
        // 模型选择即时反映到输入区与上下文上限
        if self.model.settings.model != self.model.model_name {
            self.model.model_name = self.model.settings.model.clone();
            self.model.ctx_limit = self.model.settings.context_limit(&self.model.model_name);
        }
        let current_model = self.model.model_name.clone();
        let current_free = self
            .model
            .settings
            .model_meta
            .get(&current_model)
            .map(|m| m.free && !m.paid)
            .unwrap_or(false);
        self.model.ads.tick(
            ctx,
            &self.model.settings.base_url,
            self.model.settings.key_configured,
            &current_model,
            current_free,
        );
        if self.model.page == model::Page::Chat
            && self.model.modal.is_none()
            && !self.model.is_busy()
            && self.model.input.trim().is_empty()
            && self
                .model
                .ads
                .current
                .as_ref()
                .is_some_and(|ad| ad.placement == "modal")
        {
            self.model.modal = Some(model::Modal::Ad);
        }
        // 测试钩子:准备完成后自动发起一次网页登录(便于真机验证设备码流程)
        if self.auto_login && !self.model.settings.busy {
            let started = *self
                .auto_login_at
                .get_or_insert_with(std::time::Instant::now);
            if started.elapsed().as_secs() >= 2 {
                self.auto_login = false;
                self.model.modal = Some(model::Modal::Settings);
                self.model.settings.login();
            }
        }
        // 测试钩子:模拟器初始事件结束后切到空会话,用于检查首页布局
        if let Some(t) = self.new_task_at {
            if t.elapsed().as_secs() >= 2 {
                self.model.new_task();
                self.new_task_at = None;
            }
        }
        // 首帧硬同步窗口物理尺寸 = 画布逻辑 × ppp(修复创建期 DPI 感知切换错位)
        if !self.resized {
            self.resized = true;
            let ppp = ctx.pixels_per_point();
            force_window_size(self.requested_size[0] * ppp, self.requested_size[1] * ppp);
            logo::apply_window_icons();
        }
        // 1. 拉取事件
        for ev in self.transport.poll() {
            self.model.apply(ev);
        }
        // 1.1 看门狗:超时无响应时复位忙碌状态
        self.model.watchdog_tick();
        // 1.2 测试钩子:附加附件
        if let Some(p) = self.attach_path.take() {
            self.model.add_attachment(ctx, p);
        }
        // 2. 布局:侧栏 + 主列(头部/会话流/输入区/状态栏)
        ui::sidebar::show(ctx, &mut self.model);
        match self.model.page {
            model::Page::Chat => ui::chat::show(ctx, &mut self.model),
            model::Page::Skills => ui::skills::show_page(ctx, &mut self.model),
        }
        // 弹窗统一在页面之后绘制，插件页/对话页都能打开设置
        ui::modal::show(ctx, &mut self.model);
        // 插件凭据失效时当场弹窗（Key 缺失/过期/额度不足）
        if self.model.modal.is_none() {
            ui::plugins::auth_modal(ctx, &mut self.model);
        }
        // 右下角信息提示：所有页面共用的浮层，最后绘制以盖在内容之上
        ui::toast::show(ctx);
        // 2.1 打字机推进(单次返回的流式呈现,低刷新率)
        if self.model.is_typing() {
            self.model.tick();
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        // 3. 出站消息；回合结束时把排队中的下一条发出去
        self.model.pump_queue();
        for msg in self.model.drain_outbox() {
            self.transport.send(msg);
        }
        // 3.1 测试钩子:自动提交一条消息
        if let Some(msg) = self.autosend.clone() {
            let started = *self.autosend_at.get_or_insert_with(std::time::Instant::now);
            if started.elapsed().as_secs() >= 2 {
                self.model.input = msg;
                self.model.user_submit();
                self.autosend = None;
            }
        }
        // 3.2 测试钩子:自动执行设置保存
        if self.test_save {
            let started = *self
                .test_save_at
                .get_or_insert_with(std::time::Instant::now);
            if started.elapsed().as_secs() >= 2 {
                let ok = self.model.settings.save();
                eprintln!("[save] ok={} status={}", ok, self.model.settings.status);
                self.test_save = false;
            }
        }
        if self.history_at.elapsed().as_secs() >= 5 {
            history::save(&mut self.model);
            self.history_at = std::time::Instant::now();
        }
        // 4. 常态心跳:事件到达可立即呈现(空闲 5fps,占用可忽略);忙碌时提频
        if self.model.is_busy() {
            ctx.request_repaint_after(std::time::Duration::from_millis(60));
        } else {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
    }
}

fn setup_style(ctx: &egui::Context) {
    let mut style = (*ctx.style()).clone();
    style.visuals = egui::Visuals::light();
    style.visuals.override_text_color = Some(theme::TEXT2);
    style.visuals.panel_fill = theme::PANEL;
    style.visuals.window_fill = theme::WHITE;
    style.visuals.extreme_bg_color = theme::WHITE;
    style.visuals.selection.bg_fill = theme::TEXT_SELECTION_BG;
    style.visuals.selection.stroke = egui::Stroke::NONE;
    // 允许拖选正文：复制按钮已移除，靠系统级选中 + Ctrl+C 更符合阅读习惯。
    // 纯装饰性标签（按钮文字等）本身不可选，不受影响。
    style.interaction.selectable_labels = true;
    style.visuals.widgets.inactive.bg_fill = theme::WHITE;
    style.visuals.widgets.inactive.fg_stroke = egui::Stroke::new(1.0_f32, theme::TEXT2);
    style.visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0_f32, theme::BORDER);
    style.visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.0_f32, theme::BORDER);
    style.visuals.widgets.active.bg_stroke = egui::Stroke::new(1.0_f32, theme::SKY_CHIP_BR);
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(10.0, 6.0);
    ctx.set_style(style);
}

fn setup_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    // 无衬线中文(UI)
    if let Some(bytes) = load_font(&["msyh.ttc", "msyhl.ttc", "simhei.ttf", "Deng.ttf"]) {
        fonts
            .font_data
            .insert("cjk".to_string(), egui::FontData::from_static(bytes));
        for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
            fonts
                .families
                .entry(family)
                .or_default()
                .push("cjk".to_string());
        }
    }
    // 宋体/衬线正文：用于 AI 回复与 Markdown，UI 仍保持无衬线
    if let Some(bytes) = load_serif_font() {
        fonts
            .font_data
            .insert("serifcjk".to_string(), egui::FontData::from_static(bytes));
        let fam = egui::FontFamily::Name("o1serif".into());
        let list = fonts.families.entry(fam).or_default();
        list.push("serifcjk".to_string());
        list.push("cjk".to_string());
    }
    // 粗体(标题/强调)
    if let Some(bytes) = load_font(&["msyhbd.ttc", "msyh.ttc", "simhei.ttf"]) {
        fonts
            .font_data
            .insert("boldcjk".to_string(), egui::FontData::from_static(bytes));
        let fam = egui::FontFamily::Name("o1bold".into());
        let list = fonts.families.entry(fam).or_default();
        list.push("boldcjk".to_string());
        list.push("cjk".to_string());
    }
    let fallback = fonts
        .families
        .get(&egui::FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    fonts
        .families
        .entry(egui::FontFamily::Name("o1bold".into()))
        .or_insert_with(|| fallback.clone());
    fonts
        .families
        .entry(egui::FontFamily::Name("o1serif".into()))
        .or_insert(fallback);
    ctx.set_fonts(fonts);
}

fn load_serif_font() -> Option<&'static [u8]> {
    for path in [
        "/usr/share/fonts/opentype/noto/NotoSerifCJK-Regular.ttc",
        "/usr/share/fonts/truetype/arphic/uming.ttc",
        "/System/Library/Fonts/Supplemental/Songti.ttc",
        "/System/Library/Fonts/STSong.ttf",
    ] {
        if let Some(bytes) = map_or_read(path) {
            return Some(bytes);
        }
    }
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".to_string());
    for name in ["simsun.ttc", "simfang.ttf", "simkai.ttf", "STSONG.TTF"] {
        let path = format!("{}\\Fonts\\{}", windir, name);
        if let Some(bytes) = map_or_read(&path) {
            return Some(bytes);
        }
    }
    None
}

fn load_font(names: &[&str]) -> Option<&'static [u8]> {
    for path in [
        "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/System/Library/Fonts/PingFang.ttc",
    ] {
        if let Some(bytes) = map_or_read(path) {
            return Some(bytes);
        }
    }

    let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".to_string());
    for name in names {
        let path = format!("{}\\Fonts\\{}", windir, name);
        if let Some(bytes) = map_or_read(&path) {
            return Some(bytes);
        }
    }
    None
}

/// 字体文件只读映射，避免把 16–19 MB 字体复制进私有堆；失败时回退到普通读取。
fn map_or_read(path: &str) -> Option<&'static [u8]> {
    if let Ok(file) = std::fs::File::open(path) {
        if let Ok(map) = unsafe { memmap2::Mmap::map(&file) } {
            let map: &'static memmap2::Mmap = Box::leak(Box::new(map));
            return Some(&map[..]);
        }
    }
    let bytes = std::fs::read(path).ok()?;
    let bytes: &'static [u8] = Box::leak(bytes.into_boxed_slice());
    Some(bytes)
}

/// 必须在创建窗口前开启 DPI 感知:否则 winit 在创建之后切换感知,
/// 会导致「egui 画布逻辑尺寸 ≠ 实际窗口物理尺寸」(底部面板画出窗外)。
///
/// Win11 / Win10 1607+ 用 Per-Monitor v2：混合缩放的多显示器下每块屏各自
/// 缩放，文字不会被系统拉伸模糊；老系统回落到进程级 DPI 感知。
/// 两者在单块 150% 屏上 pixels_per_point 一致，不会改变既有对齐。
#[cfg(windows)]
fn enable_dpi_awareness() {
    #[link(name = "user32")]
    extern "system" {
        fn SetProcessDpiAwarenessContext(context: isize) -> i32;
        fn SetProcessDPIAware() -> i32;
    }
    // DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2 = -4
    const PER_MONITOR_AWARE_V2: isize = -4;
    unsafe {
        // 已经设置过感知模式时这个调用会失败，属正常情况，忽略即可。
        if SetProcessDpiAwarenessContext(PER_MONITOR_AWARE_V2) == 0 {
            SetProcessDPIAware();
        }
    }
}

#[cfg(not(windows))]
fn enable_dpi_awareness() {}

/// 依据物理工作区计算不越界的窗口物理尺寸
#[cfg(windows)]
fn fit_size(w: f32, h: f32) -> [f32; 2] {
    #[link(name = "user32")]
    extern "system" {
        fn GetSystemMetrics(n: i32) -> i32;
        fn GetDpiForSystem() -> u32;
    }
    // SM_CXFULLSCREEN / SM_CYFULLSCREEN:工作区(去掉任务栏)物理像素
    let px_w = unsafe { GetSystemMetrics(16) } as f32;
    let px_h = unsafe { GetSystemMetrics(17) } as f32;
    let dpi = unsafe { GetDpiForSystem() } as f32;
    if dpi < 1.0 {
        return [w, h];
    }
    [w.min(px_w * 0.92), h.min(px_h * 0.90)]
}

#[cfg(not(windows))]
fn fit_size(w: f32, h: f32) -> [f32; 2] {
    [w, h]
}

/// 单实例：重复启动时聚焦已有窗口，避免多个窗口/遮罩叠加
#[cfg(windows)]
fn acquire_single_instance() -> bool {
    // 截图/自动化测试允许并行实例，避免正在运行的正式客户端挡住验证
    if std::env::var("CODING01_ALLOW_MULTI").is_ok() {
        return true;
    }
    use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
    use windows_sys::Win32::System::Threading::CreateMutexW;
    let name: Vec<u16> = "Local\\01Code.Client.SingleInstance\0"
        .encode_utf16()
        .collect();
    let handle = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
    if handle == 0 {
        // 无法创建互斥量时放行，避免影响正常启动
        return true;
    }
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        // 已有实例：能定位到窗口就退出，否则允许本次启动（例如旧实例已无窗口）
        !focus_existing_window()
    } else {
        true
    }
}

#[cfg(windows)]
fn focus_existing_window() -> bool {
    #[link(name = "user32")]
    extern "system" {
        fn FindWindowW(class: *const u16, title: *const u16) -> isize;
        fn ShowWindow(hwnd: isize, cmd: i32) -> i32;
        fn SetForegroundWindow(hwnd: isize) -> i32;
    }
    let title: Vec<u16> = "01 编码\0".encode_utf16().collect();
    let hwnd = unsafe { FindWindowW(std::ptr::null(), title.as_ptr()) };
    if hwnd != 0 {
        unsafe {
            ShowWindow(hwnd, 9); // SW_RESTORE
            SetForegroundWindow(hwnd);
        }
        true
    } else {
        false
    }
}

#[cfg(not(windows))]
fn acquire_single_instance() -> bool {
    true
}

fn main() -> eframe::Result<()> {
    enable_dpi_awareness();
    // `--seed`：只落默认插件与技能后退出。打包脚本用它把 plugins/ 与 skills/
    // 预先写进发布目录，用户拿到压缩包时这两个文件夹已经就位。
    if std::env::args().skip(1).any(|a| a == "--seed") {
        seed_all();
        return Ok(());
    }
    if !acquire_single_instance() {
        return Ok(());
    }
    // 旧版本数据在系统目录：搬到软件目录下，登录态与历史不丢（只搬一次）
    crate::config::migrate_legacy();
    // 与可执行文件同级的 plugins/ 与 skills/：首次启动把默认清单落成可编辑文件，
    // 之后一律从这两个文件夹加载，二进制里不再带「内置且不可卸载」的插件。
    seed_all();
    let [w, h] = if std::env::var("CODING01_NARROW").is_ok() {
        [760.0, 560.0]
    } else {
        fit_size(1150.0, 660.0)
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("01 编码")
            .with_inner_size([w, h])
            .with_min_inner_size([640.0, 420.0])
            .with_icon(logo::window_icon()),
        // 不恢复上次窗口位置，避免显示器/缩放变化后窗口落在屏幕外
        persist_window: false,
        // 渲染后端：默认 wgpu（DX12 / WARP），无显卡云电脑也能启动；
        // 有显卡时自动落到硬件适配器。C01_RENDERER=glow 可临时切回 OpenGL。
        renderer: render::renderer(),
        hardware_acceleration: render::hardware_acceleration(),
        ..Default::default()
    };
    eframe::run_native("01 编码", options, Box::new(|cc| Box::new(App::new(cc))))
}

fn seed_all() {
    crate::plugins::seed_defaults();
    crate::skills::ensure_builtins();
    crate::capy::seed();
    crate::clash::seed();
    // 已配好账户的话，后台把 FAI 前置拉起来：用户切到 Capy 模型就能直接聊
    std::thread::spawn(crate::capy::warm_up);
}

impl Drop for App {
    fn drop(&mut self) {
        history::flush(&self.model);
        self.model.settings.cancel_login();
    }
}
