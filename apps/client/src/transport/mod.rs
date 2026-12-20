//! 传输层抽象:内置 Agent 桥与本地模拟器(开发期替身)

pub mod sim;

use crate::events::Event;

pub enum InMsg {
    UserText {
        sid: String,
        text: String,
    },
    Approval {
        sid: String,
        request_id: String,
        approved: bool,
    },
    Cancel {
        sid: String,
    },
    /// 编辑/回退：把历史截断到第 `index` 条 user 消息之前，再换成 `text`
    Rewind {
        sid: String,
        index: usize,
        text: String,
    },
}

pub trait Transport: Send {
    /// 非阻塞拉取一批事件
    fn poll(&mut self) -> Vec<Event>;
    /// 发送用户输入 / 审批响应
    fn send(&mut self, msg: InMsg);
}
