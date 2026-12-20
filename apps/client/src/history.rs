use crate::model::{Item, Session};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs::File,
    io::BufReader,
    path::Path,
    sync::{
        mpsc::{sync_channel, SyncSender},
        OnceLock,
    },
};

const MAX_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Deserialize)]
struct History {
    sessions: Vec<Session>,
    transcripts: HashMap<String, Vec<Item>>,
    active: String,
}

#[derive(Deserialize)]
#[allow(dead_code)]
struct HistoryCheck {
    sessions: serde::de::IgnoredAny,
    transcripts: serde::de::IgnoredAny,
    active: serde::de::IgnoredAny,
}

/// 序列化时只借用现有会话/记录，避免每 5 秒把整份历史克隆成 Value。
#[derive(Serialize)]
struct HistoryRef<'a> {
    sessions: Vec<&'a Session>,
    transcripts: HashMap<&'a str, &'a Vec<Item>>,
    active: &'a str,
}

fn read_history(path: &Path) -> Option<History> {
    let f = File::open(path).ok()?;
    if f.metadata().ok()?.len() > MAX_BYTES {
        return None;
    }
    serde_json::from_reader(BufReader::new(f)).ok()
}

type Loaded = (Vec<Session>, HashMap<String, Vec<Item>>, String);

pub fn load() -> Option<Loaded> {
    let dir = crate::config::data_dir();
    // 主文件损坏时回退到上一次有效快照，避免误判为空历史后覆盖
    let mut h = read_history(&dir.join("history.json"))
        .or_else(|| read_history(&dir.join("history.json.bak")))?;
    h.sessions.truncate(100);
    // 清理历史遗留的演示会话：早期版本的截图钩子会把假数据写进 history.json，
    // 表现就是「每次打开都有一条已执行的任务」。按内容特征识别后丢弃。
    let demo_sids: Vec<String> = h
        .transcripts
        .iter()
        .filter(|(_, items)| {
            let user = items.iter().find_map(|i| match i {
                Item::User(u) => Some(u.text.as_str()),
                _ => None,
            });
            let tool = items.iter().find_map(|i| match i {
                Item::Tool(t) => Some(t.call.as_str()),
                _ => None,
            });
            matches!(user, Some("整理一下项目结构并跑一遍构建"))
                && matches!(tool, Some(c) if c.starts_with("tool-ui-"))
        })
        .map(|(sid, _)| sid.clone())
        .collect();
    if !demo_sids.is_empty() {
        h.sessions.retain(|s| !demo_sids.contains(&s.sid));
        for sid in &demo_sids {
            h.transcripts.remove(sid);
        }
        if demo_sids.contains(&h.active) {
            h.active = h
                .sessions
                .first()
                .map(|s| s.sid.clone())
                .unwrap_or_default();
        }
    }
    h.transcripts
        .retain(|id, _| h.sessions.iter().any(|s| &s.sid == id));
    for items in h.transcripts.values_mut() {
        for item in items {
            match item {
                Item::Ai(s) => {
                    s.done = true;
                    s.typed = s.text.chars().count();
                }
                Item::Approval(a) if a.responded.is_none() => a.responded = Some(false),
                _ => {}
            }
        }
    }
    if !h.sessions.iter().any(|s| s.sid == h.active) {
        h.active = h.sessions.first()?.sid.clone();
    }
    Some((h.sessions, h.transcripts, h.active))
}

fn serialize(model: &crate::model::Model) -> Option<Vec<u8>> {
    let sessions: Vec<&Session> = model.sessions.iter().take(100).collect();
    let transcripts: HashMap<&str, &Vec<Item>> = sessions
        .iter()
        .filter_map(|s| {
            model
                .transcripts
                .get(&s.sid)
                .map(|items| (s.sid.as_str(), items))
        })
        .collect();
    let bytes = serde_json::to_vec(&HistoryRef {
        sessions,
        transcripts,
        active: &model.active_sid,
    })
    .ok()?;
    (bytes.len() as u64 <= MAX_BYTES).then_some(bytes)
}

fn write_bytes(path: &Path, bytes: &[u8]) {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = LOCK.lock().unwrap();
    // 只把可解析的上一版留作备份，防止损坏文件覆盖掉最后的有效历史
    if let Ok(meta) = std::fs::metadata(path) {
        if meta.len() <= MAX_BYTES {
            if let Ok(f) = File::open(path) {
                if serde_json::from_reader::<_, HistoryCheck>(BufReader::new(f)).is_ok() {
                    let _ = std::fs::copy(path, path.with_file_name("history.json.bak"));
                }
            }
        }
    }
    let _ = crate::config::private_write_bytes(path, bytes);
}

fn sender() -> &'static SyncSender<Vec<u8>> {
    static S: OnceLock<SyncSender<Vec<u8>>> = OnceLock::new();
    S.get_or_init(|| {
        let (tx, rx) = sync_channel::<Vec<u8>>(1);
        let path = crate::config::data_dir().join("history.json");
        std::thread::spawn(move || {
            while let Ok(bytes) = rx.recv() {
                write_bytes(&path, &bytes);
            }
        });
        tx
    })
}

pub fn save(model: &mut crate::model::Model) {
    // 演示会话（截图核对用）永不落盘：否则下次启动会看到一条假执行记录
    if model.demo {
        model.history_dirty = false;
        return;
    }
    if model.gateway_mode && model.history_dirty {
        if let Some(bytes) = serialize(model) {
            if sender().try_send(bytes).is_ok() {
                model.history_dirty = false;
            }
        }
    }
}

pub fn flush(model: &crate::model::Model) {
    if model.demo {
        return;
    }
    if model.gateway_mode {
        if let Some(bytes) = serialize(model) {
            write_bytes(&crate::config::data_dir().join("history.json"), &bytes);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_stores_text_without_textures() {
        let item = Item::User(crate::model::UserMsg {
            text: "hello".into(),
            time: "12:00".into(),
            images: Vec::new(),
            files: Vec::new(),
        });
        let value = serde_json::to_value(&item).unwrap();
        let restored: Item = serde_json::from_value(value).unwrap();
        assert!(matches!(restored,Item::User(m) if m.text=="hello"&&m.images.is_empty()));
    }
    #[test]
    fn real_sessions_do_not_reset_history() {
        let mut m = crate::model::Model::new(false);
        m.new_task();
        let a = m.active_sid.clone();
        m.input = "first".into();
        m.user_submit();
        m.new_task();
        let b = m.active_sid.clone();
        assert_ne!(a, b);
        assert!(!m.transcripts[&a].is_empty());
        m.input = "second".into();
        m.user_submit();
        assert_eq!(m.active_sid, b);
        assert_eq!(m.drain_outbox().len(), 2);
    }

    #[test]
    #[ignore]
    fn history_bytes_roundtrip() {
        let old = std::env::var_os("CODING01_HOME");
        let home = std::env::temp_dir().join(format!("01code-history-{}", std::process::id()));
        std::env::set_var("CODING01_HOME", &home);
        let mut m = crate::model::Model::new(false);
        m.new_task();
        m.input = "hello history".into();
        m.user_submit();
        flush(&m);
        let (sessions, transcripts, active) = load().expect("history load");
        assert!(!sessions.is_empty());
        assert!(transcripts
            .values()
            .flatten()
            .any(|item| matches!(item, Item::User(u) if u.text.contains("hello history"))));
        assert!(sessions.iter().any(|s| s.sid == active));
        match old {
            Some(v) => std::env::set_var("CODING01_HOME", v),
            None => std::env::remove_var("CODING01_HOME"),
        }
        let _ = std::fs::remove_dir_all(&home);
    }
}
