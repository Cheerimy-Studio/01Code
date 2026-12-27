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

/// 模型思考强度模板：与网关 `thinking_templates` 同构，按模型族声明支持档位与默认档位。
#[derive(Clone, Debug, PartialEq)]
pub struct ThinkingTemplate {
    pub pattern: String,
    pub label: String,
    pub levels: Vec<String>,
    pub default: String,
    pub style: String,
}

fn builtin_thinking_templates() -> Vec<ThinkingTemplate> {
    const RAW: &[(&str, &str, &[&str], &str, &str)] = &[
        (
            "gpt-5",
            "GPT-5",
            &["minimal", "low", "medium", "high"],
            "medium",
            "effort",
        ),
        (
            "o4",
            "OpenAI o4",
            &["low", "medium", "high"],
            "medium",
            "effort",
        ),
        (
            "o3",
            "OpenAI o3",
            &["low", "medium", "high"],
            "medium",
            "effort",
        ),
        (
            "o1",
            "OpenAI o1",
            &["low", "medium", "high"],
            "high",
            "effort",
        ),
        (
            "claude",
            "Claude",
            &["low", "medium", "high", "max"],
            "high",
            "budget",
        ),
        (
            "gemini",
            "Gemini",
            &["low", "medium", "high"],
            "high",
            "budget",
        ),
        (
            "grok",
            "Grok",
            &["low", "medium", "high"],
            "medium",
            "effort",
        ),
        (
            "deepseek-reasoner",
            "DeepSeek Reasoner",
            &["high"],
            "off",
            "none",
        ),
        ("deepseek-r1", "DeepSeek R1", &["high"], "off", "none"),
        (
            "deepseek",
            "DeepSeek",
            &["low", "medium", "high"],
            "medium",
            "toggle",
        ),
        ("qwq", "QwQ", &["low", "medium", "high"], "medium", "toggle"),
        (
            "qwen",
            "Qwen",
            &["low", "medium", "high"],
            "medium",
            "toggle",
        ),
        ("glm", "GLM", &["low", "medium", "high"], "medium", "toggle"),
        (
            "kimi",
            "Kimi",
            &["low", "medium", "high"],
            "medium",
            "toggle",
        ),
        (
            "minimax",
            "MiniMax",
            &["low", "medium", "high"],
            "medium",
            "toggle",
        ),
        (
            "hunyuan",
            "混元",
            &["low", "medium", "high"],
            "medium",
            "toggle",
        ),
        (
            "doubao",
            "豆包",
            &["low", "medium", "high"],
            "medium",
            "toggle",
        ),
        (
            "ernie",
            "文心",
            &["low", "medium", "high"],
            "medium",
            "toggle",
        ),
    ];
    RAW.iter()
        .map(|(p, l, lv, d, s)| ThinkingTemplate {
            pattern: (*p).to_string(),
            label: (*l).to_string(),
            levels: lv.iter().map(|x| (*x).to_string()).collect(),
            default: (*d).to_string(),
            style: (*s).to_string(),
        })
        .collect()
}

/// 解析网关下发的模板数组；缺失或非法项直接跳过。
pub fn parse_thinking_templates(v: &Value) -> Vec<ThinkingTemplate> {
    v.as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|t| {
                    let pattern = t["pattern"].as_str()?.trim().to_lowercase();
                    if pattern.is_empty() {
                        return None;
                    }
                    let levels: Vec<String> = t["levels"]
                        .as_array()
                        .map(|ls| {
                            ls.iter()
                                .filter_map(|x| x.as_str().map(|s| s.to_lowercase()))
                                .collect()
                        })
                        .unwrap_or_default();
                    Some(ThinkingTemplate {
                        pattern,
                        label: t["label"].as_str().unwrap_or("").to_string(),
                        levels,
                        default: t["default"].as_str().unwrap_or("").to_lowercase(),
                        style: t["style"].as_str().unwrap_or("effort").to_lowercase(),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn templates_to_json(list: &[ThinkingTemplate]) -> Value {
    Value::Array(
        list.iter()
            .map(|t| {
                json!({
                    "pattern": t.pattern,
                    "label": t.label,
                    "levels": t.levels,
                    "default": t.default,
                    "style": t.style,
                })
            })
            .collect(),
    )
}

/// 读取缓存在本地配置里的思考强度模板表（无缓存时返回空表，回退内置模板）。
pub fn cached_thinking_templates() -> Vec<ThinkingTemplate> {
    parse_thinking_templates(&read()["thinking_templates"])
}

/// 把模板表写入本地配置，供 Agent 线程同步读取；内容不变时不写盘。
#[allow(dead_code)]
pub fn set_thinking_templates(list: &[ThinkingTemplate]) {
    let mut cfg = read();
    let Some(obj) = cfg.as_object_mut() else {
        return;
    };
    if list.is_empty() {
        if obj.remove("thinking_templates").is_none() {
            return;
        }
    } else {
        let next = templates_to_json(list);
        if obj.get("thinking_templates") == Some(&next) {
            return;
        }
        obj.insert("thinking_templates".into(), next);
    }
    let _ = write(&cfg);
}

fn effort_rank(e: &str) -> u8 {
    match e {
        "minimal" => 0,
        "low" => 1,
        "medium" => 2,
        "high" => 3,
        "max" | "xhigh" => 4,
        _ => 2,
    }
}

fn pick_effort(level: u64, levels: &[String]) -> String {
    let want = thinking_effort(level);
    if levels.is_empty() {
        return want.to_string();
    }
    let want_rank = effort_rank(want);
    let mut best: Option<&String> = None;
    for l in levels {
        let r = effort_rank(l);
        if r <= want_rank && best.is_none_or(|b| effort_rank(b) < r) {
            best = Some(l);
        }
    }
    best.cloned().unwrap_or_else(|| levels[0].clone())
}

/// 按模板表解析某模型在指定档位下实际发送的思考强度；`None` = 该模型不发送该字段。
pub fn resolve_thinking(templates: &[ThinkingTemplate], model: &str, level: u64) -> Option<String> {
    let level = level.min(4);
    let list = if templates.is_empty() {
        builtin_thinking_templates()
    } else {
        templates.to_vec()
    };
    let m = model.to_lowercase();
    match list.iter().find(|t| m.contains(&t.pattern)) {
        Some(t) => {
            if t.style == "none" || t.default == "off" {
                None
            } else {
                Some(pick_effort(level, &t.levels))
            }
        }
        None => Some(thinking_effort(level).to_string()),
    }
}

/// 按当前模型与模板表计算要发送的思考强度；模型不支持思考参数时返回 None（不发送该字段）。
pub fn thinking_for_model(cfg: &Value, model: &str) -> Option<String> {
    let level = cfg["thinking_level"].as_u64().unwrap_or(4).min(4);
    let remote = parse_thinking_templates(&cfg["thinking_templates"]);
    resolve_thinking(&remote, model, level)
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

/// 自动重试次数（0~5，默认 2）：模型请求遇到 429 / 5xx / 断线 / 超时等
/// 可恢复错误时自动退避重试。0 表示关闭。
pub const RETRY_MAX_DEFAULT: u64 = 2;
pub const RETRY_MAX_CAP: u64 = 5;
pub const RETRY_BASE_MS_DEFAULT: u64 = 800;
pub const RETRY_BASE_MS_CAP: u64 = 10_000;

/// 解析配置里的重试次数；缺失/非法回落到默认，超过上限收敛到上限。
pub fn retry_max_of(cfg: &Value) -> u64 {
    cfg["agent_retry_max"]
        .as_u64()
        .unwrap_or(RETRY_MAX_DEFAULT)
        .min(RETRY_MAX_CAP)
}
/// 解析重试退避基数（毫秒）；缺失/非法回落到默认，夹在 [100, 10000]。
pub fn retry_base_ms_of(cfg: &Value) -> u64 {
    cfg["agent_retry_base_ms"]
        .as_u64()
        .unwrap_or(RETRY_BASE_MS_DEFAULT)
        .clamp(100, RETRY_BASE_MS_CAP)
}
pub fn apply_retry(cfg: &mut Value, max: u64, base_ms: u64) {
    if let Some(obj) = cfg.as_object_mut() {
        let max = max.min(RETRY_MAX_CAP);
        let base_ms = base_ms.clamp(100, RETRY_BASE_MS_CAP);
        if max == RETRY_MAX_DEFAULT {
            obj.remove("agent_retry_max");
        } else {
            obj.insert("agent_retry_max".into(), json!(max));
        }
        if base_ms == RETRY_BASE_MS_DEFAULT {
            obj.remove("agent_retry_base_ms");
        } else {
            obj.insert("agent_retry_base_ms".into(), json!(base_ms));
        }
    }
}
/// 当前生效的重试次数（0 = 关闭自动重试）。
pub fn retry_max() -> u64 {
    retry_max_of(&read())
}
/// 当前生效的退避基数（毫秒）。
pub fn retry_base_ms() -> u64 {
    retry_base_ms_of(&read())
}
/// 系统级数据目录：软件目录不可写（例如装在 Program Files）时的兜底。
fn system_data_dir() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("01Code")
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
    try_read().unwrap_or_else(|_| json!({}))
}

/// 普通界面偏好可以使用默认值。网关连接和写入配置必须区分文件缺失与读取失败。
pub fn try_read() -> Result<Value, String> {
    match std::fs::read(data_dir().join("config.json")) {
        Ok(bytes) => serde_json::from_slice::<Value>(&bytes)
            .ok()
            .filter(Value::is_object)
            .ok_or_else(|| "配置文件格式错误".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(json!({})),
        Err(_) => Err("读取配置失败".into()),
    }
}

static CONFIG_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub fn write(v: &Value) -> Result<(), String> {
    let _guard = CONFIG_LOCK.lock().map_err(|_| "配置写入锁异常")?;
    // 不覆盖已损坏的现有配置。
    try_read()?;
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
    let tmp = path.with_extension("tmp");
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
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

    #[test]
    fn retry_config_roundtrip_clamps_and_clears_defaults() {
        // 缺失 → 默认值
        assert_eq!(super::retry_max_of(&json!({})), 2);
        assert_eq!(super::retry_base_ms_of(&json!({})), 800);
        // 越界 → 夹到上限/下限
        assert_eq!(super::retry_max_of(&json!({ "agent_retry_max": 99 })), 5);
        assert_eq!(super::retry_max_of(&json!({ "agent_retry_max": 3 })), 3);
        assert_eq!(
            super::retry_max_of(&json!({ "agent_retry_max": "3" })),
            2,
            "非数字按缺失处理"
        );
        assert_eq!(
            super::retry_base_ms_of(&json!({ "agent_retry_base_ms": 5 })),
            100
        );
        // 写默认值不留下多余字段
        let mut cfg = json!({ "prompt_mode": 1 });
        super::apply_retry(&mut cfg, 2, 800);
        assert!(cfg.get("agent_retry_max").is_none());
        assert!(cfg.get("agent_retry_base_ms").is_none());
        assert_eq!(cfg["prompt_mode"], 1);
        // 写非默认值
        super::apply_retry(&mut cfg, 4, 1500);
        assert_eq!(super::retry_max_of(&cfg), 4);
        assert_eq!(super::retry_base_ms_of(&cfg), 1500);
        // 再写回默认 → 键被清除
        super::apply_retry(&mut cfg, 2, 800);
        assert!(cfg.get("agent_retry_max").is_none());
        assert!(cfg.get("agent_retry_base_ms").is_none());
    }
}

#[cfg(test)]
mod thinking_tests {
    use super::*;

    #[test]
    fn builtin_templates_map_effort_per_model() {
        // GPT-5 只支持 minimal/low/medium/high：最高档收敛到 high
        assert_eq!(
            thinking_for_model(&json!({"thinking_level": 4}), "gpt-5.1"),
            Some("high".into())
        );
        assert_eq!(
            thinking_for_model(&json!({"thinking_level": 0}), "gpt-5"),
            Some("minimal".into())
        );
        // 3 档模型：最高档 → high，最低档 → low
        assert_eq!(
            thinking_for_model(&json!({"thinking_level": 4}), "claude-sonnet-4.5"),
            Some("max".into())
        );
        assert_eq!(
            thinking_for_model(&json!({"thinking_level": 0}), "glm-4.6"),
            Some("low".into())
        );
        // 不支持思考参数的模型不发送 reasoning_effort
        assert_eq!(
            thinking_for_model(&json!({"thinking_level": 4}), "deepseek-reasoner"),
            None
        );
        // 未知模型沿用通用档位
        assert_eq!(
            thinking_for_model(&json!({"thinking_level": 4}), "acme-x1"),
            Some("xhigh".into())
        );
    }

    #[test]
    fn gateway_templates_override_builtin() {
        let cfg = json!({
            "thinking_level": 4,
            "thinking_templates": [
                {"pattern": "acme", "label": "Acme", "levels": ["low", "max"], "default": "low", "style": "effort"}
            ]
        });
        assert_eq!(thinking_for_model(&cfg, "acme-x1"), Some("max".into()));
        // 网关模板表非空时不再使用内置表（gpt-5 回落到通用档位）
        assert_eq!(thinking_for_model(&cfg, "gpt-5"), Some("xhigh".into()));
    }
}
