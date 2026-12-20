//! 插件（Plugin）引擎。
//!
//! 与技能（Skill，见 `skills.rs`）的区别：
//!
//! | | 技能 Skill | 插件 Plugin |
//! | --- | --- | --- |
//! | 形态 | `SKILL.md` 提示词 | `plugin.json` 清单 + 可执行能力 |
//! | 作用 | 注入系统提示词，让模型按固定流程干活 | 真正执行代码：提供模型通道、发起网络请求 |
//! | 生效 | 下一次对话 | 立即（模型列表刷新后即可选用） |
//!
//! 第一类插件能力是「模型通道」（`kind: provider`）：声明一个 OpenAI 兼容端点、
//! 模型列表与鉴权方式。客户端把模型以 `插件ID/模型ID` 命名（例如 `zai/glm-4.5-flash`），
//! 请求时按前缀路由到对应插件，API Key 只保存在系统凭据管理器里。

use crate::config;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::OnceLock;

/// 鉴权方式：Bearer = 需要 API Key；None = 免鉴权端点。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AuthKind {
    Bearer,
    None,
}

impl AuthKind {
    fn parse(s: &str) -> Self {
        if s.eq_ignore_ascii_case("none") || s.eq_ignore_ascii_case("public") {
            AuthKind::None
        } else {
            AuthKind::Bearer
        }
    }
    /// 凭据名称。授权弹窗用它提示要填什么；插件管理页的报错文案已改为
    /// 「还未完成配置」，这里保留供其它界面使用。
    #[allow(dead_code)]
    pub fn label(self) -> &'static str {
        match self {
            AuthKind::Bearer => "API Key",
            AuthKind::None => "免鉴权",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProviderModel {
    pub id: String,
    /// 显示名（缺省用 id）
    pub label: String,
    /// 免费额度（决定 UI 是否打「免费」标）
    pub free: bool,
    pub ctx: u64,
    pub vision: bool,
    /// 广告模型（如 Capy 的 `*-ads`）：使用时展示广告换免费额度；
    /// 与「限免」（原本收费、01Code 专享免费）是不同机制。
    pub ads: bool,
}

/// 模型 ID 是否属于广告模型：以 `ads` 作为独立片段（`-ads` / `_ads` / `ads/`）。
pub fn is_ad_model(id: &str) -> bool {
    id.to_ascii_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|seg| seg == "ads")
}

#[derive(Clone, Debug)]
pub struct Provider {
    /// 通道驱动：空 = 普通 OpenAI 兼容端点；`capy` = 经本地 FAI 前置网关转发。
    /// 驱动决定凭据面板与端点校验方式（capy 允许回环 http）。
    pub driver: String,
    /// 定义域（命名空间）：模型调用名形如 `定义域/显示名`，不同插件互不冲突。
    /// 清单未声明时回退到插件 ID，保证旧插件/自定义渠道继续可用。
    pub domain: String,
    /// 形如 `https://api.z.ai/api/paas/v4`，不带结尾斜杠
    pub base_url: String,
    pub chat_path: String,
    pub models_path: String,
    pub auth: AuthKind,
    /// 控制台/申请 Key 页面
    pub console_url: String,
    /// 需要人工介入时的提示（含验证码场景）
    pub auth_hint: String,
    pub models: Vec<ProviderModel>,
    /// 该端点是否接受 OpenAI 原生 `tools` 字段
    pub tools: bool,
}

#[derive(Clone, Debug)]
pub struct Plugin {
    pub id: String,
    pub name: String,
    pub description: String,
    pub version: String,
    pub author: String,
    /// 插件类型：`provider` 模型通道 / `fai` FreeAIControl 前置 / `clash`
    /// ClashCore 出口代理。后两者没有 provider，各自在详情页给专用面板。
    pub kind: String,
    pub builtin: bool,
    pub enabled: bool,
    pub provider: Option<Provider>,
}

impl Plugin {
    pub fn is_provider(&self) -> bool {
        self.kind == "provider"
    }
    /// 定义域：模型名前缀，缺省即为插件 ID。
    pub fn domain(&self) -> &str {
        self.provider
            .as_ref()
            .map(|p| p.domain.as_str())
            .filter(|d| !d.is_empty())
            .unwrap_or(&self.id)
    }

    /// 该插件给 UI 的模型列表：`定义域/模型显示名`
    pub fn model_ids(&self) -> Vec<String> {
        match &self.provider {
            Some(p) => {
                let d = self.domain();
                p.models.iter().map(|m| format!("{}/{}", d, m.id)).collect()
            }
            None => Vec::new(),
        }
    }
}

/// 插件目录：与 01Code 可执行文件同级的 `plugins/`。
/// 默认清单不再硬编码在二进制里，而是首次启动时落成可编辑的 JSON 文件。
pub fn dir() -> PathBuf {
    config::app_dir().join("plugins")
}

/// 只保证 `plugins/` 目录存在并落下 `.seeded` 标记。
///
/// 官方插件不再随发布包分发，也不在启动时自动写入：它们托管在 GitHub 仓库的
/// `plugins/` 目录，由「官方市场」按需下载安装。老用户已有的清单原样保留。
pub fn seed_defaults() {
    let d = dir();
    if std::fs::create_dir_all(&d).is_err() {
        return;
    }
    let marker = d.join(".seeded");
    if !marker.exists() {
        let _ = std::fs::write(&marker, "");
    }
}

pub fn open_dir() {
    let d = dir();
    let _ = std::fs::create_dir_all(&d);
    let _ = open::that(d);
}

/// 内置插件：随客户端发布，清单不可改，只允许填写凭据与启用/停用。
///
/// 新增插件的规范（UI 无需改动，标题栏会自动按 `kind` 归类标签）：
/// - 必填：`id`（唯一、小写短横线）、`name`、`kind`、`description`、`version`、`author`。
/// - `kind` 决定详情面板与标题栏标签：`provider`（模型通道，配置 `provider` 对象）、
///   `fai`（前置网关）、`clash`（出口代理）。其它值按普通 provider 处理。
/// - 模型通道必须带 `provider.{base_url, chat_path, auth}`；`models` 每项含
///   `id`（含领域前缀）、`label`、`free`、`ctx`，可选 `vision`。`base_url`
///   仅接受 HTTPS，回环地址需 `driver:"capy"` 才放行（见 `parse_provider`）。
/// - `domain` 决定模型 ID 前缀；缺省用 `id`。凭据只进系统钥匙串，不写清单。
/// - 详情标题栏的类型→标签映射集中在 `ui/plugins.rs::header_tags`，新增 `kind`
///   时只改那一处，避免每个插件各写一套绘制。
fn builtins() -> Vec<Value> {
    vec![
        json!({
            "id": "zai",
            "name": "Z-AI",
            "domain": "z-ai",
            "description": "Z.ai 国际站，含 glm-4.7-flash / glm-4.5-flash / glm-4.6v-flash 三个免费模型。",
            "version": "1.0.0",
            "author": "01Code",
            "kind": "provider",
            "provider": {
                "base_url": "https://api.z.ai/api/paas/v4",
                "chat_path": "/chat/completions",
                "models_path": "/models",
                "auth": "bearer",
                "tools": true,
                "console_url": "https://z.ai/manage-apikey/apikey-list",
                "models": [
                    {"id": "glm-4.7-flash", "label": "GLM-4.7-Flash", "free": true, "ctx": 200000},
                    {"id": "glm-4.5-flash", "label": "GLM-4.5-Flash", "free": true, "ctx": 131072},
                    {"id": "glm-4.6v-flash", "label": "GLM-4.6V-Flash", "free": true, "ctx": 131072, "vision": true},
                    {"id": "glm-4.6", "label": "GLM-4.6", "free": false, "ctx": 204800},
                    {"id": "glm-4.5", "label": "GLM-4.5", "free": false, "ctx": 131072},
                    {"id": "glm-4.5-air", "label": "GLM-4.5-Air", "free": false, "ctx": 131072}
                ]
            }
        }),
        json!({
            "id": "zhipu",
            "name": "智谱 BigModel",
            "description": "智谱 BigModel 国内站，含 glm-4.6-flash / glm-4.5-flash 两个免费模型。",
            "version": "1.0.0",
            "author": "01Code",
            "kind": "provider",
            "provider": {
                "base_url": "https://open.bigmodel.cn/api/paas/v4",
                "chat_path": "/chat/completions",
                "models_path": "/models",
                "auth": "bearer",
                "tools": true,
                "console_url": "https://bigmodel.cn/usercenter/proj-mgmt/apikeys",
                "models": [
                    {"id": "glm-4.6-flash", "label": "GLM-4.6-Flash", "free": true, "ctx": 204800},
                    {"id": "glm-4.5-flash", "label": "GLM-4.5-Flash", "free": true, "ctx": 131072},
                    {"id": "glm-4.6", "label": "GLM-4.6", "free": false, "ctx": 204800},
                    {"id": "glm-4.5-air", "label": "GLM-4.5-Air", "free": false, "ctx": 131072}
                ]
            }
        }),
        json!({
            "id": "fai",
            "name": "FreeAIControl",
            "kind": "fai",
            "description": "多模型反代聚合前置网关（01Code 版，随包发布）：为 01Code 设计。",
            "version": "1.0.0",
            "author": "01Code",
            "provider_dir": "fai"
        }),
        json!({
            "id": "clashcore",
            "name": "ClashCore",
            "kind": "clash",
            "description": "出口代理：一键检测本机代理并启用，兼容 VMess / VLESS / SS 等订阅格式。",
            "version": "1.0.0",
            "author": "01Code"
        }),
        json!({
            "id": "capy",
            "name": "Capy",
            "domain": "capy",
            "description": "Capy 免费模型通道，经 FreeAIControl 本机转发；广告模型需 ClashCore。",
            "version": "1.0.0",
            "author": "01Code",
            "kind": "provider",
            "provider": {
                // 本机 FAI 前置网关：01Code 负责起停，凭据与路由都在 Capy 面板管理
                "driver": "capy",
                "base_url": "http://127.0.0.1:8787/v1",
                "chat_path": "/chat/completions",
                "models_path": "/models",
                "auth": "bearer",
                "tools": true,
                "console_url": "https://capy.ai",
                "models": [
                    {"id": "deepseek/deepseek-v4.1-flash-ads", "label": "DeepSeek V4.1 Flash (免费)", "free": true, "ctx": 1000000, "ads": true},
                    {"id": "glm/glm-5.3-flash-ads", "label": "GLM-5.3-Flash (免费)", "free": true, "ctx": 1000000, "ads": true},
                    {"id": "particle/particle-1", "label": "Particle-1 (免费)", "free": true, "ctx": 1000000}
                ]
            }
        }),
        json!({
            "id": "ptero",
            "name": "Ptero Guest",
            "domain": "ptero",
            "description": "Ptero 免费模型渠道，经 FreeAIControl 本机转发。",
            "version": "1.0.0",
            "author": "01Code",
            "kind": "provider",
            "provider": {
                // 与 Capy 共用本机 FAI 宿主（fai/plugins/ptero.dll），强制依赖 FreeAIControl
                "driver": "ptero",
                "base_url": "http://127.0.0.1:8787/v1",
                "chat_path": "/chat/completions",
                "models_path": "/models",
                "auth": "bearer",
                "tools": true,
                "console_url": "https://ptero.pro/",
                // 兜底免费模型；运行时由 ptero::free_models 用站点拉取结果覆盖
                "models": [
                    {"id": "sensenova-6.8-flash-lite:sensenova", "label": "SenseNova 6.8 Flash Lite", "free": true, "ctx": 0},
                    {"id": "nemotron-3.5-super-vl:nvidia", "label": "Nemotron 3.5 Super VL", "free": true, "ctx": 0},
                    {"id": "agnes-3.0-flash:agnes", "label": "Agnes 3.0 Flash", "free": true, "ctx": 0, "vision": true},
                    {"id": "agnes-2.5-flash:agnes", "label": "Agnes 2.5 Flash", "free": true, "ctx": 0, "vision": true},
                    {"id": "minimax-m3.1-flash:runware", "label": "MiniMax M3.1 Flash", "free": true, "ctx": 0},
                    {"id": "deepseek-v4-flash:runware", "label": "DeepSeek V4 Flash", "free": true, "ctx": 0},
                    {"id": "deepseek-v4.1-flash:minirouter", "label": "DeepSeek V4.1 Flash", "free": true, "ctx": 0},
                    {"id": "claude-haiku-5.5:runware", "label": "Claude Haiku 5.5", "free": true, "ctx": 0},
                    {"id": "tencent-hy4-flash:minirouter", "label": "Tencent HY4 Flash", "free": true, "ctx": 0},
                    {"id": "llama-4-scout-cf:cfworkers", "label": "Llama 4 Scout 17B", "free": true, "ctx": 0}
                ]
            }
        }),
    ]
}

fn string(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap_or_default().trim().to_string()
}

/// 错误正文只保留前 n 个字符，避免把整页 HTML 塞进提示。
fn clip(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        return s.to_string();
    }
    let head: String = s.chars().take(n).collect();
    format!("{head}…")
}

fn parse_models(v: &Value) -> Vec<ProviderModel> {
    let mut out = Vec::new();
    for m in v["provider"]["models"].as_array().into_iter().flatten() {
        let id = string(m, "id");
        if id.is_empty() {
            continue;
        }
        let label = string(m, "label");
        let ads = m["ads"].as_bool().unwrap_or_else(|| is_ad_model(&id));
        out.push(ProviderModel {
            label: if label.is_empty() { id.clone() } else { label },
            free: m["free"].as_bool().unwrap_or(false),
            ctx: m["ctx"].as_u64().unwrap_or(0),
            vision: m["vision"].as_bool().unwrap_or(false),
            ads,
            id,
        });
    }
    out
}

fn parse_provider(v: &Value) -> Option<Provider> {
    let p = &v["provider"];
    if !p.is_object() {
        return None;
    }
    let mut base = string(p, "base_url").trim_end_matches('/').to_string();
    if base.is_empty() {
        return None;
    }
    let driver = string(p, "driver");
    // 只接受 HTTPS：插件会把用户凭据发往该主机，明文端点等于直接泄密。
    // 例外：capy / ptero 驱动连的是本机 FAI 前置网关（127.0.0.1），不出网卡，可用 http。
    let loopback = matches!(driver.as_str(), "capy" | "ptero")
        && (base.starts_with("http://127.0.0.1") || base.starts_with("http://localhost"));
    if !loopback && !base.starts_with("https://") {
        return None;
    }
    if !base.contains('.') && !loopback {
        return None;
    }
    let slash = |s: String, def: &str| {
        if s.is_empty() {
            def.to_string()
        } else if s.starts_with('/') {
            s
        } else {
            format!("/{s}")
        }
    };
    Some(Provider {
        driver,
        domain: string(p, "domain"),
        base_url: std::mem::take(&mut base),
        chat_path: slash(string(p, "chat_path"), "/chat/completions"),
        models_path: slash(string(p, "models_path"), "/models"),
        auth: AuthKind::parse(&string(p, "auth")),
        console_url: string(p, "console_url"),
        auth_hint: string(p, "auth_hint"),
        tools: p["tools"].as_bool().unwrap_or(true),
        models: parse_models(v),
    })
}

fn parse_plugin(v: &Value, id: String, builtin: bool, enabled: bool) -> Option<Plugin> {
    let name = string(v, "name");
    if name.is_empty() {
        return None;
    }
    let mut provider = parse_provider(v);
    // 定义域可写在插件顶层或 provider 内；缺省回退到插件 ID，
    // 旧插件/自定义渠道无需改动即可继续工作。
    if let Some(p) = provider.as_mut() {
        if p.domain.is_empty() {
            p.domain = string(v, "domain");
        }
        if p.domain.is_empty() {
            p.domain = id.clone();
        }
    }
    Some(Plugin {
        id,
        name,
        description: string(v, "description"),
        kind: {
            let k = string(v, "kind").to_ascii_lowercase();
            if k.is_empty() {
                if provider.is_some() {
                    "provider".into()
                } else {
                    "other".into()
                }
            } else {
                k
            }
        },
        version: {
            let s = string(v, "version");
            if s.is_empty() {
                "0.1.0".into()
            } else {
                s
            }
        },
        author: string(v, "author"),
        builtin,
        enabled,
        provider,
    })
}

/// 插件 ID 只允许字母数字与 `-_.`，且不能与内置前缀冲突到无法区分。
pub(crate) fn safe_id_pub(s: &str) -> Option<String> {
    safe_id(s)
}

/// 该 ID 是否已被内置插件占用（自定义渠道不能抢占）。
pub fn is_builtin_id(id: &str) -> bool {
    builtins().iter().any(|b| string(b, "id") == id)
}

/// 生成一个不与现有插件冲突的自定义渠道 ID。
pub fn new_custom_id() -> String {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let used: Vec<String> = list().into_iter().map(|p| p.id).collect();
    let mut id = format!("openai{stamp}");
    let mut n = 2;
    while used.contains(&id) {
        id = format!("openai{stamp}-{n}");
        n += 1;
    }
    id
}

fn safe_id(s: &str) -> Option<String> {
    let s = s.trim();
    if s.is_empty() || s.len() > 48 {
        return None;
    }
    if !s
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
    {
        return None;
    }
    Some(s.to_ascii_lowercase())
}

fn enabled_map() -> Value {
    let cfg = config::read();
    cfg["plugins"].clone()
}

fn set_enabled_in_config(id: &str, on: bool) -> Result<(), String> {
    let mut cfg = config::read();
    if !cfg["plugins"].is_object() {
        cfg["plugins"] = json!({});
    }
    cfg["plugins"][id] = json!({ "enabled": on });
    config::write(&cfg)
}

/// 全部插件：只从 `plugins/` 目录加载（默认清单在首次启动时已落成文件，
/// 之后完全由用户掌控：可编辑、可删除，不再有「内置不可卸载」的锁定）。
pub fn list() -> Vec<Plugin> {
    // 第一次运行（或目录被清空）时补上默认清单；有 `.seeded` 标记后不再插手
    seed_defaults();
    let mut out: Vec<Plugin> = Vec::new();
    let enabled = enabled_map();
    // 磁盘清单：plugins/<目录名>/plugin.json 或 plugins/<id>.json
    let mut files: Vec<PathBuf> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(dir()) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                let m = p.join("plugin.json");
                if m.is_file() {
                    files.push(m);
                }
            } else if e.file_name().to_string_lossy().ends_with(".json") {
                files.push(p);
            }
        }
    }
    files.sort();
    for f in files {
        let Ok(bytes) = std::fs::read(&f) else {
            continue;
        };
        let Ok(v) = serde_json::from_slice::<Value>(&bytes) else {
            continue;
        };
        let fallback = f
            .parent()
            .and_then(|p| p.file_name())
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        let raw = {
            let s = string(&v, "id");
            if s.is_empty() {
                fallback
            } else {
                s
            }
        };
        let Some(id) = safe_id(&raw) else { continue };
        let on = enabled[&id]["enabled"].as_bool().unwrap_or(true);
        if let Some(mut p) = parse_plugin(&v, id.clone(), false, on) {
            // Ptero Guest：免费模型清单以站点实时拉取结果为准（只含免费模型）
            if p.id == "ptero" {
                if let Some(prov) = p.provider.as_mut() {
                    let live = crate::ptero::free_models();
                    if !live.is_empty() {
                        prov.models = live;
                    }
                }
            } else if p.id == "capy" {
                // Capy 上下文以上游 `app/models` 的 `limits.context` 为准，
                // 没拉到时保留清单里的 1M 兜底值。
                if let Some(prov) = p.provider.as_mut() {
                    crate::capy::apply_model_meta(&mut prov.models);
                }
            }
            if let Some(slot) = out.iter_mut().find(|x| x.id == id) {
                // 内置 ID 被磁盘同 ID 覆盖说明：保留内置标记，只接受能力声明
                slot.provider = p.provider.take();
                slot.builtin = true;
            } else {
                out.push(p);
            }
        }
    }
    // 自定义渠道：与磁盘插件同等对待；同 ID 的内置插件优先，避免被顶掉
    for c in crate::plugins_custom::list() {
        let on = enabled[&c.id]["enabled"].as_bool().unwrap_or(true);
        if let Some(p) = parse_plugin(&c.to_manifest(), c.id.clone(), false, on) {
            if !out.iter().any(|x| x.id == p.id) {
                out.push(p);
            }
        }
    }
    out
}

pub fn get(id: &str) -> Option<Plugin> {
    list().into_iter().find(|p| p.id == id)
}

/// 从模型名前缀解析插件：优先按定义域匹配，再按插件 ID 兜底（兼容旧配置里保存的
/// `插件ID/模型ID`，例如把 zai 的定义域改成 z-ai 后，旧的 `zai/glm-...` 仍能命中）。
fn get_by_prefix(prefix: &str) -> Option<Plugin> {
    let all = list();
    all.iter()
        .find(|p| p.provider.as_ref().map(|v| v.domain.as_str()) == Some(prefix))
        .cloned()
        .or_else(|| all.into_iter().find(|p| p.id == prefix))
}

pub fn set_enabled(id: &str, on: bool) -> Result<(), String> {
    let r = set_enabled_in_config(id, on);
    invalidate();
    r
}

fn entry(id: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new("01Code-plugin", id).map_err(|e| e.to_string())
}

/// 读取插件凭据；未配置返回 `None`（不区分「没配」与「钥匙串不可用」以外的错误）。
pub fn key(id: &str) -> Option<String> {
    entry(id)
        .ok()?
        .get_password()
        .ok()
        .filter(|s| !s.trim().is_empty())
}

pub fn has_key(id: &str) -> bool {
    key(id).is_some()
}

pub fn save_key(id: &str, value: &str) -> Result<(), String> {
    let v = value.trim();
    if v.is_empty() {
        return clear_key(id);
    }
    let r = entry(id)?
        .set_password(v)
        .map_err(|e| format!("无法写入系统凭据管理器：{e}"));
    invalidate();
    r
}

pub fn clear_key(id: &str) -> Result<(), String> {
    let r = match entry(id)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(e.to_string()),
    };
    invalidate();
    r
}

/// 请求路由结果：命中插件即改用插件端点，不再经过言灵中转与设备签名。
#[derive(Clone, Debug)]
pub struct Route {
    pub base: String,
    pub chat_path: String,
    pub key: Option<String>,
    pub tools: bool,
    /// 该插件的流量是否经 ClashCore 代理（命中出口策略时给出本机代理地址）
    pub proxy: Option<String>,
}

/// `插件ID/模型ID` → 路由。无插件前缀返回 `Ok(None)`（走默认网关）。
pub fn route(model: &str) -> Result<Option<Route>, String> {
    let Some((prefix, rest)) = model.split_once('/') else {
        return Ok(None);
    };
    let Some(plugin) = get_by_prefix(&prefix.to_ascii_lowercase()) else {
        return Ok(None);
    };
    let domain = plugin.domain().to_string();
    let Some(p) = plugin.provider.clone() else {
        return Ok(None);
    };
    if !plugin.enabled {
        return Err(format!("插件「{}」已停用，或换回其他模型", plugin.name));
    }
    // `定义域/上游模型名`：上游名本身可能带斜杠（如 `EAC/xxx`）
    let rest = if prefix == domain {
        rest.strip_prefix(&format!("{}/", domain)).unwrap_or(rest)
    } else {
        rest
    };
    if !p.models.iter().any(|m| m.id == rest) {
        return Err(format!(
            "插件「{}」没有模型 {rest}，请重新选择模型",
            plugin.name
        ));
    }
    let key = match p.auth {
        AuthKind::Bearer => {
            let Some(k) = key(&plugin.id) else {
                // 这条错误会同时触发授权弹窗，文案只说明事实，不指路
                return Err(format!("插件「{}」还未完成配置", plugin.name));
            };
            Some(k)
        }
        AuthKind::None => None,
    };
    Ok(Some(Route {
        base: p.base_url,
        chat_path: p.chat_path,
        key,
        tools: p.tools,
        proxy: crate::clash::applies(&plugin.id)
            .then(crate::clash::proxy_url)
            .flatten(),
    }))
}

/// 需要用户当场处理的凭据问题（Key 缺失、失效、被限流）。
#[derive(Clone, Debug)]
pub struct AuthPrompt {
    pub plugin: String,
    pub plugin_name: String,
    /// 原始错误文本。弹窗里不再展示（容易吓到用户），保留供日志排查。
    #[allow(dead_code)]
    pub reason: String,
}

/// 从错误文本判断是否该弹凭据窗口；只有插件模型才需要。
pub fn needs_auth(model: &str, text: &str) -> Option<AuthPrompt> {
    let (prefix, _) = model.split_once('/')?;
    let plugin = get_by_prefix(prefix)?;
    plugin.provider.as_ref()?;
    let t = text.to_lowercase();
    let hit = [
        "401",
        "403",
        "api key",
        "凭据",
        "额度",
        "invalid api key",
        "unauthorized",
    ]
    .iter()
    .any(|k| t.contains(k));
    hit.then(|| AuthPrompt {
        plugin: plugin.id.clone(),
        plugin_name: plugin.name.clone(),
        reason: clip(text.trim(), 160),
    })
}

type IdCache = std::sync::Mutex<Option<(std::time::Instant, Vec<String>)>>;

fn id_cache() -> &'static IdCache {
    static C: OnceLock<IdCache> = OnceLock::new();
    C.get_or_init(|| std::sync::Mutex::new(None))
}

/// 缓存失效：启用状态或凭据变化后立刻重算，避免 UI 看到旧列表。
pub fn invalidate() {
    if let Ok(mut g) = id_cache().lock() {
        *g = None;
    }
}

// ─────────── 言灵中转（官方网关）的定义域 ───────────

/// 网关模型的默认定义域。`EAC/xxx` 这类名字是中转渠道的模型编号，
/// 展示与计算都必须保留 `EAC/` 层级，前缀只加在定义域之后：
/// `aicue/EAC/xxx`，而不是 `aicue/xxx`。
pub const GATEWAY_DOMAIN: &str = "aicue";

/// 把网关返回的模型名补成「定义域/模型」：已经带前缀的不重复加。
pub fn gateway_model_id(raw: &str) -> String {
    let raw = raw.trim();
    if raw.is_empty() {
        return String::new();
    }
    if raw.starts_with(&format!("{GATEWAY_DOMAIN}/")) {
        return raw.to_string();
    }
    format!("{GATEWAY_DOMAIN}/{raw}")
}

/// 网关模型去掉定义域后的显示名：`aicue/EAC/xxx` → `EAC/xxx`。
pub fn gateway_display_name(model: &str) -> &str {
    model
        .strip_prefix(&format!("{GATEWAY_DOMAIN}/"))
        .unwrap_or(model)
}

/// 是否网关模型（`aicue/...` 或没有任何插件前缀的裸名）。
pub fn is_gateway_model(model: &str) -> bool {
    match model.split_once('/') {
        Some((prefix, _)) => prefix == GATEWAY_DOMAIN,
        None => true,
    }
}

// ─────────── 上游实时元数据（上下文长度 / 免费标） ───────────

/// 上游 `/models` 返回的元数据，按 `定义域/模型ID` 缓存。
/// 只在内存里、后台线程刷新，失败就继续用清单里声明值，不影响对话。
struct LiveMeta {
    at: std::time::Instant,
    /// 正在后台拉取的插件 ID
    busy: std::collections::HashSet<String>,
    map: std::collections::HashMap<String, ProviderModel>,
    /// 上游返回的完整模型清单（定义域 → 模型），带名字与优先级
    models: std::collections::HashMap<String, Vec<ProviderModel>>,
}

fn live_meta() -> &'static std::sync::Mutex<LiveMeta> {
    static C: OnceLock<std::sync::Mutex<LiveMeta>> = OnceLock::new();
    C.get_or_init(|| {
        std::sync::Mutex::new(LiveMeta {
            at: std::time::Instant::now(),
            busy: std::collections::HashSet::new(),
            map: std::collections::HashMap::new(),
            models: std::collections::HashMap::new(),
        })
    })
}

/// 清单没写 ctx 时的兜底：按模型名里的 `k`/`m` 猜一个量级。
/// 之所以只在名里带数字时才猜，是为了宁可显示「未标注」也不编造数字。
fn guess_ctx(model_id: &str) -> u64 {
    let low = model_id.to_ascii_lowercase();
    let bytes: Vec<char> = low.chars().collect();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit() {
            let start = i;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            let num: String = bytes[start..i].iter().collect();
            // 后面允许跟一个分隔符再跟 k / m
            let mut j = i;
            if j < bytes.len() && matches!(bytes[j], '-' | '_' | ' ') {
                j += 1;
            }
            if j < bytes.len() {
                let n: u64 = num.parse().unwrap_or(0);
                match bytes[j] {
                    'k' if (8..=2048).contains(&n) => return n * 1024,
                    'm' if (1..=4).contains(&n) => return n * 1024 * 1024,
                    _ => {}
                }
            }
        }
        i += 1;
    }
    0
}

/// 把 `/models` 里的任意写法归一成 ctx：整数 / 字符串 / 常见字段别名。
fn pick_ctx(m: &Value) -> u64 {
    for k in [
        "context_length",
        "context_window",
        "context_size",
        "max_context_length",
        "max_input_tokens",
        "max_tokens",
    ] {
        match &m[k] {
            Value::Number(n) => {
                if let Some(v) = n.as_u64() {
                    return v;
                }
            }
            Value::String(s) => {
                if let Ok(v) = s.trim().replace(',', "").parse::<u64>() {
                    return v;
                }
            }
            _ => {}
        }
    }
    // 嵌套对象的写法（meta / limits / top_provider）只多下一层，
    // 不能递归调自身 —— `m[k]` 对缺失键返回 Null，会无限套下去。
    for k in ["meta", "limits", "top_provider"] {
        let sub = &m[k];
        if !sub.is_object() {
            continue;
        }
        for k2 in [
            "context_length",
            "context_window",
            "context_size",
            "max_context_length",
            "max_input_tokens",
            "max_tokens",
        ] {
            match &sub[k2] {
                Value::Number(n) => {
                    if let Some(v) = n.as_u64() {
                        return v;
                    }
                }
                Value::String(s) => {
                    if let Ok(v) = s.trim().replace(',', "").parse::<u64>() {
                        return v;
                    }
                }
                _ => {}
            }
        }
    }
    0
}

/// 后台拉一个插件的模型列表，把 ctx 写进内存缓存。失败静默忽略。
pub fn refresh_meta(id: &str) {
    {
        let mut g = match live_meta().lock() {
            Ok(g) => g,
            Err(e) => e.into_inner(),
        };
        if !g.busy.insert(id.to_string()) {
            return;
        }
    }
    let id = id.to_string();
    std::thread::spawn(move || {
        let result = fetch_meta(&id);
        let mut g = match live_meta().lock() {
            Ok(g) => g,
            Err(e) => e.into_inner(),
        };
        g.busy.remove(&id);
        if let Ok((domain, list)) = result {
            let mut all = Vec::with_capacity(list.len());
            for (model, meta) in list {
                g.map.insert(format!("{domain}/{model}"), meta.clone());
                all.push(meta);
            }
            if !all.is_empty() {
                g.models.insert(domain, all);
            }
        }
    });
}

fn fetch_meta(id: &str) -> Result<(String, Vec<(String, ProviderModel)>), String> {
    let plugin = get(id).ok_or("插件不存在")?;
    let domain = plugin.domain().to_string();
    let p = plugin.provider.clone().ok_or("不是模型通道")?;
    let key = match p.auth {
        AuthKind::Bearer => key(&plugin.id).unwrap_or_default(),
        AuthKind::None => String::new(),
    };
    let client = crate::clash::client_for(Some(&plugin.id))
        .connect_timeout(std::time::Duration::from_secs(8))
        .timeout(std::time::Duration::from_secs(20))
        .user_agent(crate::gateway::CLIENT)
        .build()
        .map_err(|e| e.to_string())?;
    let mut req = client.get(format!("{}{}", p.base_url, p.models_path));
    if p.auth == AuthKind::Bearer && !key.is_empty() {
        req = req.bearer_auth(key);
    }
    let resp = req.send().map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status().as_u16()));
    }
    let v: Value = resp.json().map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for m in v["data"].as_array().into_iter().flatten() {
        let Some(model) = m["id"].as_str() else {
            continue;
        };
        let ctx = pick_ctx(m);
        // 名字：上游给 display_name / name 就用，否则用 id
        let label = m["display_name"]
            .as_str()
            .or_else(|| m["name"].as_str())
            .unwrap_or(model)
            .to_string();
        out.push((
            model.to_string(),
            ProviderModel {
                id: model.to_string(),
                label,
                free: m["free"].as_bool().unwrap_or(false),
                ctx,
                vision: m["vision"].as_bool().unwrap_or(false)
                    || m["supports_vision"].as_bool().unwrap_or(false),
                ads: m["ads"].as_bool().unwrap_or_else(|| is_ad_model(model)),
            },
        ));
    }
    Ok((domain, out))
}

/// 某个模型的实际上限：清单声明 > 上游实时 > 名字猜测，都拿不到返回 0。
pub fn live_ctx(model: &str) -> u64 {
    if let Some(rest) = model.strip_prefix("capy/") {
        if let Some((ctx, _)) = crate::capy::model_limit(rest) {
            if ctx > 0 {
                return ctx;
            }
        }
    }
    if let Some(m) = model_meta(model) {
        if m.ctx > 0 {
            return m.ctx;
        }
    }
    if let Ok(g) = live_meta().lock() {
        if let Some(m) = g.map.get(model) {
            if m.ctx > 0 {
                return m.ctx;
            }
        }
    }
    model
        .split_once('/')
        .map(|(_, id)| guess_ctx(id))
        .unwrap_or(0)
}

/// 上游报回来的完整模型清单（带名字/免费标/上下文）。没拉到过就返回空，
/// 调用方回落到插件清单里声明的模型。
pub fn live_models(domain: &str) -> Vec<ProviderModel> {
    live_meta()
        .lock()
        .ok()
        .and_then(|g| g.models.get(domain).cloned())
        .unwrap_or_default()
}

/// 是否已经拿到过上游的实时值（UI 用来区分「实测」与「清单声明」）。
pub fn live_known(model: &str) -> bool {
    live_meta()
        .lock()
        .map(|g| g.map.contains_key(model))
        .unwrap_or(false)
}

/// 启动/切页时调用：给所有已启用、且凭据就绪的插件各拉一次，
/// 30 分钟内不重复（上游元数据变化很慢，没必要反复请求）。
pub fn refresh_all_meta() {
    {
        let g = match live_meta().lock() {
            Ok(g) => g,
            Err(e) => e.into_inner(),
        };
        if g.at.elapsed() < std::time::Duration::from_secs(30 * 60) && !g.map.is_empty() {
            return;
        }
    }
    for p in list() {
        if !p.enabled || !p.is_provider() {
            continue;
        }
        if let Some(prov) = &p.provider {
            if prov.auth == AuthKind::Bearer && !has_key(&p.id) {
                continue;
            }
        }
        match prov_driver(&p).as_str() {
            "capy" => {
                crate::capy::refresh_model_meta();
                continue;
            }
            "ptero" => continue,
            _ => {}
        }
        refresh_meta(&p.id);
    }
    if let Ok(mut g) = live_meta().lock() {
        g.at = std::time::Instant::now();
    }
}

fn prov_driver(p: &Plugin) -> String {
    p.provider
        .as_ref()
        .map(|x| x.driver.clone())
        .unwrap_or_default()
}

/// 已启用插件的全部模型（`插件ID/模型ID`），供模型选择器与设置页合并展示。
/// 每帧都会调用，这里做 1 秒缓存，避免反复读配置与插件目录。
pub fn model_ids() -> Vec<String> {
    if let Ok(g) = id_cache().lock() {
        if let Some((at, ids)) = g.as_ref() {
            if at.elapsed().as_millis() < 1000 {
                return ids.clone();
            }
        }
    }
    let ids: Vec<String> = list()
        .into_iter()
        .filter(|p| p.enabled)
        .flat_map(|p| p.model_ids())
        .collect();
    if let Ok(mut g) = id_cache().lock() {
        *g = Some((std::time::Instant::now(), ids.clone()));
    }
    ids
}

/// 当前模型能否直接发送：插件通道只看该插件的凭据，不再要求言灵登录。
pub fn ready(model: &str) -> bool {
    let Some((prefix, rest)) = model.split_once('/') else {
        return false;
    };
    let Some(plugin) = get_by_prefix(prefix) else {
        return false;
    };
    if !plugin.enabled {
        return false;
    }
    let Some(p) = plugin.provider else {
        return false;
    };
    if !p.models.iter().any(|m| m.id == rest) {
        return false;
    }
    match p.auth {
        AuthKind::None => true,
        AuthKind::Bearer => key(&plugin.id).is_some(),
    }
}

/// 模型元数据：供选择器显示免费标/上下文长度。
pub fn model_meta(id: &str) -> Option<ProviderModel> {
    let (prefix, rest) = id.split_once('/')?;
    let plugin = get_by_prefix(prefix)?;
    if !plugin.enabled {
        return None;
    }
    // `aicue/EAC/xxx` 这类多级名再拆一次：先把定义域剥掉，剩下的才是模型 ID
    let rest = if prefix == plugin.domain() {
        rest.strip_prefix(&format!("{}/", plugin.domain()))
            .unwrap_or(rest)
    } else {
        rest
    };
    plugin.provider?.models.into_iter().find(|m| m.id == rest)
}

/// 用当前凭据拉取插件模型列表，验证 Key 是否可用。
pub fn probe(id: &str) -> Result<Vec<String>, String> {
    let plugin = get(id).ok_or("插件不存在")?;
    let p = plugin.provider.ok_or("该插件不提供模型通道")?;
    let key = match p.auth {
        AuthKind::Bearer => key(&plugin.id).ok_or("请先填写 API Key")?,
        AuthKind::None => String::new(),
    };
    let client = crate::clash::client_for(Some(&plugin.id))
        .connect_timeout(std::time::Duration::from_secs(10))
        .timeout(std::time::Duration::from_secs(30))
        .user_agent(crate::gateway::CLIENT)
        .build()
        .map_err(|e| e.to_string())?;
    let url = format!("{}{}", p.base_url, p.models_path);
    let mut req = client.get(&url);
    if p.auth == AuthKind::Bearer {
        req = req.bearer_auth(&key);
    }
    let resp = req
        .send()
        .map_err(|e| format!("无法连接 {}：{e}", p.base_url))?;
    let status = resp.status();
    let body = resp.text().unwrap_or_default();
    if !status.is_success() {
        return Err(match status.as_u16() {
            401 | 403 => "Key 无效或已过期，请重新生成".to_string(),
            404 => "该端点没有 /models 接口，Key 可能仍可用".to_string(),
            429 => "请求过于频繁，请稍后再试".to_string(),
            c => format!("HTTP {c}：{}", clip(body.trim(), 200)),
        });
    }
    let v: Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    Ok(v["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| m["id"].as_str().map(|s| s.to_string()))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_official_plugin_fixture<T>(f: impl FnOnce() -> T) -> T {
        crate::agent::with_home("plugins-tests", |_| {
            let _ = std::fs::create_dir_all(dir());
            for p in std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../..")
                .join("plugins")
                .read_dir()
                .unwrap()
                .flatten()
            {
                let path = p.path();
                if path.extension().and_then(|x| x.to_str()) == Some("json") {
                    if let Some(name) = path.file_name().and_then(|x| x.to_str()) {
                        let _ = std::fs::copy(&path, dir().join(name));
                    }
                }
            }
            invalidate();
            f()
        })
    }

    #[test]
    fn default_manifests_are_valid() {
        with_official_plugin_fixture(|| {
            // 默认清单现在落成 plugins/ 下的普通文件，不再带「内置不可卸载」标记。
            let all = list();
            for id in ["zai", "zhipu", "capy", "ptero"] {
                let p = all.iter().find(|p| p.id == id).expect("默认插件缺失");
                assert!(!p.builtin, "默认插件应可由用户编辑/删除");
                let prov = p.provider.as_ref().expect("默认插件必须是模型通道");
                // capy / ptero 走本机回环网关，允许 http；其余必须是 https
                if matches!(prov.driver.as_str(), "capy" | "ptero") {
                    assert!(prov.base_url.starts_with("http://127.0.0.1"));
                } else {
                    assert!(prov.base_url.starts_with("https://"));
                }
                assert!(prov.chat_path.starts_with('/'));
                assert!(prov.models.iter().any(|m| m.free), "{id} 应有免费模型");
                assert!(!p.model_ids().iter().any(|m| !m.contains('/')));
                if id == "capy" {
                    // Capy 上游是 1M 上下文；广告模型要带 AD 标记
                    assert!(prov.models.iter().all(|m| m.ctx == 1_000_000));
                    assert!(prov.models.iter().any(|m| m.ads && m.id.contains("ads")));
                    assert!(prov.models.iter().any(|m| !m.ads && !m.id.contains("ads")));
                }
                if id == "ptero" {
                    // Ptero Guest 只允许免费模型
                    assert!(prov.models.iter().all(|m| m.free));
                    assert_eq!(prov.driver, "ptero");
                }
            }
        });
    }

    #[test]
    fn upstream_ctx_parsing_is_lenient() {
        // 各家 /models 的写法都不一样，都要认得
        assert_eq!(pick_ctx(&json!({"context_length": 128000})), 128000);
        assert_eq!(pick_ctx(&json!({"context_window": "200,000"})), 200000);
        assert_eq!(pick_ctx(&json!({"max_input_tokens": 32768})), 32768);
        assert_eq!(pick_ctx(&json!({"meta": {"context_size": 65536}})), 65536);
        assert_eq!(
            pick_ctx(&json!({"top_provider": {"max_tokens": 8192}})),
            8192
        );
        assert_eq!(pick_ctx(&json!({"id": "x"})), 0);
        // 只有名字里明确带量级时才猜，避免编数字
        assert_eq!(guess_ctx("glm-4.6v-flash-128k"), 128 * 1024);
        assert_eq!(guess_ctx("qwen-32k-instruct"), 32 * 1024);
        assert_eq!(guess_ctx("deepseek-v4.1-flash"), 0);
        assert_eq!(guess_ctx("gpt-4o"), 0);
    }

    #[test]
    fn rejects_insecure_or_invalid_provider() {
        // 明文端点一律不接受：凭据会被中间人拿走
        let v = json!({"name":"x","provider":{"base_url":"http://example.com"}});
        assert!(parse_provider(&v).is_none());
        let v = json!({"name":"x","provider":{"base_url":"https://example.com/"}});
        let p = parse_provider(&v).unwrap();
        assert_eq!(p.base_url, "https://example.com");
        assert_eq!(p.chat_path, "/chat/completions");
    }

    #[test]
    fn safe_id_filters_path_tricks() {
        assert_eq!(safe_id("ZAI").as_deref(), Some("zai"));
        assert!(safe_id("../etc").is_none());
        assert!(safe_id("a/b").is_none());
        assert!(safe_id("").is_none());
    }

    #[test]
    fn route_falls_through_without_prefix() {
        // 官方网关模型 `auto/xxx` 不能被误判成插件
        assert!(route("auto/deepseek-flash").unwrap().is_none());
        assert!(route("deepseek-chat").unwrap().is_none());
        assert!(route("nope/model").unwrap().is_none());
    }

    #[test]
    fn route_reports_disabled_and_unknown_models() {
        with_official_plugin_fixture(|| {
            // 未配置 Key 时给出可操作的提示，而不是静默回落到网关
            let err = route("zai/glm-4.5-flash").unwrap_err();
            assert!(err.contains("API Key") || err.contains("插件"));
            let err = route("zai/not-a-model").unwrap_err();
            assert!(err.contains("没有模型"));
        });
    }

    #[test]
    fn ad_model_detection_only_matches_token() {
        assert!(is_ad_model("deepseek/deepseek-v4.1-flash-ads"));
        assert!(is_ad_model("glm/glm-5.3-flash-ads"));
        assert!(is_ad_model("ads"));
        assert!(!is_ad_model("particle/particle-1"));
        assert!(!is_ad_model("glm-4.5-address"));
    }

    #[test]
    fn meta_lookup_is_namespaced() {
        with_official_plugin_fixture(|| {
            assert_eq!(model_meta("glm-4.5-flash"), None);
            let m = model_meta("zai/glm-4.7-flash").expect("内置模型元数据缺失");
            assert!(m.free);
            assert_eq!(m.ctx, 200000);
        });
    }

    #[test]
    fn domain_is_call_namespace_and_old_id_still_resolves() {
        with_official_plugin_fixture(|| {
            // 内置 z-ai 用定义域做调用名前缀，显示名保持 glm-*
            let p = get("zai").expect("zai 插件缺失");
            assert_eq!(p.domain(), "z-ai");
            assert!(p.model_ids().iter().any(|m| m == "z-ai/glm-4.7-flash"));
            assert_eq!(p.name, "Z-AI");
            let zp = get("zhipu").expect("zhipu 插件缺失");
            assert_eq!(zp.name, "智谱 BigModel");
            // 定义域能命中元数据，旧 `插件ID/模型ID` 也继续兼容
            let by_domain = model_meta("z-ai/glm-4.7-flash").expect("定义域查找失败");
            let by_id = model_meta("zai/glm-4.7-flash").expect("旧 ID 查找失败");
            assert_eq!(by_domain.id, by_id.id);
            // 缺省定义域回退到插件 ID
            let custom = json!({
                "name": "x", "id": "myopenai",
                "provider": {"base_url": "https://example.com", "models": [{"id": "m1"}]}
            });
            let cp = parse_plugin(&custom, "myopenai".into(), false, true).unwrap();
            assert_eq!(cp.domain(), "myopenai");
            assert_eq!(cp.model_ids(), vec!["myopenai/m1".to_string()]);
        });
    }
}
