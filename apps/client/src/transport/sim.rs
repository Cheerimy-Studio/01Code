//! 内置会话模拟器 — 网关不可用时的本地演示替身(CODING01_SIM=1 强制)

use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::{InMsg, Transport};
use crate::events::{CtxUsage, Diff, Event, Role, TodoItem, TodoState};

pub struct Sim {
    rx: Receiver<Event>,
    tx: Sender<Event>,
}

impl Sim {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        {
            let tx = tx.clone();
            thread::spawn(move || canned_main(tx));
        }
        Self { rx, tx }
    }
}

impl Transport for Sim {
    fn poll(&mut self) -> Vec<Event> {
        let mut out = Vec::new();
        while let Ok(ev) = self.rx.try_recv() {
            out.push(ev);
        }
        out
    }

    fn send(&mut self, msg: InMsg) {
        match msg {
            InMsg::UserText { sid, text } => {
                let tx = self.tx.clone();
                thread::spawn(move || {
                    tx.send(Event::TurnState {
                        sid: sid.clone(),
                        busy: true,
                    })
                    .ok();
                    canned_reply(tx.clone(), sid.clone(), text);
                    tx.send(Event::TurnState { sid, busy: false }).ok();
                });
            }
            InMsg::Approval { .. } => {}
            InMsg::Cancel { .. } => {}
            // 演示用模拟器没有历史，回退不产生可见效果
            InMsg::Rewind { .. } => {}
        }
    }
}

fn stream_text(tx: &Sender<Event>, sid: &str, text: &str) {
    tx.send(Event::MessageBegin {
        sid: sid.into(),
        role: Role::Assistant,
    })
    .ok();
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let end = (i + 6).min(chars.len());
        let chunk: String = chars[i..end].iter().collect();
        thread::sleep(Duration::from_millis(40));
        tx.send(Event::MessageDelta {
            sid: sid.into(),
            text: chunk,
        })
        .ok();
        i = end;
    }
    tx.send(Event::MessageEnd { sid: sid.into() }).ok();
}

fn tool(
    tx: &Sender<Event>,
    sid: &str,
    call: &str,
    tool: &str,
    meta: &str,
    ms: u64,
    diff: Option<Diff>,
) {
    tx.send(Event::ToolCall {
        sid: sid.into(),
        call: call.into(),
        tool: tool.into(),
        meta: String::new(),
        detail: String::new(),
    })
    .ok();
    thread::sleep(Duration::from_millis(ms));
    tx.send(Event::ToolResult {
        sid: sid.into(),
        call: call.into(),
        ok: true,
        meta: meta.into(),
        detail: meta.into(),
        diff,
    })
    .ok();
}

fn canned_main(tx: Sender<Event>) {
    thread::sleep(Duration::from_millis(400));
    let sid = "a1f2";
    tx.send(Event::SessionStart {
        sid: sid.into(),
        model: "deepseek-chat".into(),
        workspace: "demo-shop".into(),
    })
    .ok();
    tx.send(ctx_usage(sid, 41_000.0)).ok();
    // 先呈现用户消息，保证演示会话有完整上下文
    tx.send(Event::MessageBegin {
        sid: sid.into(),
        role: Role::User,
    })
    .ok();
    tx.send(Event::MessageDelta {
        sid: sid.into(),
        text: "修复购物车金额精度问题，并补上回归测试。".into(),
    })
    .ok();
    tx.send(Event::MessageEnd { sid: sid.into() }).ok();
    thread::sleep(Duration::from_millis(500));
    stream_text(
        &tx,
        sid,
        "已定位:cart.ts 使用浮点累加,方案:改为以「分」为单位的整数运算,展示层再转换。执行中 ↓",
    );
    tx.send(Event::StateChange {
        sid: sid.into(),
        todo: vec![
            TodoItem {
                title: "定位浮点累加根因".into(),
                state: TodoState::Done,
            },
            TodoItem {
                title: "改为整数「分」运算".into(),
                state: TodoState::Done,
            },
            TodoItem {
                title: "补充单元测试".into(),
                state: TodoState::Done,
            },
            TodoItem {
                title: "lint 校验".into(),
                state: TodoState::Running,
            },
            TodoItem {
                title: "生成变更说明 commit".into(),
                state: TodoState::Pending,
            },
        ],
    })
    .ok();
    tool(
        &tx,
        sid,
        "c01",
        "search",
        "cart · 3 处命中 · 0.4s",
        700,
        None,
    );
    tool(
        &tx,
        sid,
        "c02",
        "read",
        "src/cart/cart.ts · L120-L168",
        500,
        None,
    );
    tool(
        &tx,
        sid,
        "c03",
        "edit",
        "cart.ts(+6 −2)",
        800,
        Some(Diff {
            removed: vec!["total += price * qty;".into()],
            added: vec![
                "const cents = Math.round(price * 100) * qty;".into(),
                "total = cents / 100;".into(),
            ],
        }),
    );
    tx.send(ctx_usage(sid, 128_000.0)).ok();
    tool(
        &tx,
        sid,
        "c04",
        "shell",
        "pnpm vitest run cart · 12 passed · 1.8s",
        1300,
        None,
    );
    tool(
        &tx,
        sid,
        "c05",
        "shell",
        "pnpm lint --fix · 0 warnings",
        1500,
        None,
    );
    stream_text(
        &tx,
        sid,
        "修复完成,测试全部通过;可以生成 commit 提交本次变更。",
    );
    tx.send(ctx_usage(sid, 133_000.0)).ok();
    tx.send(Event::SessionDone {
        sid: sid.into(),
        cost: "¥0.03".into(),
        ms: 4200,
        tokens: 142_000,
        cache_hit: Some(97.8),
        output_tokens: 1_200,
    })
    .ok();
}

fn canned_reply(tx: Sender<Event>, sid: String, text: String) {
    thread::sleep(Duration::from_millis(300));
    let short: String = text.chars().take(18).collect();
    stream_text(
        &tx,
        &sid,
        &format!("收到:「{}」。我先梳理影响面,再动手。", short),
    );
    tool(
        &tx,
        &sid,
        "r1",
        "read",
        "src/cart/cart.ts · 全文",
        500,
        None,
    );
    stream_text(&tx, &sid, "已确认相关实现,继续按计划执行中。");
    tx.send(ctx_usage(&sid, 136_000.0)).ok();
}

fn ctx_usage(sid: &str, used: f32) -> Event {
    let messages = used * 0.72;
    let tools = used * 0.14;
    let skills = used * 0.06;
    let system = used * 0.05;
    Event::CtxUsage {
        sid: sid.to_string(),
        info: CtxUsage {
            used,
            limit: 200_000.0,
            messages,
            tools,
            skills,
            system,
            cache_hit: Some(97.8),
        },
    }
}

#[allow(unused)]
fn _now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
