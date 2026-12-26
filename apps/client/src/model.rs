//! UI 状态模型 — 事件归约
#![allow(dead_code)]

use std::collections::HashMap;
use std::path::PathBuf;

use eframe::egui::{self, TextureHandle};

use crate::events::{CtxUsage, Diff, Event, Role, TodoItem};
use crate::settings::SettingsState;
use crate::transport::InMsg;
use crate::util::now_hhmm;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Modal {
    /// 设置
    Settings,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Chat,
    Skills,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ToolState {
    Pending,
    Running,
    Ok,
    Err,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct ToolNode {
    pub call: String,
    pub tool: String,
    pub meta: String,
    #[serde(default)]
    pub detail: String,
    pub state: ToolState,
    /// 执行中的实时输出（命令终端用），结果回来后清空并并入 detail
    #[serde(default)]
    pub live: String,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Stream {
    pub text: String,
    pub done: bool,
    pub time: String,
    /// 打字机已展示的字符数(用于单次返回的流式呈现)
    pub typed: usize,
    /// 推理模型的思考过程（reasoning_content / think 标签），展示在正文上方的折叠块里
    #[serde(default)]
    pub think: String,
}

#[derive(Clone)]
pub struct ImageAttachment {
    pub texture: Option<TextureHandle>,
    pub path: PathBuf,
    pub name: String,
    /// 已尝试从路径加载过；切换会话释放纹理后重置
    pub tried: bool,
}

#[derive(Clone)]
pub struct PendingAttach {
    pub path: PathBuf,
    pub name: String,
    pub texture: Option<TextureHandle>,
}

impl PendingAttach {
    /// 原始宽高比（无图或无尺寸时按 1:1）
    pub fn aspect(&self) -> f32 {
        match &self.texture {
            Some(t) => {
                let [w, h] = t.size();
                if h == 0 {
                    1.0
                } else {
                    w as f32 / h as f32
                }
            }
            None => 1.0,
        }
    }
}

/// 执行中排队的用户消息：等当前回合结束再发出。
#[derive(Clone)]
pub struct QueuedMsg {
    /// 气泡里展示的正文
    pub display: String,
    /// 真正发给 agent 的正文（含附件路径）
    pub sent: String,
    pub images: Vec<ImageAttachment>,
    pub files: Vec<FileRef>,
}

/// 消息里持久化的附件引用（路径 + 用户看到的原始文件名）。
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct FileRef {
    pub path: PathBuf,
    pub name: String,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct UserMsg {
    pub text: String,
    pub time: String,
    /// 图片缩略图纹理（不落盘，切会话时按 files 懒加载）
    #[serde(skip)]
    pub images: Vec<ImageAttachment>,
    /// 附件清单：文件名与路径，跨重启保留
    #[serde(default)]
    pub files: Vec<FileRef>,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Approval {
    pub request_id: String,
    pub action: String,
    pub reason: String,
    pub responded: Option<bool>,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub enum Item {
    User(UserMsg),
    Ai(Stream),
    Tool(ToolNode),
    Diff(Diff),
    Approval(Approval),
    Sys(String),
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Session {
    pub sid: String,
    pub title: String,
    pub workspace: String,
    pub created_at: u64,
    pub done: bool,
}

/// 默认工作区：不绑定文件夹，目录就是软件目录下的 `workspace/`。
/// 侧栏里它不提供重命名/删除/改目录，其余分组才有。
pub const DEFAULT_WORKSPACE: &str = "默认工作区";

pub struct Model {
    pub history_dirty: bool,
    pub sessions: Vec<Session>,
    pub active_sid: String,
    pub transcripts: HashMap<String, Vec<Item>>,
    pub todo: Vec<TodoItem>,
    session_todos: HashMap<String, Vec<TodoItem>>,
    /// 每个会话最新的网关用量；后台事件只更新所属会话。
    session_usage: HashMap<String, CtxUsage>,
    /// 每个会话最近一次回合的汇总（时长 / Token / 缓存命中 / 推理速度）
    session_turn: HashMap<String, crate::events::TurnSummary>,
    texture_sid: String,
    pub ctx_used: f32,
    pub ctx_limit: f32,
    pub ctx_messages: f32,
    pub ctx_tools: f32,
    pub ctx_skills: f32,
    pub ctx_system: f32,
    pub ctx_cache_hit: Option<f32>,
    /// 上下文浮层最近一次悬停时间，用于鼠标移开后延迟关闭
    pub ctx_popup_last: f64,
    /// 输入框正在进行 IME 组合输入（中文拼音未上屏），此时不能把 Enter 当发送
    pub ime_composing: bool,
    /// 最近一次 IME 组合事件的时间，用于兜底过期
    pub ime_at: f64,
    /// 输入框是否持有焦点（用于描边高亮，滞后一帧可接受）
    pub composer_focused: bool,
    pub model_name: String,
    pub input: String,
    /// 首页快捷入口点击后请求输入框焦点
    pub focus_input: bool,
    /// Ctrl+T 请求打开模型/思考强度弹层
    pub open_model_picker: bool,
    /// 模型/思考强度弹层当前是否打开（用于动画和点击外部关闭）
    pub model_picker_open: bool,
    pub search: String,
    /// 真实网关模式使用独立会话连接
    pub gateway_mode: bool,
    /// 侧栏搜索框展开状态
    pub show_search: bool,
    /// 新建项目/工作区的内联编辑器
    pub workspace_editor: bool,
    pub workspace_input: String,
    pub workspace_focus: bool,
    /// 新建工作区时选中的工作目录（必须存在；创建后写入配置并成为 Agent 根目录）
    pub workspace_dir_draft: Option<std::path::PathBuf>,
    /// 正在重命名的工作区：(原名, 输入草稿, 是否请求焦点)
    pub ws_rename: Option<(String, String, bool)>,
    /// 正在重命名的会话：(sessid, 输入草稿, 是否请求焦点)
    pub rename_session: Option<(String, String, bool)>,
    /// 正在编辑的旧消息：(第几条 user 消息, 原草稿)
    pub edit_turn: Option<(usize, String)>,
    /// 等待二次确认删除的工作区名
    pub ws_delete: Option<String>,
    /// 最近一次完成的执行用时(秒)
    pub last_elapsed: Option<u64>,
    /// 最近一次结束回合的完整汇总（时长 / Token / 缓存命中 / 推理速度）
    pub last_turn: Option<crate::events::TurnSummary>,
    /// 当前页面：对话 / 插件与技能
    pub page: Page,
    /// 当前弹窗
    pub modal: Option<Modal>,
    pub settings: SettingsState,
    pub skills: crate::ui::skills::SkillsState,
    /// 插件凭据需要人工处理时的弹窗内容（Key 缺失/过期）
    pub plugin_auth: Option<crate::plugins::AuthPrompt>,
    /// 插件中心当前页签：0=技能 1=插件
    pub plugins: crate::ui::plugins::PluginsState,
    /// 待发送附件(文件/图片,发送后进入用户消息)
    pub pending: Vec<PendingAttach>,
    outbox: Vec<InMsg>,
    /// 执行中发送的消息：排队等当前回合结束后自动发出
    pub queue: Vec<QueuedMsg>,
    /// 演示模式（截图核对用）：整份会话不落盘，避免假数据混进真实历史
    pub demo: bool,
    /// 输入卡面板的实测高度（上一帧量到的高度，下一帧沿用）
    pub composer_h: f32,
    /// 输入框本轮实际占用的滚动区高度（用于和下一帧预测值对账）
    pub composer_input_h: f32,
    /// 输入卡除输入框外的固定高度（面板边距/附件/底栏等），实测后缓存，
    /// 下一帧用「固定高度 + 实测文本换行高度」提前算出面板高度，避免滞后一帧的跳动。
    pub composer_overhead: Option<f32>,
    streaming: bool,
    running: usize,
    /// 正在执行完整回合的会话（含工具之间等待模型的间隙）
    turn_busy: std::collections::HashSet<String>,
    busy_since: Option<std::time::Instant>,
    last_event_at: Option<std::time::Instant>,
    auto_call: u64,
}

impl Model {
    /// seed_demo=false 时连接真实网关,侧栏从空开始
    pub fn new(seed_demo: bool) -> Self {
        let now = chrono::Local::now().timestamp().max(0) as u64;
        let settings = SettingsState::load();
        let model_name = if settings.model.is_empty() {
            "deepseek-chat".to_string()
        } else {
            settings.model.clone()
        };
        // 优先用网关同步的上下文上限；尚未同步时由聊天页回退到 200k
        let ctx_limit = settings.context_limit(&model_name);
        let mut m = Self {
            history_dirty: false,
            sessions: Vec::new(),
            active_sid: String::new(),
            transcripts: HashMap::new(),
            todo: Vec::new(),
            session_todos: HashMap::new(),
            session_usage: HashMap::new(),
            session_turn: HashMap::new(),
            texture_sid: String::new(),
            ctx_used: 0.0,
            ctx_limit,
            ctx_messages: 0.0,
            ctx_tools: 0.0,
            ctx_skills: 0.0,
            ctx_system: 0.0,
            ctx_cache_hit: None,
            ctx_popup_last: 0.0,
            ime_composing: false,
            ime_at: 0.0,
            composer_focused: false,
            model_name,
            input: String::new(),
            focus_input: false,
            open_model_picker: false,
            model_picker_open: false,
            search: String::new(),
            gateway_mode: !seed_demo,
            show_search: false,
            workspace_editor: false,
            workspace_input: String::new(),
            workspace_focus: false,
            workspace_dir_draft: None,
            ws_rename: None,
            rename_session: None,
            edit_turn: None,
            ws_delete: None,
            last_elapsed: None,
            last_turn: None,
            page: Page::Chat,
            modal: None,
            settings,
            skills: crate::ui::skills::SkillsState::new(),
            plugin_auth: None,
            plugins: crate::ui::plugins::PluginsState::new(),
            pending: Vec::new(),
            outbox: Vec::new(),
            queue: Vec::new(),
            demo: false,
            composer_h: 114.0,
            composer_input_h: 0.0,
            composer_overhead: None,
            streaming: false,
            running: 0,
            turn_busy: std::collections::HashSet::new(),
            busy_since: None,
            last_event_at: None,
            auto_call: 1,
        };
        if seed_demo {
            m.sessions = vec![
                Session {
                    sid: "a1f2".into(),
                    title: "修复购物车金额精度 #482".into(),
                    workspace: "demo-shop".into(),
                    created_at: now - 240,
                    done: false,
                },
                Session {
                    sid: "s-auth".into(),
                    title: "重构鉴权中间件".into(),
                    workspace: "demo-shop".into(),
                    created_at: now - 5 * 3600,
                    done: true,
                },
                Session {
                    sid: "s-doc".into(),
                    title: "生成 API 文档".into(),
                    workspace: "docs-site".into(),
                    created_at: now - 3600,
                    done: true,
                },
                Session {
                    sid: "s-week".into(),
                    title: "周报数据汇总".into(),
                    workspace: "ops".into(),
                    created_at: now - 9 * 3600,
                    done: true,
                },
            ];
            m.transcripts.insert("a1f2".to_string(), Vec::new());
            m.transcripts.insert(
                "s-auth".to_string(),
                static_transcript(
                    "src/auth/middleware.ts",
                    "已重构为可组合的中间件链,全量回归通过。",
                ),
            );
            m.transcripts.insert(
                "s-doc".to_string(),
                static_transcript(
                    "docs/api.md",
                    "已按 OpenAPI 规范生成接口文档,覆盖 32 个端点。",
                ),
            );
            m.transcripts.insert(
                "s-week".to_string(),
                static_transcript("data/weekly.xlsx", "已汇总本周提交与缺陷数据,报告已导出。"),
            );
            m.active_sid = "a1f2".into();
        } else {
            if let Some((sessions, transcripts, active)) = crate::history::load() {
                m.sessions = sessions;
                m.transcripts = transcripts;
                m.active_sid = active;
            }
            if m.sessions.is_empty() {
                m.new_task();
            }
        }
        m
    }

    pub fn active_session(&self) -> Option<&Session> {
        self.sessions.iter().find(|s| s.sid == self.active_sid)
    }

    pub fn transcript(&self) -> &[Item] {
        self.transcripts
            .get(&self.active_sid)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    pub fn steps(&self) -> usize {
        self.transcript()
            .iter()
            .filter(|i| matches!(i, Item::Tool(_)))
            .count()
    }

    /// 会话按工作区分组(保持出现顺序)
    pub fn groups(&self) -> Vec<(String, Vec<usize>)> {
        let mut order: Vec<String> = Vec::new();
        let mut map: HashMap<String, Vec<usize>> = HashMap::new();
        let filter = self.search.to_lowercase();
        for (i, s) in self.sessions.iter().enumerate() {
            if !filter.is_empty() && !s.title.to_lowercase().contains(&filter) {
                continue;
            }
            if !map.contains_key(&s.workspace) {
                order.push(s.workspace.clone());
            }
            map.entry(s.workspace.clone()).or_default().push(i);
        }
        order
            .into_iter()
            .filter_map(|k| map.remove(&k).map(|v| (k, v)))
            .collect()
    }

    fn touch_busy(&mut self) {
        if self.is_busy() && self.busy_since.is_none() {
            self.busy_since = Some(std::time::Instant::now());
        } else if !self.is_busy() {
            self.busy_since = None;
        }
        // 全局忙碌标志与逐会话状态必须同步：`is_busy()` 看全局（streaming/running/turn_busy），
        // 而界面按钮/抬头看 `active_busy()`。如果某个会话的回合已结束但别的会话
        // 还在执行、或者反过来（全局是 false 但当前会话 turn_busy 还在），
        // 就会留下「任务结束但按钮仍是停止态 / 抬头还在转」或「还在跑却显示发送」。
        // 这里统一以 `is_busy()` 为准做一次收口：全局不忙时清掉所有会话残留。
        if !self.is_busy() {
            self.turn_busy.clear();
            for list in self.transcripts.values_mut() {
                for item in list.iter_mut() {
                    match item {
                        Item::Ai(s) if !s.done => {
                            s.done = true;
                            s.typed = s.text.chars().count();
                        }
                        Item::Tool(t)
                            if matches!(t.state, ToolState::Pending | ToolState::Running) =>
                        {
                            t.state = ToolState::Err;
                            if t.meta.is_empty() {
                                t.meta = "已停止".into();
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    /// 回合结束时把仍显示为执行中的工具收尾，避免留下永久转圈
    fn finish_tools(&mut self, sid: &str) {
        if let Some(list) = self.transcripts.get_mut(sid) {
            for item in list.iter_mut() {
                if let Item::Tool(node) = item {
                    if node.state == ToolState::Running {
                        node.state = ToolState::Err;
                        node.meta = "已停止".into();
                    }
                }
            }
        }
    }

    fn finish_all_tools(&mut self) {
        for list in self.transcripts.values_mut() {
            for item in list.iter_mut() {
                if let Item::Tool(node) = item {
                    if node.state == ToolState::Running {
                        node.state = ToolState::Err;
                        node.meta = "已停止".into();
                    }
                }
            }
        }
    }

    /// 忙碌结束时记录本次执行耗时
    fn capture_elapsed(&mut self) {
        if self.running == 0 {
            if let Some(t) = self.busy_since {
                let s = t.elapsed().as_secs();
                if s > 0 {
                    self.last_elapsed = Some(s);
                }
            }
        }
    }

    pub fn busy_secs(&self) -> u64 {
        self.busy_since.map(|t| t.elapsed().as_secs()).unwrap_or(0)
    }

    /// 仅供演示钩子：填入一个已完成的回合汇总（结束行）。
    pub fn demo_done(&mut self, secs: u64, tokens: u64, cache_hit: Option<f32>, tps: Option<f32>) {
        let sum = crate::events::TurnSummary {
            secs,
            tokens,
            cache_hit,
            tps,
        };
        self.last_elapsed = Some(secs);
        self.last_turn = Some(sum.clone());
        let sid = self.active_sid.clone();
        self.session_turn.insert(sid, sum);
    }

    /// 仅供演示钩子：把当前会话标记为「执行中」并回拨计时起点。
    pub fn demo_busy(&mut self, secs: u64) {
        let sid = self.active_sid.clone();
        if sid.is_empty() {
            return;
        }
        self.turn_busy.insert(sid);
        self.busy_since = Some(std::time::Instant::now() - std::time::Duration::from_secs(secs));
    }

    pub fn ensure_session(&mut self, sid: &str) {
        if self.transcripts.contains_key(sid) {
            return;
        }
        if self.sessions.iter().all(|s| s.sid != sid) {
            self.sessions.insert(
                0,
                Session {
                    sid: sid.to_string(),
                    title: "新会话".into(),
                    workspace: "默认工作区".into(),
                    created_at: chrono::Local::now().timestamp().max(0) as u64,
                    done: false,
                },
            );
        }
        self.transcripts.entry(sid.to_string()).or_default();
    }

    pub fn new_task(&mut self) {
        self.new_task_in("默认工作区");
    }

    /// 会话是否还没有发过任何信息（含工具调用/流式回复）。
    pub fn session_is_empty(&self, sid: &str) -> bool {
        self.transcripts.get(sid).is_none_or(Vec::is_empty)
    }

    /// 在指定项目/工作区下新建会话；侧栏按 workspace 自动分组。
    /// 同一工作区已有空会话时直接切过去，并清掉多余空会话，避免连点 ＋ 建出大量空会话。
    pub fn new_task_in(&mut self, workspace: &str) {
        // 该工作区绑定过文件夹就切过去，后续工具调用与 Capy 挂载都用这个目录
        if let Some(dir) = crate::config::project_dir(workspace) {
            let _ = crate::agent::set_active_workspace(Some(&dir));
        }
        self.history_dirty = true;
        self.settings.clear_status();
        self.workspace_editor = false;
        self.workspace_input.clear();
        self.workspace_focus = false;
        self.model_picker_open = false;
        if let Some(sid) = self
            .sessions
            .iter()
            .find(|s| s.workspace == workspace && self.session_is_empty(&s.sid))
            .map(|s| s.sid.clone())
        {
            let extras: Vec<String> = self
                .sessions
                .iter()
                .filter(|s| {
                    s.workspace == workspace && s.sid != sid && self.session_is_empty(&s.sid)
                })
                .map(|s| s.sid.clone())
                .collect();
            for extra in extras {
                self.sessions.retain(|s| s.sid != extra);
                self.transcripts.remove(&extra);
                self.session_todos.remove(&extra);
                self.session_usage.remove(&extra);
                self.session_turn.remove(&extra);
            }
            self.switch_session(&sid);
            return;
        }
        let ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        let sid = format!("ui-{:x}-{:x}", ms, rand::random::<u32>());
        let title = "新会话".to_string();
        self.sessions.insert(
            0,
            Session {
                sid: sid.clone(),
                title,
                workspace: workspace.to_string(),
                created_at: chrono::Local::now().timestamp().max(0) as u64,
                done: false,
            },
        );
        self.transcripts.insert(sid.clone(), Vec::new());
        self.active_sid = sid;
        self.page = Page::Chat;
        self.release_inactive_textures();
        self.todo.clear();
        self.reset_ctx();
        self.last_turn = None;
        self.last_elapsed = None;
    }

    pub fn reset_ctx(&mut self) {
        self.session_usage.remove(&self.active_sid);
        self.show_ctx(CtxUsage::default());
    }

    fn restore_ctx(&mut self) {
        let info = self
            .session_usage
            .get(&self.active_sid)
            .cloned()
            .unwrap_or_default();
        self.show_ctx(info);
        let turn = self.session_turn.get(&self.active_sid).cloned();
        self.last_turn = turn.clone();
        self.last_elapsed = turn.map(|t| t.secs).filter(|s| *s >= 1);
    }

    fn show_ctx(&mut self, info: CtxUsage) {
        self.ctx_used = info.used;
        self.ctx_limit = if info.limit > 0.0 {
            info.limit
        } else {
            self.settings.context_limit(&self.model_name)
        };
        self.ctx_messages = info.messages;
        self.ctx_tools = info.tools;
        self.ctx_skills = info.skills;
        self.ctx_system = info.system;
        self.ctx_cache_hit = info.cache_hit;
    }

    /// 新建项目/工作区分类（必须绑定真实文件夹），并创建该分类下的第一个会话
    pub fn create_workspace(&mut self, name: &str, dir: &std::path::Path) -> bool {
        let name = name.trim();
        if name.is_empty() || !dir.is_dir() {
            return false;
        }
        let name: String = name.chars().take(32).collect();
        crate::config::set_project_dir(&name, dir);
        let _ = crate::agent::set_active_workspace(Some(dir));
        self.new_task_in(&name);
        true
    }

    /// 重命名工作区：改所有会话的分组名，并把目录映射一起搬走。
    /// 名字重复或为空时返回 false，由调用方提示。
    pub fn rename_workspace(&mut self, old: &str, new: &str) -> Result<(), String> {
        let new = new.trim();
        if new.is_empty() {
            return Err("名称不能为空".into());
        }
        if new == old {
            return Ok(());
        }
        if self.sessions.iter().any(|s| s.workspace == new) {
            return Err(format!("已有同名工作区「{new}」"));
        }
        for s in &mut self.sessions {
            if s.workspace == old {
                s.workspace = new.to_string();
            }
        }
        crate::config::rename_project_dir(old, new);
        self.history_dirty = true;
        Ok(())
    }

    /// 删除工作区：连同该分组下的会话一起删掉，目录映射一并清理
    /// （磁盘上的文件夹不动）。当前会话在里面时切到剩下的第一个会话。
    pub fn delete_workspace(&mut self, name: &str) {
        if self.is_busy() {
            return;
        }
        let sids: Vec<String> = self
            .sessions
            .iter()
            .filter(|s| s.workspace == name)
            .map(|s| s.sid.clone())
            .collect();
        for sid in &sids {
            self.transcripts.remove(sid);
            self.session_todos.remove(sid);
            self.session_usage.remove(sid);
        }
        self.sessions.retain(|s| s.workspace != name);
        crate::config::remove_project_dir(name);
        if sids.contains(&self.active_sid) {
            if let Some(first) = self.sessions.first() {
                let sid = first.sid.clone();
                self.switch_session(&sid);
            } else {
                self.new_task();
            }
        }
        self.history_dirty = true;
    }

    /// 给已有工作区重新指定目录（只影响该分组，会话不重建）
    pub fn set_workspace_dir(&mut self, name: &str, dir: &std::path::Path) {
        if !dir.is_dir() {
            return;
        }
        crate::config::set_project_dir(name, dir);
        let active_here = self
            .sessions
            .iter()
            .any(|s| s.sid == self.active_sid && s.workspace == name);
        if active_here {
            let _ = crate::agent::set_active_workspace(Some(dir));
        }
        self.history_dirty = true;
    }

    /// 编辑某条已发送的 user 消息：截断历史、退回输入框，用户改完再发。
    ///
    /// 回退会丢掉这条消息之后的所有往返（含工具结果），所以只在用户显式
    /// 点「编辑」时发生，不自动触发。
    pub fn begin_edit_turn(&mut self, index: usize) {
        if self.active_busy() {
            self.apply(Event::Sys {
                sid: self.active_sid.clone(),
                text: "执行中不能编辑历史消息".into(),
            });
            return;
        }
        let text = self
            .transcript()
            .iter()
            .filter_map(|i| match i {
                Item::User(u) => Some(u.text.clone()),
                _ => None,
            })
            .nth(index);
        let Some(text) = text else { return };
        self.edit_turn = Some((index, text.clone()));
        self.input = text;
        self.focus_input = true;
    }

    /// 撤回编辑状态（放弃改动）
    pub fn cancel_edit(&mut self) {
        self.edit_turn = None;
        self.input.clear();
    }

    /// 重命名会话标题：空名忽略，长度限制 32 字
    pub fn set_session_title(&mut self, sid: &str, title: &str) {
        let title: String = title.trim().chars().take(32).collect();
        if title.is_empty() {
            return;
        }
        if let Some(s) = self.sessions.iter_mut().find(|s| s.sid == sid) {
            s.title = title;
        }
        self.history_dirty = true;
    }

    /// 删除会话(含记录),必要时切换到剩余会话
    pub fn delete_session(&mut self, sid: &str) {
        if self.is_busy() {
            return;
        }
        self.sessions.retain(|s| s.sid != sid);
        self.transcripts.remove(sid);
        self.session_todos.remove(sid);
        self.session_usage.remove(sid);
        self.session_turn.remove(sid);
        if self.active_sid == sid {
            if let Some(first) = self.sessions.first() {
                self.active_sid = first.sid.clone();
                self.release_inactive_textures();
                self.todo = self
                    .session_todos
                    .get(&self.active_sid)
                    .cloned()
                    .unwrap_or_default();
                self.restore_ctx();
            } else {
                self.new_task();
            }
        }
        self.history_dirty = true;
    }

    pub fn apply(&mut self, ev: Event) {
        self.history_dirty = true;
        self.last_event_at = Some(std::time::Instant::now());
        match ev {
            Event::SessionStart {
                sid,
                model,
                workspace,
            } => {
                let existed = self.sessions.iter().any(|s| s.sid == sid);
                if !existed {
                    self.sessions.insert(
                        0,
                        Session {
                            sid: sid.clone(),
                            title: "新会话".into(),
                            workspace,
                            created_at: chrono::Local::now().timestamp().max(0) as u64,
                            done: false,
                        },
                    );
                }
                self.transcripts.entry(sid.clone()).or_default();
                self.active_sid = sid;
                self.release_inactive_textures();
                if !model.is_empty() {
                    self.model_name = model;
                }
                self.restore_ctx();
                self.todo = self
                    .session_todos
                    .get(&self.active_sid)
                    .cloned()
                    .unwrap_or_default();
                self.running = 0;
                self.streaming = false;
                self.touch_busy();
            }
            Event::MessageBegin { sid, role } => {
                self.ensure_session(&sid);
                let list = self.transcripts.entry(sid).or_default();
                match role {
                    Role::Assistant => {
                        list.push(Item::Ai(Stream {
                            text: String::new(),
                            done: false,
                            time: now_hhmm(),
                            typed: 0,
                            think: String::new(),
                        }));
                    }
                    Role::User => {
                        list.push(Item::User(UserMsg {
                            text: String::new(),
                            time: now_hhmm(),
                            images: Vec::new(),
                            files: Vec::new(),
                        }));
                    }
                }
                self.streaming = true;
                self.touch_busy();
            }
            Event::MessageReasoning { sid, text } => {
                self.ensure_session(&sid);
                if let Some(list) = self.transcripts.get_mut(&sid) {
                    // 推理内容挂在当前未完成的助手消息上；还没有就新建一条
                    let has_open = list
                        .iter()
                        .rev()
                        .any(|it| matches!(it, Item::Ai(st) if !st.done));
                    if !has_open {
                        list.push(Item::Ai(Stream {
                            text: String::new(),
                            done: false,
                            time: now_hhmm(),
                            typed: 0,
                            think: String::new(),
                        }));
                    }
                    for item in list.iter_mut().rev() {
                        if let Item::Ai(st) = item {
                            if !st.done {
                                st.think.push_str(&text);
                                break;
                            }
                        }
                    }
                }
                self.touch_busy();
            }
            Event::MessageDelta { sid, text } => {
                self.ensure_session(&sid);
                if let Some(list) = self.transcripts.get_mut(&sid) {
                    for item in list.iter_mut().rev() {
                        match item {
                            Item::Ai(st) if !st.done => {
                                st.text.push_str(&text);
                                st.typed = st.text.chars().count();
                                break;
                            }
                            Item::User(u) if u.text.is_empty() => {
                                u.text.push_str(&text);
                                break;
                            }
                            _ => {}
                        }
                    }
                }
                self.touch_busy();
            }
            Event::MessageEnd { sid } => {
                if let Some(list) = self.transcripts.get_mut(&sid) {
                    for item in list.iter_mut().rev() {
                        if let Item::Ai(st) = item {
                            if !st.done {
                                st.done = true;
                                st.typed = st.text.chars().count();
                                break;
                            }
                        }
                    }
                }
                self.capture_elapsed();
                self.streaming = false;
                self.touch_busy();
            }
            Event::MessageFinal { sid, text } => {
                self.ensure_session(&sid);
                if let Some(list) = self.transcripts.get_mut(&sid) {
                    let mut replaced = false;
                    for item in list.iter_mut().rev() {
                        if let Item::Ai(st) = item {
                            if !st.done {
                                // 单次返回(无 chunk)时用打字机呈现
                                let was_empty = st.text.trim().is_empty();
                                st.text = text.clone();
                                st.done = true;
                                st.typed = if was_empty {
                                    0
                                } else {
                                    st.text.chars().count()
                                };
                                replaced = true;
                                break;
                            }
                        }
                    }
                    if !replaced {
                        list.push(Item::Ai(Stream {
                            text,
                            done: true,
                            time: now_hhmm(),
                            typed: 0,
                            think: String::new(),
                        }));
                    }
                }
                self.capture_elapsed();
                self.streaming = false;
                self.touch_busy();
            }
            Event::MessageReplace { sid, text } => {
                self.ensure_session(&sid);
                if let Some(list) = self.transcripts.get_mut(&sid) {
                    if let Some(pos) = list.iter().rposition(|it| matches!(it, Item::Ai(_))) {
                        if text.trim().is_empty() {
                            // 整轮都是工具协议，没有可显示的正文：直接撤掉这条消息
                            list.remove(pos);
                        } else if let Item::Ai(st) = &mut list[pos] {
                            st.text = text;
                            st.typed = st.text.chars().count();
                            st.done = true;
                        }
                    }
                }
                self.touch_busy();
            }
            Event::ToolCall {
                sid,
                call,
                tool,
                meta,
                detail,
            } => {
                self.ensure_session(&sid);
                self.transcripts
                    .entry(sid)
                    .or_default()
                    .push(Item::Tool(ToolNode {
                        call,
                        tool,
                        meta,
                        detail,
                        state: ToolState::Running,
                        live: String::new(),
                    }));
                self.running += 1;
                self.touch_busy();
            }
            Event::ToolOutput { sid, call, chunk } => {
                if let Some(list) = self.transcripts.get_mut(&sid) {
                    for item in list.iter_mut().rev() {
                        if let Item::Tool(node) = item {
                            if node.call == call && node.state == ToolState::Running {
                                // 只留尾部：终端输出可能极长，超出部分截断，避免吃内存
                                node.live.push_str(&chunk);
                                const CAP: usize = 8 * 1024;
                                if node.live.len() > CAP {
                                    let cut = node.live.len() - CAP;
                                    let cut = node.live[cut..]
                                        .find('\n')
                                        .map(|i| cut + i + 1)
                                        .unwrap_or(cut);
                                    node.live.drain(..cut);
                                }
                                break;
                            }
                        }
                    }
                }
                self.touch_busy();
            }
            Event::ToolResult {
                sid,
                call,
                ok,
                meta,
                detail,
                diff,
            } => {
                if let Some(list) = self.transcripts.get_mut(&sid) {
                    let mut hit = false;
                    if !call.is_empty() {
                        for item in list.iter_mut().rev() {
                            if let Item::Tool(node) = item {
                                if node.call == call && node.state == ToolState::Running {
                                    node.state = if ok { ToolState::Ok } else { ToolState::Err };
                                    node.meta = meta.clone();
                                    node.detail = detail.clone();
                                    hit = true;
                                    break;
                                }
                            }
                        }
                    }
                    if !hit {
                        // 协议未提供关联 id:回填最近一个运行中的工具
                        for item in list.iter_mut().rev() {
                            if let Item::Tool(node) = item {
                                if node.state == ToolState::Running {
                                    node.state = if ok { ToolState::Ok } else { ToolState::Err };
                                    node.meta = meta.clone();
                                    node.detail = detail.clone();
                                    break;
                                }
                            }
                        }
                    }
                    if let Some(d) = diff {
                        list.push(Item::Diff(d));
                    }
                }
                self.running = self.running.saturating_sub(1);
                self.touch_busy();
            }
            Event::StateChange { sid, todo } => {
                self.session_todos.insert(sid.clone(), todo.clone());
                if sid == self.active_sid {
                    self.todo = todo;
                }
            }
            Event::CtxUsage { sid, info } => {
                self.session_usage.insert(sid.clone(), info.clone());
                if sid == self.active_sid {
                    self.show_ctx(info);
                }
            }
            Event::ContextCompacted {
                sid,
                dropped,
                freed,
            } => {
                // 压缩发生在服务端组装上下文之前，这里只把用量同步给 UI，
                // 并在对话里留一条系统提示，用户知道早期输出被折叠过。
                if sid == self.active_sid {
                    self.ctx_used = (self.ctx_used - freed as f32).max(0.0);
                }
                if let Some(info) = self.session_usage.get_mut(&sid) {
                    info.used = (info.used - freed as f32).max(0.0);
                }
                let _ = dropped;
            }
            Event::SessionDone {
                sid,
                ms,
                tokens,
                cache_hit,
                output_tokens,
                ..
            } => {
                if let Some(s) = self.sessions.iter_mut().find(|s| s.sid == sid) {
                    s.done = true;
                }
                self.finish_tools(&sid);
                self.turn_busy.remove(&sid);
                self.streaming = false;
                self.running = 0;
                // 结束行汇总：优先用事件里的精确耗时（ms），退回 busy_since 计时
                let secs = if ms > 0 {
                    ms.div_ceil(1000)
                } else {
                    self.busy_since.map(|t| t.elapsed().as_secs()).unwrap_or(0)
                };
                let tps = if output_tokens > 0 && ms > 0 {
                    Some(output_tokens as f32 / (ms as f32 / 1000.0))
                } else {
                    None
                };
                if secs > 0 {
                    let summary = crate::events::TurnSummary {
                        secs,
                        tokens,
                        cache_hit,
                        tps,
                    };
                    self.session_turn.insert(sid.clone(), summary.clone());
                    self.last_elapsed = Some(secs);
                    if sid == self.active_sid {
                        self.last_turn = Some(summary);
                    }
                }
                self.touch_busy();
            }
            Event::TurnState { sid, busy } => {
                if busy {
                    self.turn_busy.insert(sid);
                } else {
                    // 回合结束：不只是把工具收尾，还要保证这个会话的忙碌态、
                    // 流式态与全局计数都归零——否则「任务结束了，按钮还是停止态、
                    // 抬头还在转」。
                    self.finish_tools(&sid);
                    self.turn_busy.remove(&sid);
                    if let Some(list) = self.transcripts.get_mut(&sid) {
                        for item in list.iter_mut() {
                            match item {
                                Item::Ai(s) if !s.done => {
                                    s.done = true;
                                    s.typed = s.text.chars().count();
                                }
                                Item::Approval(a) if a.responded.is_none() => {
                                    a.responded = Some(false);
                                }
                                _ => {}
                            }
                        }
                    }
                    self.streaming = false;
                    self.running = 0;
                }
                self.touch_busy();
            }
            Event::ApprovalRequest {
                sid,
                request_id,
                action,
                reason,
            } => {
                self.ensure_session(&sid);
                self.transcripts
                    .entry(sid)
                    .or_default()
                    .push(Item::Approval(Approval {
                        request_id,
                        action,
                        reason,
                        responded: None,
                    }));
                self.touch_busy();
            }
            Event::Sys { sid, text } => {
                // 连接级消息(sid 为空)路由到当前会话;无会话则先建一个
                let target = if sid.is_empty() {
                    if self.active_sid.is_empty() {
                        self.new_task();
                    }
                    self.active_sid.clone()
                } else {
                    self.ensure_session(&sid);
                    sid
                };
                self.transcripts
                    .entry(target)
                    .or_default()
                    .push(Item::Sys(text.clone()));
                // 插件凭据失效（Key 过期/额度不足）时弹窗让用户当场解决，
                // 而不是在对话里留一句看不懂的 HTTP 报错。
                self.plugin_auth = crate::plugins::needs_auth(&self.model_name, &text);
            }
            Event::AuthExpired => {
                self.settings.clear_auth();
                self.settings.busy = false;
                self.settings.syncing_models = false;
                self.settings.status = "登录已失效，请重新配置 API Key".into();
                self.turn_busy.clear();
                self.streaming = false;
                self.running = 0;
                self.modal = Some(Modal::Settings);
                if self.active_sid.is_empty() {
                    self.new_task();
                }
                let sid = self.active_sid.clone();
                self.finish_tools(&sid);
                self.transcripts
                    .entry(sid)
                    .or_default()
                    .push(Item::Sys("登录已失效，请重新登录".into()));
                self.touch_busy();
            }
        }
    }

    pub fn is_busy(&self) -> bool {
        self.streaming || self.running > 0 || !self.turn_busy.is_empty()
    }

    /// 当前会话是否仍在执行(后台会话的忙碌状态不影响当前界面)
    pub fn active_busy(&self) -> bool {
        if self.turn_busy.contains(&self.active_sid) {
            return true;
        }
        let items = self.transcript();
        if items.iter().any(|i| match i {
            Item::Ai(s) => !s.done,
            Item::Tool(t) => matches!(t.state, ToolState::Pending | ToolState::Running),
            _ => false,
        }) {
            return true;
        }
        // 已发送、助手尚未产出内容时也视为执行中
        self.is_busy() && matches!(items.last(), Some(Item::User(_)))
    }

    /// 看门狗:忙碌但长时间无事件 → 判定应答超时并复位
    pub fn watchdog_tick(&mut self) {
        if !self.is_busy() {
            return;
        }
        let Some(last) = self.last_event_at else {
            return;
        };
        if last.elapsed().as_secs() > 320 {
            self.streaming = false;
            self.running = 0;
            self.turn_busy.clear();
            self.finish_all_tools();
            self.touch_busy();
            let sid = if self.active_sid.is_empty() {
                "default".to_string()
            } else {
                self.active_sid.clone()
            };
            self.transcripts
                .entry(sid)
                .or_default()
                .push(Item::Sys("响应超时,请重试".into()));
        }
    }

    /// 打字机是否仍在推进
    pub fn is_typing(&self) -> bool {
        self.transcripts.values().any(|list| {
            list.iter().any(
                |item| matches!(item, Item::Ai(s) if s.done && s.typed < s.text.chars().count()),
            )
        })
    }

    /// 推进打字机(约 6 字符/次,配合 100ms 刷新)
    pub fn tick(&mut self) {
        for list in self.transcripts.values_mut() {
            for item in list.iter_mut() {
                if let Item::Ai(st) = item {
                    let len = st.text.chars().count();
                    if st.done && st.typed < len {
                        st.typed = (st.typed + 6).min(len);
                    }
                }
            }
        }
    }

    pub fn user_submit(&mut self) {
        self.history_dirty = true;
        // 编辑态：先把历史回退到那条消息之前，再按普通流程发出新内容
        if let Some((index, _)) = self.edit_turn.take() {
            let sid = self.active_sid.clone();
            let text = self.input.trim().to_string();
            if !text.is_empty() {
                self.outbox.push(InMsg::Rewind {
                    sid: sid.clone(),
                    index,
                    text: text.clone(),
                });
                // UI 侧同样丢掉这条之后的内容，并把这条改成新文本
                if let Some(list) = self.transcripts.get_mut(&sid) {
                    let mut seen = 0usize;
                    let mut cut = None;
                    for (i, item) in list.iter().enumerate() {
                        if matches!(item, Item::User(_)) {
                            if seen == index {
                                cut = Some(i);
                                break;
                            }
                            seen += 1;
                        }
                    }
                    if let Some(cut) = cut {
                        list.truncate(cut);
                    }
                }
            }
        }
        // 当前回合未结束时允许发送：消息进队列，回合结束自动接着跑
        let queued = self.active_busy();
        let display = self.input.trim().to_string();
        // 附件:文件路径随消息带给 agent,图片同时进入气泡展示
        let mut sent = display.clone();
        let mut images = Vec::new();
        let mut files = Vec::new();
        for att in &self.pending {
            files.push(FileRef {
                path: att.path.clone(),
                name: att.name.clone(),
            });
            sent.push_str(&format!("\n@{}", att.path.display()));
            let ext = att
                .path
                .extension()
                .map(|e| e.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            let is_image = matches!(
                ext.as_str(),
                "png" | "jpg" | "jpeg" | "webp" | "bmp" | "gif"
            );
            if att.texture.is_some() || is_image {
                images.push(ImageAttachment {
                    texture: att.texture.clone(),
                    path: att.path.clone(),
                    name: att.name.clone(),
                    tried: att.texture.is_some(),
                });
            }
        }
        if !self.pending.is_empty() {
            sent.push_str(
                "\n（以上是附件文件的路径，已存放在工作区的 attachments/ 目录；需要时用 read_file 查看，不要臆测内容）",
            );
        }
        if display.is_empty() && self.pending.is_empty() {
            return;
        }
        // 走 Capy 通道时确保本机前置网关在线（幂等，失败不阻断本次提交，
        // 真正的连接错误会在回合里作为报错卡显示出来）
        crate::capy::ensure_for(&self.settings.model);
        if self.active_sid.is_empty() {
            self.new_task();
        }
        let sid0 = self.active_sid.clone();
        self.ensure_session(&sid0);
        let sid = self.active_sid.clone();
        let time = now_hhmm();
        if let Some(session) = self.sessions.iter_mut().find(|s| s.sid == sid) {
            if session.title == "新会话" {
                session.title = display.chars().take(32).collect();
            }
            // 侧栏显示最近活动时间；网关复用旧会话时避免仍显示多天前
            session.created_at = chrono::Local::now().timestamp().max(0) as u64;
            session.done = false;
        }
        self.transcripts
            .entry(sid.clone())
            .or_default()
            .push(Item::User(UserMsg {
                text: if display.is_empty() {
                    sent.clone()
                } else {
                    display
                },
                time,
                images,
                files,
            }));
        if queued {
            // 当前回合还在跑：先挂进队列，回合结束后由 `pump_queue()` 发出
            let item = self.transcripts.get(&sid).and_then(|l| l.last()).cloned();
            if let Some(Item::User(u)) = item {
                self.queue.push(QueuedMsg {
                    display: u.text,
                    sent,
                    images: u.images,
                    files: u.files,
                });
            }
        } else {
            self.outbox.push(InMsg::UserText { sid, text: sent });
        }
        self.texture_sid.clear();
        self.streaming = true;
        self.touch_busy();
        self.input.clear();
        self.pending.clear();
    }

    /// 回合结束后把队列里的下一条发出（一次一条，保持顺序）。
    pub fn pump_queue(&mut self) {
        if self.active_busy() {
            return;
        }
        if self.queue.is_empty() {
            return;
        }
        let next = self.queue.remove(0);
        let sid = self.active_sid.clone();
        self.outbox.push(InMsg::UserText {
            sid,
            text: next.sent,
        });
        self.streaming = true;
        self.touch_busy();
    }

    /// 添加附件：拷进工作区的 `attachments/`，模型按路径自行读取。
    ///
    /// 不设大小上限——附件只是文件，模型需要时用 read_file 按行读，
    /// 不需要的字节永远不进上下文；对大文件设上限反而挡住了合法用法。
    pub fn add_attachment(&mut self, ctx: &egui::Context, path: PathBuf) {
        let Ok(meta) = std::fs::metadata(&path) else {
            return;
        };
        if !meta.is_file() {
            self.apply(Event::Sys {
                sid: self.active_sid.clone(),
                text: "只能添加文件".into(),
            });
            return;
        }
        // 显示名 = 用户看到的原始文件名；落盘名加随机前缀避免重名覆盖
        let original = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| "附件".into());
        if self.pending.iter().any(|p| p.name == original) {
            self.apply(Event::Sys {
                sid: self.active_sid.clone(),
                text: format!("「{original}」已在待发送列表里"),
            });
            return;
        }
        let safe = original
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || matches!(c, '.' | '_' | '-') {
                    c
                } else {
                    '_'
                }
            })
            .collect::<String>();
        let dir = crate::agent::workspace().join("attachments");
        if std::fs::create_dir_all(&dir).is_err() {
            return;
        }
        let dest = dir.join(format!("{:x}-{safe}", rand::random::<u64>()));
        if std::fs::copy(&path, &dest).is_err() {
            return;
        }
        let texture = load_texture(ctx, &dest, &original);
        self.pending.push(PendingAttach {
            path: dest,
            name: original,
            texture,
        });
    }

    pub fn remove_attachment(&mut self, idx: usize) {
        if idx < self.pending.len() {
            self.pending.remove(idx);
        }
    }

    /// 只保留当前会话的图片纹理；切回会话时按路径懒加载。
    pub fn ensure_active_textures(&mut self, ctx: &egui::Context) {
        let sid = self.active_sid.clone();
        if sid.is_empty() || self.texture_sid == sid {
            return;
        }
        self.texture_sid = sid.clone();
        let Some(items) = self.transcripts.get_mut(&sid) else {
            return;
        };
        for item in items.iter_mut() {
            if let Item::User(msg) = item {
                for img in &mut msg.images {
                    if img.texture.is_none() && !img.tried {
                        img.tried = true;
                        if img.path.is_file() {
                            img.texture = load_texture(ctx, &img.path, &img.name);
                        }
                    }
                }
                // 重启后缩略图为空：按 files 里记录的图片路径补载
                for f in &msg.files {
                    if msg.images.iter().any(|i| i.path == f.path) {
                        continue;
                    }
                    if let Some(tex) = load_texture(ctx, &f.path, &f.name) {
                        msg.images.push(ImageAttachment {
                            texture: Some(tex),
                            path: f.path.clone(),
                            name: f.name.clone(),
                            tried: true,
                        });
                    }
                }
            }
        }
    }

    /// 切换会话时释放非当前会话的 GPU 纹理，避免图片跨会话累积。
    pub fn release_inactive_textures(&mut self) {
        for (sid, items) in self.transcripts.iter_mut() {
            if *sid == self.active_sid {
                continue;
            }
            for item in items.iter_mut() {
                if let Item::User(msg) = item {
                    for img in &mut msg.images {
                        img.texture = None;
                        img.tried = false;
                    }
                }
            }
        }
    }

    pub fn respond_approval(&mut self, request_id: &str, approved: bool) {
        let sid = self.active_sid.clone();
        if let Some(list) = self.transcripts.get_mut(&sid) {
            for item in list.iter_mut() {
                if let Item::Approval(a) = item {
                    if a.request_id == request_id && a.responded.is_none() {
                        a.responded = Some(approved);
                        break;
                    }
                }
            }
        }
        self.outbox.push(InMsg::Approval {
            sid,
            request_id: request_id.to_string(),
            approved,
        });
    }

    /// 停止当前会话的 Agent 回合（流式读取、工具批次或审批等待中均可）。
    pub fn cancel_active(&mut self) {
        if self.active_sid.is_empty() {
            return;
        }
        let sid = self.active_sid.clone();
        if let Some(list) = self.transcripts.get_mut(&sid) {
            for item in list.iter_mut() {
                match item {
                    Item::Approval(a) if a.responded.is_none() => a.responded = Some(false),
                    // 执行中的工具直接标成失败，界面上的转圈立刻停
                    Item::Tool(t) if matches!(t.state, ToolState::Pending | ToolState::Running) => {
                        t.state = ToolState::Err;
                        if t.meta.is_empty() {
                            t.meta = "已停止".into();
                        }
                    }
                    // 流式中的助手消息收尾，避免一直显示「正在输入」
                    Item::Ai(s) if !s.done => {
                        s.done = true;
                        s.typed = s.text.chars().count();
                    }
                    _ => {}
                }
            }
        }
        // 本地先复位：真正的停止要等后端在下个数据块返回时发现取消标记，
        // 若模型正在思考、迟迟不吐字，只靠后端会看起来「点了没反应」。
        self.turn_busy.remove(&sid);
        self.running = self.running.saturating_sub(1);
        self.streaming = false;
        self.settings.busy = false;
        self.outbox.push(InMsg::Cancel { sid });
    }

    pub fn drain_outbox(&mut self) -> Vec<InMsg> {
        std::mem::take(&mut self.outbox)
    }

    pub fn switch_session(&mut self, sid: &str) {
        // 会话所属工作区若绑定过文件夹，切过去；否则回落到默认目录
        let ws = self
            .sessions
            .iter()
            .find(|s| s.sid == sid)
            .map(|s| s.workspace.clone());
        match ws.as_deref().and_then(crate::config::project_dir) {
            Some(dir) => {
                let _ = crate::agent::set_active_workspace(Some(&dir));
            }
            None => {
                let _ = crate::agent::set_active_workspace(None);
            }
        }
        self.active_sid = sid.to_string();
        self.page = Page::Chat;
        self.model_picker_open = false;
        self.release_inactive_textures();
        // 切到已有历史的会话时，旧的「上次已处理 Ns」属于别的会话，先清掉，
        // 再由 restore_ctx 从 session_turn 恢复该会话自己的回合汇总。
        self.last_turn = None;
        self.last_elapsed = None;
        self.todo = self.session_todos.get(sid).cloned().unwrap_or_default();
        self.settings.clear_status();
        self.restore_ctx();
    }
}

#[cfg(test)]
#[allow(clippy::items_after_test_module)]
mod tests {
    use super::*;

    #[test]
    fn context_usage_isolated_and_restored_across_sessions() {
        // Model::new 会读设置并安装内置插件；只在独立进程的临时 HOME 中构造。
        const CHILD: &str = "CODING01_USAGE_TEST_CHILD";
        if std::env::var_os(CHILD).is_none() {
            let home =
                std::env::temp_dir().join(format!("01code-usage-{:x}", rand::random::<u64>()));
            std::fs::create_dir(&home).unwrap();
            let result = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "model::tests::context_usage_isolated_and_restored_across_sessions",
                    "--nocapture",
                ])
                .env(CHILD, "1")
                .env("CODING01_HOME", &home)
                .output();
            let _ = std::fs::remove_dir_all(home);
            let output = result.unwrap();
            assert!(
                output.status.success(),
                "{}\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            return;
        }
        let mut model = Model::new(true);
        model.settings.model_meta.insert(
            model.model_name.clone(),
            crate::settings::ModelMeta {
                ctx: 128_000,
                ..Default::default()
            },
        );
        let usage = |used, cache_hit| CtxUsage {
            used,
            messages: used * 0.5,
            tools: used * 0.2,
            skills: used * 0.1,
            system: used * 0.1,
            cache_hit,
            limit: 0.0,
        };
        model.apply(Event::CtxUsage {
            sid: "a1f2".into(),
            info: usage(100.0, Some(25.0)),
        });
        assert_eq!(model.ctx_limit, 128_000.0);
        model.apply(Event::CtxUsage {
            sid: "s-auth".into(),
            info: usage(200.0, None),
        });
        assert_eq!(model.ctx_used, 100.0);
        assert_eq!(model.ctx_cache_hit, Some(25.0));
        model.switch_session("s-auth");
        assert_eq!(model.ctx_used, 200.0);
        assert_eq!(model.ctx_cache_hit, None);
        assert_eq!(model.ctx_skills, 20.0);
        model.apply(Event::CtxUsage {
            sid: "a1f2".into(),
            info: usage(300.0, Some(50.0)),
        });
        assert_eq!(model.ctx_used, 200.0);
        model.switch_session("a1f2");
        assert_eq!(model.ctx_used, 300.0);
        assert_eq!(model.ctx_cache_hit, Some(50.0));
        assert_eq!(
            (
                model.ctx_messages,
                model.ctx_tools,
                model.ctx_skills,
                model.ctx_system
            ),
            (150.0, 60.0, 30.0, 30.0)
        );
        model.switch_session("s-doc");
        assert_eq!(model.ctx_used, 0.0);
        assert_eq!(model.ctx_cache_hit, None);
        model.new_task();
        assert_eq!(model.ctx_used, 0.0);
        model.apply(Event::SessionStart {
            sid: "s-auth".into(),
            model: String::new(),
            workspace: String::new(),
        });
        assert_eq!(model.ctx_used, 200.0);
        model.delete_session("s-auth");
        assert!(!model.session_usage.contains_key("s-auth"));
        assert_eq!(model.ctx_used, 0.0);
        model.switch_session("a1f2");
        assert_eq!(model.ctx_used, 300.0);
        model.reset_ctx();
        model.switch_session("s-doc");
        model.switch_session("a1f2");
        assert_eq!(model.ctx_used, 0.0);
    }

    /// 会话重命名与执行中排队：不发出去、不串会话。
    #[test]
    fn session_rename_and_queue_behave() {
        crate::agent::with_home("queue", |_home| {
            let mut model = Model::new(false);
            model.new_task();
            let sid = model.active_sid.clone();
            model.set_session_title(&sid, "  改过的标题  ");
            assert_eq!(
                model.sessions.iter().find(|s| s.sid == sid).unwrap().title,
                "改过的标题"
            );
            // 空标题忽略
            model.set_session_title(&sid, "   ");
            assert_eq!(
                model.sessions.iter().find(|s| s.sid == sid).unwrap().title,
                "改过的标题"
            );

            // 执行中发送：入队，不入 outbox
            model.demo_busy(0);
            model.input = "第二条".into();
            model.user_submit();
            assert_eq!(model.queue.len(), 1);
            assert!(model.drain_outbox().is_empty(), "执行中不应立即发出");
            // 回合结束后 pump 一次，发出一条，队列清空
            model.turn_busy.clear();
            model.streaming = false;
            model.running = 0;
            model.busy_since = None;
            assert!(!model.active_busy());
            model.pump_queue();
            assert!(model.queue.is_empty());
            assert_eq!(model.drain_outbox().len(), 1);
        });
    }

    /// 工作区重命名 / 删除：分组名、目录映射、当前会话都要跟着走。
    #[test]
    fn workspace_rename_and_delete_move_sessions_and_dirs() {
        crate::agent::with_home("ws-rw", |home| {
            let mut model = Model::new(false);
            let dir = home.join("proj");
            std::fs::create_dir_all(&dir).unwrap();
            model.create_workspace("旧名", &dir);
            let sid = model.active_sid.clone();
            assert_eq!(
                crate::config::project_dir("旧名").as_deref(),
                Some(dir.as_path())
            );

            // 重命名：会话分组与目录映射一起搬走，旧键不再存在
            model.rename_workspace("旧名", "新名").unwrap();
            assert!(model
                .sessions
                .iter()
                .any(|s| s.sid == sid && s.workspace == "新名"));
            assert_eq!(
                crate::config::project_dir("新名").as_deref(),
                Some(dir.as_path())
            );
            assert!(crate::config::project_dir("旧名").is_none());
            // 重名要拒绝，空名也要拒绝
            model.create_workspace("另一个", &dir);
            assert!(model.rename_workspace("新名", "另一个").is_err());
            assert!(model.rename_workspace("新名", "   ").is_err());

            // 删除：该分组下的会话一起清掉，目录映射也清掉
            model.rename_workspace("另一个", "待删").unwrap();
            let doomed = model
                .sessions
                .iter()
                .find(|s| s.workspace == "待删")
                .map(|s| s.sid.clone())
                .unwrap();
            model.switch_session(&doomed);
            model.delete_workspace("待删");
            assert!(!model.sessions.iter().any(|s| s.workspace == "待删"));
            assert!(!model.transcripts.contains_key(&doomed));
            assert!(crate::config::project_dir("待删").is_none());
            assert!(!model.active_sid.is_empty());
        });
    }

    #[test]
    fn new_task_reuses_single_empty_session_per_workspace() {
        let mut m = Model::new(true);
        let before = m.sessions.len();
        m.new_task_in("默认工作区");
        let first = m.active_sid.clone();
        let count = m.sessions.len();
        // 再点两次 ＋：不新增空会话，仍然停在同一个空会话上
        m.new_task_in("默认工作区");
        m.new_task_in("默认工作区");
        assert_eq!(m.sessions.len(), count, "空会话不应重复创建");
        assert_eq!(m.active_sid, first, "应复用已有空会话");
        assert_eq!(count, before + 1);
        // 发过消息后才会允许再建一个新会话
        m.transcripts
            .entry(first.clone())
            .or_default()
            .push(Item::User(UserMsg {
                text: "你好".into(),
                time: "10:00".into(),
                images: Vec::new(),
                files: Vec::new(),
            }));
        m.new_task_in("默认工作区");
        assert_eq!(m.sessions.len(), count + 1);
        assert_ne!(m.active_sid, first);
    }

    #[test]
    fn session_done_records_turn_summary_and_clears_busy() {
        let mut m = Model::new(true);
        m.new_task();
        let sid = m.active_sid.clone();
        m.turn_busy.insert(sid.clone());
        m.streaming = true;
        m.apply(Event::SessionDone {
            sid: sid.clone(),
            cost: String::new(),
            ms: 12_400,
            tokens: 1_284_000,
            cache_hit: Some(97.8),
            output_tokens: 500,
        });
        assert!(!m.active_busy(), "回合结束后不应再显示执行中");
        assert!(m.turn_busy.is_empty());
        let sum = m.last_turn.clone().expect("应记录回合汇总");
        assert_eq!(sum.secs, 13, "12.4s 向上取整到 13s");
        assert_eq!(sum.tokens, 1_284_000);
        assert_eq!(sum.cache_hit, Some(97.8));
        let tps = sum.tps.expect("应有速度");
        assert!((tps - 500.0 / 12.4).abs() < 0.1, "tps={tps}");
        // 换成另一个会话再切回来，汇总要跟着会话走
        // 当前会话已有内容，新建才会真正切到一个新的空会话
        m.transcripts
            .entry(sid.clone())
            .or_default()
            .push(Item::User(UserMsg {
                text: "你好".into(),
                time: "10:00".into(),
                images: Vec::new(),
                files: Vec::new(),
            }));
        m.new_task();
        assert!(m.last_turn.is_none(), "新会话不应继承上一个会话的汇总");
        m.switch_session(&sid);
        assert_eq!(m.last_turn.map(|t| t.tokens), Some(1_284_000));
    }

    #[test]
    fn turn_state_busy_false_finishes_tools_and_ai() {
        let mut m = Model::new(true);
        m.new_task();
        let sid = m.active_sid.clone();
        m.turn_busy.insert(sid.clone());
        m.transcripts.entry(sid.clone()).or_default().extend([
            Item::Tool(crate::model::ToolNode {
                call: "c1".into(),
                tool: "run_command".into(),
                meta: String::new(),
                detail: String::new(),
                state: ToolState::Running,
                live: String::new(),
            }),
            Item::Ai(Stream {
                text: "半截".into(),
                done: false,
                time: String::new(),
                typed: 0,
                think: String::new(),
            }),
        ]);
        assert!(m.active_busy());
        m.apply(Event::TurnState { sid, busy: false });
        assert!(!m.active_busy(), "TurnState(false) 后必须收口忙碌态");
        assert!(!m.is_busy());
    }
}

fn load_texture(ctx: &egui::Context, path: &std::path::Path, name: &str) -> Option<TextureHandle> {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if !matches!(
        ext.as_str(),
        "png" | "jpg" | "jpeg" | "webp" | "bmp" | "gif"
    ) {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    let img = image::load_from_memory(&bytes).ok()?;
    let rgba = img.thumbnail(1024, 1024).to_rgba8();
    let (w, h) = rgba.dimensions();
    if w == 0 || h == 0 {
        return None;
    }
    let color = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], rgba.as_raw());
    Some(ctx.load_texture(
        format!("att_{}_{}x{}", name, w, h),
        color,
        egui::TextureOptions::LINEAR,
    ))
}

fn static_transcript(file: &str, reply: &str) -> Vec<Item> {
    let text = format!("{} ✓", reply);
    vec![
        Item::User(UserMsg {
            text: format!("请处理 {}", file),
            time: "10:20".into(),
            images: Vec::new(),
            files: Vec::new(),
        }),
        Item::Ai(Stream {
            typed: text.chars().count(),
            text,
            done: true,
            time: "10:20".into(),
            think: String::new(),
        }),
        Item::Tool(ToolNode {
            call: "st-1".into(),
            tool: "shell".into(),
            meta: "pnpm test · all passed".into(),
            detail: "exit 0\n12 tests passed".into(),
            state: ToolState::Ok,
            live: String::new(),
        }),
    ]
}
