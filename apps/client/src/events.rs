//! 统一事件模型 — 内置 Agent 桥 / 模拟器 → 01 UI 事件
#![allow(dead_code)]

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Role {
    User,
    Assistant,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TodoState {
    Pending,
    Running,
    Done,
}

#[derive(Clone, Debug)]
pub struct TodoItem {
    pub title: String,
    pub state: TodoState,
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Diff {
    pub removed: Vec<String>,
    pub added: Vec<String>,
}

/// 一次回合结束时的汇总：耗时、Token、缓存命中、推理速度（结束行展示用）。
#[derive(Clone, Debug, Default)]
pub struct TurnSummary {
    /// 本回合耗时（秒，至少 1 才算有效；0 表示未记录）
    pub secs: u64,
    /// 本回合消耗的 token 总数（输入 + 输出）
    pub tokens: u64,
    /// 缓存命中率（百分比）；未上报为 None
    pub cache_hit: Option<f32>,
    /// 本回合生成 token / 秒（推理速度）；算不出来为 None
    pub tps: Option<f32>,
}

/// 最近一次模型请求的上下文：总量来自网关输入 usage，分类为本地 token 估算。
#[derive(Clone, Debug, Default)]
pub struct CtxUsage {
    pub used: f32,
    pub limit: f32,
    pub messages: f32,
    pub tools: f32,
    pub skills: f32,
    pub system: f32,
    /// 本次请求的缓存输入 token / 输入 token（百分比）；None 表示未上报或分母为 0。
    pub cache_hit: Option<f32>,
}

#[derive(Clone, Debug)]
pub enum Event {
    /// 客户端本地新建会话
    SessionStart {
        sid: String,
        model: String,
        workspace: String,
    },
    MessageBegin {
        sid: String,
        role: Role,
    },
    /// 流式增量
    MessageDelta {
        sid: String,
        text: String,
    },
    /// 推理内容的流式增量（DeepSeek 的 reasoning_content、GLM 的 reasoning 等），
    /// 与正文分开累计，在正文上方的折叠块里展示。
    MessageReasoning {
        sid: String,
        text: String,
    },
    /// 流式结束
    MessageEnd {
        sid: String,
    },
    /// 以最终文本替换打开的流(单次返回)
    MessageFinal {
        sid: String,
        text: String,
    },
    /// 修正已经流式显示的助手消息：文本协议工具调用解析后，用它把原始 JSON/标签替换成正文。
    /// `text` 为空时移除该条消息。
    MessageReplace {
        sid: String,
        text: String,
    },
    ToolCall {
        sid: String,
        call: String,
        tool: String,
        meta: String,
        /// 展开后展示的完整参数
        detail: String,
    },
    /// 长任务的实时输出（目前用于命令终端）：执行过程中不断追加到工具详情里，
    /// UI 侧就能像终端一样边跑边看，而不必等进程退出。
    ToolOutput {
        sid: String,
        call: String,
        /// 本次新增的输出片段（stdout/stderr 已按到达顺序合并）
        chunk: String,
    },
    ToolResult {
        sid: String,
        call: String,
        ok: bool,
        meta: String,
        /// 展开后展示的工具输出/错误
        detail: String,
        diff: Option<Diff>,
    },
    StateChange {
        sid: String,
        todo: Vec<TodoItem>,
    },
    CtxUsage {
        sid: String,
        info: CtxUsage,
    },
    /// 上下文接近上限时自动压缩：把较早的工具输出折叠成一行摘要。
    /// `dropped` 是折叠掉的工具结果条数，`freed` 是估算省下的 token。
    ContextCompacted {
        sid: String,
        dropped: usize,
        freed: u64,
    },
    SessionDone {
        sid: String,
        cost: String,
        ms: u64,
        /// 本回合累计消耗的 token 总数（输入 + 输出，按模型每次请求的 usage 累加）
        tokens: u64,
        /// 本回合缓存命中的输入 token / 输入 token（百分比）；未上报为 None
        cache_hit: Option<f32>,
        /// 本回合生成的 token 数（用于算推理速度）
        output_tokens: u64,
    },
    /// 整个回合是否仍在执行（工具之间等待模型时也保持忙碌）
    TurnState {
        sid: String,
        busy: bool,
    },
    ApprovalRequest {
        sid: String,
        request_id: String,
        action: String,
        reason: String,
    },
    /// 系统级状态(模型错误 / 网络错误 / 审批拒绝等)
    Sys {
        sid: String,
        text: String,
    },
    /// 系统凭据失效，需要重新网页登录
    AuthExpired,
}
