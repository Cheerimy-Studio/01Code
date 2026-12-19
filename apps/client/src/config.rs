use serde_json::{json, Value};
use std::path::PathBuf;
/// 思考强度等级 → 模型接口的 reasoning_effort
pub fn thinking_effort(level: u64) -> &'static str {
    match level {
        0 => "minimal",
        1 => "low",
        2 => "medium",
        3 => "high",
        _ => "xhigh",
    }
}
pub fn thinking_label(level: u64) -> &'static str {
    match level {
        0 => "最低",
        1 => "低",
        2 => "中",
        3 => "高",
        _ => "最高",
    }
}
/// 系统提示词风格：0=标准协议版，1=模拟协议版。
/// 模拟协议版把工具调用包装成沙盒里的动作标签（`<game_action>`），
/// 降低强对齐网页端模型对「工具/文件操作」的拒答率。
pub fn prompt_mode() -> u8 {
    read()["prompt_mode"]
        .as_u64()
        .map(|v| v.min(1) as u8)
        .unwrap_or(0)
}
/// 系统级数据目录：软件目录不可写（例如装在 Program Files）时的兜底。
fn system_data_dir() -> PathBuf {
    if let Some(p) = std::env::var_os("APPDATA") {
        return PathBuf::from(p).join("01Code");
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    #[cfg(target_os = "macos")]
    {
        return home.join("Library/Application Support/01Code");
    }
    #[cfg(not(target_os = "macos"))]
    {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".local/share"))
            .join("01Code")
    }
}

/// 数据目录：默认在软件目录下的 `data/`，配置、历史、会话、记忆都在这里，
/// 整个文件夹跟着安装目录走（拷走即迁移）。软件目录不可写时回退系统数据目录。
/// `CODING01_HOME` 显式指定时优先——测试与联调靠它隔离。
pub fn data_dir() -> PathBuf {
    if let Some(p) = std::env::var_os("CODING01_HOME") {
        return p.into();
    }
    if let Some(p) = CACHED.get() {
        return p.clone();
    }
    let local = app_dir().join("data");
    let dir = if writable(&local) {
        local
    } else {
        system_data_dir()
    };
    // 只缓存「真正落定」的值。测试里各用例会轮流改 `CODING01_HOME`，
    // 上面两个分支都已经在变量分支直接返回，所以缓存不会串用例；
    // 用 OnceLock 是为了避免每帧重复探测可写性。
    CACHED.get_or_init(|| dir).clone()
}

static CACHED: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// 目录可写性探测：建目录 + 写一个探针文件。只在首次确定数据目录时调用。
fn writable(dir: &std::path::Path) -> bool {
    if std::fs::create_dir_all(dir).is_err() {
        return false;
    }
    let probe = dir.join(".writable");
    let ok = std::fs::write(&probe, b"1").is_ok();
    let _ = std::fs::remove_file(&probe);
    ok
}

/// 程序所在目录（01Code 可执行文件旁边）。`plugins/`、`skills/`、`fai/`、
/// `clash/`、`data/` 都放在这里，随安装目录一起移动。
pub fn app_dir() -> PathBuf {
    static C: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    C.get_or_init(|| {
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(PathBuf::from))
            .unwrap_or_else(system_data_dir)
    })
    .clone()
}

/// 旧版本把数据写在系统数据目录；改到软件目录后做一次性搬迁，
/// 让登录状态、账户与历史不丢。
pub fn migrate_legacy() {
    // 测试与自定义目录不参与搬迁
    if std::env::var_os("CODING01_HOME").is_some() {
        return;
    }
    let new = data_dir();
    let old = system_data_dir();
    if new == old || new.join("config.json").exists() || !old.join("config.json").is_file() {
        return;
    }
    let _ = std::fs::create_dir_all(&new);
    for f in [
        "config.json",
        "history.json",
        "agent-history.json",
        "ads.json",
    ] {
        let from = old.join(f);
        if from.is_file() {
            let _ = std::fs::copy(&from, new.join(f));
        }
    }
    copy_tree(&old.join("memory"), &new.join("memory"), 0);
}

fn copy_tree(from: &std::path::Path, to: &std::path::Path, depth: u8) {
    if depth > 3 || !from.is_dir() {
        return;
    }
    let _ = std::fs::create_dir_all(to);
    let Ok(rd) = std::fs::read_dir(from) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        let dst = to.join(e.file_name());
        if p.is_dir() {
            copy_tree(&p, &dst, depth + 1);
        } else {
            let _ = std::fs::copy(&p, &dst);
        }
    }
}

/// 项目/工作区名 → 工作目录。新建工作区时必须选定文件夹，这条映射是唯一来源。
pub fn project_dir(name: &str) -> Option<PathBuf> {
    let cfg = read();
    let raw = cfg["project_dirs"][name].as_str()?;
    let p = PathBuf::from(raw.trim());
    p.is_dir().then_some(p)
}

/// 记录（或覆盖）某个项目/工作区的工作目录。
pub fn set_project_dir(name: &str, dir: &std::path::Path) {
    let mut cfg = read();
    if !cfg["project_dirs"].is_object() {
        cfg["project_dirs"] = json!({});
    }
    cfg["project_dirs"][name] = json!(dir.display().to_string());
    let _ = write(&cfg);
}

/// 重命名工作区时同步搬走目录映射：旧名字的键直接删掉，
/// 免得改名后新名字找不到目录、又留下一条指向不明的旧记录。
pub fn rename_project_dir(old: &str, new: &str) {
    let mut cfg = read();
    let Some(dir) = cfg["project_dirs"][old].as_str().map(str::to_string) else {
        return;
    };
    if let Some(obj) = cfg["project_dirs"].as_object_mut() {
        obj.remove(old);
        obj.insert(new.to_string(), json!(dir));
    }
    let _ = write(&cfg);
}

/// 删除工作区时一并清掉目录映射（磁盘上的文件夹不动）。
pub fn remove_project_dir(name: &str) {
    let mut cfg = read();
    if let Some(obj) = cfg["project_dirs"].as_object_mut() {
        if obj.remove(name).is_none() {
            return;
        }
    }
    let _ = write(&cfg);
}

/// FreeAIControl 插件面板里的「本地备注」：只存在本机 config.json，
/// 不写进插件清单、不随发布包分发（每个用户自己的配置说明）。
///
/// 纯 JSON 变换与磁盘读写分开：单测直接验证映射逻辑，不碰进程级环境变量。
pub fn fai_note_of(cfg: &Value) -> String {
    cfg["fai_note"]
        .as_str()
        .map(|s| s.trim().to_owned())
        .unwrap_or_default()
}
pub fn apply_fai_note(cfg: &mut Value, note: &str) {
    let note = note.trim();
    if let Some(obj) = cfg.as_object_mut() {
        if note.is_empty() {
            obj.remove("fai_note");
        } else {
            obj.insert("fai_note".into(), json!(note));
        }
    }
}
pub fn fai_note() -> String {
    fai_note_of(&read())
}
/// 保存 FreeAIControl 本地备注；空串表示清除该键，不留下空字段。
pub fn set_fai_note(note: &str) -> Result<(), String> {
    let mut cfg = read();
    apply_fai_note(&mut cfg, note);
    write(&cfg)
}

pub fn read() -> Value {
    std::fs::read(data_dir().join("config.json"))
        .ok()
        .and_then(|s| serde_json::from_slice(&s).ok())
        .unwrap_or(json!({}))
}
pub fn write(v: &Value) -> Result<(), String> {
    private_write(&data_dir().join("config.json"), v)
}
pub fn private_write(path: &std::path::Path, v: &Value) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(v).map_err(|e| e.to_string())?;
    private_write_bytes(path, &bytes)
}

/// 直接写已序列化字节，避免大文件再复制成 serde_json::Value。
pub fn private_write_bytes(path: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;
    // 配置、历史与 Agent 上下文可能从不同线程写入，串行化临时文件与替换
    static WRITE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = WRITE_LOCK.lock().unwrap();
    let dir = path.parent().ok_or("配置目录无效")?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
            .map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension("tmp");
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    let mut f = o.open(&tmp).map_err(|e| e.to_string())?;
    f.write_all(bytes).map_err(|e| e.to_string())?;
    f.sync_all().map_err(|e| e.to_string())?;
    std::fs::rename(tmp, path).map_err(|e| e.to_string())
}

#[cfg(test)]
mod fai_note_tests {
    use super::*;

    #[test]
    fn fai_note_roundtrip_and_clear() {
        let mut cfg = json!({ "prompt_mode": 1, "fai_note": "  旧备注  " });
        assert_eq!(fai_note_of(&cfg), "旧备注", "读取时去掉首尾空白");
        apply_fai_note(&mut cfg, "  启动后先登录 Capy 账户  ");
        assert_eq!(fai_note_of(&cfg), "启动后先登录 Capy 账户");
        assert_eq!(cfg["fai_note"], "启动后先登录 Capy 账户");
        assert_eq!(cfg["prompt_mode"], 1, "其它配置项应保持不变");
        apply_fai_note(&mut cfg, "   ");
        assert_eq!(fai_note_of(&cfg), "", "空串应清除备注");
        assert!(cfg.get("fai_note").is_none(), "清除后不应留下空字段");
        assert_eq!(cfg["prompt_mode"], 1);
    }

    #[test]
    fn fai_note_defaults_to_empty_for_missing_or_non_string() {
        assert_eq!(fai_note_of(&json!({})), "");
        assert_eq!(fai_note_of(&json!({ "fai_note": 42 })), "");
    }
}
