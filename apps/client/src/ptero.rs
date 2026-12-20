//! Ptero Guest 插件：ptero.pro 游客免费模型通道。
//!
//! 与其他模型通道不同，Ptero Guest 不直接持有上游凭据：
//! - 请求统一经本机 FreeAIControl（FAI 宿主 + `fai/plugins/ptero.dll`）转发，
//!   因此强制依赖 FreeAIControl；ClashCore 只是可选出口（`clash::client_for`），
//!   两者互不写依赖；
//! - 只允许使用站点免费模型：清单由 `wp-json/mlp/v1/api-models` 自动拉取，
//!   只保留 `is_free && !premium_only` 的条目，并以此作为路由白名单；
//! - 游客 Key（`mlp_ai_guest_token`）由 `/wp-json/mlp/v1/usage` 领取，保存一份
//!   小型池；累计请求用量达到 0.75M token 后先遍历已有 Key，复用已过 1 小时
//!   （上游限制已清空）的 Key，没有才领取新的；
//! - 同时暴露一个本地 MCP 服务（Streamable HTTP，`127.0.0.1:8789/mcp`），
//!   外部 MCP 客户端可以列出免费模型、调用 Ptero Guest 对话——请求同样经
//!   本机 FAI 转发，不会绕过依赖与免费模型限制。

use crate::plugins::ProviderModel;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const API_MODELS_URL: &str = "https://ptero.pro/wp-json/mlp/v1/api-models";
pub const USAGE_URL: &str = "https://ptero.pro/wp-json/mlp/v1/usage";
/// 触发获取新游客 Key 的累计 token 阈值（0.75M）。
pub const GUEST_REFRESH_TOKENS: u64 = 750_000;
/// 游客配额按小时重置：超过这个时间的旧 Key 可直接复用。
pub const KEY_RESET_SECS: u64 = 3600;
/// 每次刷新领取的游客 Key 数量（全部替换，旧 Key 不再保留）。
pub const GUEST_KEY_COUNT: usize = 2;
pub const MCP_PORT: u16 = 8789;
pub const MCP_PATH: &str = "/mcp";
const UA: &str = concat!(
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 ",
    "(KHTML, like Gecko) Chrome/156.0.0.0 Safari/537.36 01Code/",
    env!("CARGO_PKG_VERSION")
);

/// 网络拉取失败时的兜底免费模型（站点免费清单的静态快照）。
fn default_models() -> Vec<ProviderModel> {
    [
        (
            "sensenova-6.8-flash-lite:sensenova",
            "SenseNova 6.8 Flash Lite",
            false,
        ),
        (
            "nemotron-3.5-super-vl:nvidia",
            "Nemotron 3.5 Super VL",
            false,
        ),
        ("agnes-3.0-flash:agnes", "Agnes 3.0 Flash", true),
        ("agnes-2.5-flash:agnes", "Agnes 2.5 Flash", true),
        ("minimax-m3.1-flash:runware", "MiniMax M3.1 Flash", false),
        ("deepseek-v4-flash:runware", "DeepSeek V4 Flash", false),
        (
            "deepseek-v4.1-flash:minirouter",
            "DeepSeek V4.1 Flash",
            false,
        ),
        ("claude-haiku-5.5:runware", "Claude Haiku 5.5", false),
        ("tencent-hy4-flash:minirouter", "Tencent HY4 Flash", false),
        ("llama-4-scout-cf:cfworkers", "Llama 4 Scout 17B", false),
    ]
    .into_iter()
    .map(|(id, label, vision)| ProviderModel {
        id: id.to_string(),
        label: label.to_string(),
        free: true,
        ctx: 0,
        vision,
        ads: false,
    })
    .collect()
}

fn state() -> Value {
    let v = crate::config::read()["ptero"].clone();
    if v.is_object() {
        v
    } else {
        json!({})
    }
}

fn set_state(v: &Value) -> Result<(), String> {
    let mut cfg = crate::config::read();
    cfg["ptero"] = v.clone();
    crate::config::write(&cfg)
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// 上游有时把数值写成字符串（`"context_length":"128000"`），这里统一收口。
fn as_u64_loose(v: &Value) -> u64 {
    match v {
        Value::Number(n) => n
            .as_u64()
            .unwrap_or_else(|| n.as_f64().map(|f| f.max(0.0) as u64).unwrap_or(0)),
        Value::String(s) => s.trim().parse().unwrap_or(0),
        _ => 0,
    }
}

/// 按候选路径取第一个存在的数值（0 也是有效值），兼容 `data` / `quota` 等包裹。
fn pick_u64_opt(v: &Value, pointers: &[&str]) -> Option<u64> {
    pointers
        .iter()
        .find_map(|p| v.pointer(p).filter(|n| !n.is_null()).map(as_u64_loose))
}

fn pick_u64(v: &Value, pointers: &[&str]) -> u64 {
    pick_u64_opt(v, pointers).unwrap_or(0)
}

// ─────────── 免费模型列表（自动从站点拉取） ───────────

static MODELS: OnceLock<Mutex<Option<Vec<ProviderModel>>>> = OnceLock::new();

fn models_cache() -> &'static Mutex<Option<Vec<ProviderModel>>> {
    MODELS.get_or_init(|| Mutex::new(None))
}

/// 从 `api-models` 响应里只挑免费模型：`is_free == true && premium_only != true`。
pub fn parse_free_models(v: &Value) -> Vec<ProviderModel> {
    // 站点目前返回 `{"models":[...]}`；也兼容直接数组与 `data.models` 包裹。
    let arr = v["models"]
        .as_array()
        .or_else(|| v["data"]["models"].as_array())
        .or_else(|| v.as_array())
        .or_else(|| v["data"].as_array());
    let mut out = Vec::new();
    for m in arr.into_iter().flatten() {
        if m["is_free"].as_bool() != Some(true) || m["premium_only"].as_bool() == Some(true) {
            continue;
        }
        let Some(id) = m["id"]
            .as_str()
            .or_else(|| m["model"].as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let label = m["name"]
            .as_str()
            .or_else(|| m["label"].as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(id)
            .to_string();
        out.push(ProviderModel {
            id: id.to_string(),
            label,
            free: true,
            ctx: pick_u64(
                m,
                &[
                    "/context_length",
                    "/context",
                    "/context_window",
                    "/max_context",
                ],
            ),
            vision: m["supports_images"]
                .as_bool()
                .or_else(|| m["vision"].as_bool())
                .unwrap_or(false),
            ads: false,
        });
    }
    out
}

fn models_from_config(v: &Value) -> Vec<ProviderModel> {
    v["models"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|m| {
                    let id = m["id"].as_str()?.trim();
                    if id.is_empty() {
                        return None;
                    }
                    Some(ProviderModel {
                        id: id.to_string(),
                        label: m["label"]
                            .as_str()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .unwrap_or(id)
                            .to_string(),
                        free: true,
                        ctx: m["ctx"].as_u64().unwrap_or(0),
                        vision: m["vision"].as_bool().unwrap_or(false),
                        ads: false,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// 当前可用的免费模型（内存缓存 → config 缓存 → 静态兜底）。
/// 插件引擎每帧都会调用，不能在这里发网络请求。
pub fn free_models() -> Vec<ProviderModel> {
    if let Ok(g) = models_cache().lock() {
        if let Some(list) = g.as_ref() {
            return list.clone();
        }
    }
    let cached = models_from_config(&state());
    let list = if cached.is_empty() {
        default_models()
    } else {
        cached
    };
    if let Ok(mut g) = models_cache().lock() {
        *g = Some(list.clone());
    }
    list
}

fn store_models(list: &[ProviderModel]) {
    if let Ok(mut g) = models_cache().lock() {
        *g = Some(list.to_vec());
    }
    let mut s = state();
    s["models"] = json!(list
        .iter()
        .map(|m| json!({"id": m.id, "label": m.label, "ctx": m.ctx, "vision": m.vision}))
        .collect::<Vec<_>>());
    s["models_at"] = json!(now_secs());
    let _ = set_state(&s);
}

/// 从站点拉取免费模型列表并写入缓存。失败时保留旧缓存/兜底。
pub fn refresh_models() -> Result<Vec<ProviderModel>, String> {
    let client = crate::clash::client_for(Some("ptero"))
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(20))
        .user_agent(UA)
        .build()
        .map_err(|e| e.to_string())?;
    let resp = client
        .get(API_MODELS_URL)
        .header("Accept", "application/json")
        .send()
        .map_err(|e| format!("拉取免费模型列表失败：{e}"))?;
    let status = resp.status();
    if !status.is_success() {
        return Err(format!("拉取免费模型列表 HTTP {}", status.as_u16()));
    }
    let v: Value = resp.json().map_err(|e| format!("模型列表不是 JSON：{e}"))?;
    let list = parse_free_models(&v);
    if list.is_empty() {
        return Err("站点没有返回可用的免费模型".into());
    }
    store_models(&list);
    Ok(list)
}

/// 免费模型白名单校验（路由与 MCP 共用）。
pub fn is_free_model(id: &str) -> bool {
    free_models().iter().any(|m| m.id == id)
}

// ─────────── 游客 Key 池与 0.75M 自动更新 ───────────

#[derive(Clone, Debug, Default)]
pub struct GuestKey {
    pub token: String,
    pub used: u64,
    pub max: u64,
    pub remaining: u64,
    pub at: u64,
}

/// 面板上的三种 Key 状态（颜色由 UI 层映射）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuestKeyStatus {
    /// 已满一小时（或旧配置没有领取时间），上游限制已清空，可复用（黄）
    Available,
    /// 额度正常、仍在使用（绿）
    Active,
    /// 额度耗尽且尚未到重置时间（红）
    Exhausted,
}

/// 旧配置可能没有 `at`，这类 Key 无法证明仍在生效，按可复用处理。
fn key_expired(k: &GuestKey, now: u64) -> bool {
    k.at == 0 || now.saturating_sub(k.at) >= KEY_RESET_SECS
}

fn key_status(k: &GuestKey, now: u64) -> GuestKeyStatus {
    if key_expired(k, now) {
        GuestKeyStatus::Available
    } else if k.remaining == 0 && (k.max > 0 || k.used > 0) {
        GuestKeyStatus::Exhausted
    } else {
        GuestKeyStatus::Active
    }
}

fn mask_token(t: &str) -> String {
    let chars: Vec<char> = t.chars().collect();
    let n = chars.len();
    if n <= 4 {
        return "…".to_string();
    }
    // 短 Key 也保留首尾各一位，避免整行只剩省略号看不出区别。
    if n <= 10 {
        return format!("{}…{}", chars[0], chars[n - 1]);
    }
    let head: String = chars[..6].iter().collect();
    let tail: String = chars[n - 4..].iter().collect();
    format!("{head}…{tail}")
}

pub fn guest_keys() -> Vec<GuestKey> {
    state()["guest_keys"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|k| {
                    let token = k["token"].as_str()?.trim();
                    if token.is_empty() {
                        return None;
                    }
                    Some(GuestKey {
                        token: token.to_string(),
                        used: k["used"].as_u64().unwrap_or(0),
                        max: k["max"].as_u64().unwrap_or(0),
                        remaining: k["remaining"].as_u64().unwrap_or(0),
                        at: k["at"].as_u64().unwrap_or(0),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// 面板展示用：`(脱敏 Key, 已用, 上限, 剩余, 状态)`。
pub fn guest_key_rows() -> Vec<(String, u64, u64, u64, GuestKeyStatus)> {
    let now = now_secs();
    guest_keys()
        .into_iter()
        .map(|k| {
            let status = key_status(&k, now);
            (mask_token(&k.token), k.used, k.max, k.remaining, status)
        })
        .collect()
}

fn store_guest_keys(keys: &[GuestKey]) {
    let mut s = state();
    s["guest_keys"] = json!(keys
        .iter()
        .map(|k| json!({
            "token": k.token,
            "used": k.used,
            "max": k.max,
            "remaining": k.remaining,
            "at": k.at,
        }))
        .collect::<Vec<_>>());
    let _ = set_state(&s);
}

/// 领一份新的游客 Key：`GET /usage?_cb=<随机>`，无 Cookie 时站点会下发
/// `Set-Cookie: mlp_ai_guest_token=...`（必须带随机参数绕过 CDN 缓存）。
/// 响应体同时给出该游客的配额（used / max / remaining）。
fn fetch_guest_key() -> Result<GuestKey, String> {
    let url = format!("{USAGE_URL}?_cb={:016x}", rand::random::<u64>());
    let client = crate::clash::client_for(Some("ptero"))
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(15))
        .user_agent(UA)
        .build()
        .map_err(|e| e.to_string())?;
    let resp = client
        .get(&url)
        .header("Accept", "application/json")
        .header("Cache-Control", "no-cache")
        .send()
        .map_err(|e| format!("领取游客 Key 失败：{e}"))?;
    let status = resp.status();
    let mut token = String::new();
    for raw in resp.headers().get_all("set-cookie") {
        let Ok(text) = raw.to_str() else { continue };
        let Some(pair) = text.split(';').next() else {
            continue;
        };
        if let Some((name, value)) = pair.split_once('=') {
            if name.trim().eq_ignore_ascii_case("mlp_ai_guest_token") {
                let v = value.trim().trim_matches('"');
                if !v.is_empty() {
                    token = v.to_string();
                    break;
                }
            }
        }
    }
    let body = resp.text().unwrap_or_default();
    if !status.is_success() {
        return Err(format!("领取游客 Key HTTP {}", status.as_u16()));
    }
    let v: Value = serde_json::from_str(body.trim()).unwrap_or(Value::Null);
    if token.is_empty() {
        for ptr in ["/token", "/guest_token", "/data/token", "/data/guest_token"] {
            if let Some(t) = v.pointer(ptr).and_then(Value::as_str) {
                let t = t.trim();
                if !t.is_empty() {
                    token = t.to_string();
                    break;
                }
            }
        }
    }
    if token.is_empty() {
        return Err("站点没有下发游客 Key（缺少 Set-Cookie）".into());
    }
    let max = pick_u64(&v, &["/max", "/data/max", "/quota/max", "/usage/max"]);
    let used = pick_u64(&v, &["/used", "/data/used", "/quota/used", "/usage/used"]);
    let remaining = pick_u64_opt(
        &v,
        &[
            "/remaining",
            "/data/remaining",
            "/quota/remaining",
            "/usage/remaining",
        ],
    )
    .unwrap_or_else(|| max.saturating_sub(used));
    Ok(GuestKey {
        token,
        used,
        max,
        remaining,
        at: now_secs(),
    })
}

/// 刷新游客 Key：先遍历已有列表，若有 Key 已满 1 小时（上游限制已清空）
/// 就直接复用它并重置用量；否则领取一个新 Key 加入列表。
pub fn refresh_guest_keys() -> Result<Vec<GuestKey>, String> {
    let now = now_secs();
    let mut keys = guest_keys();
    if let Some(i) = keys.iter().position(|k| key_expired(k, now)) {
        let max = if keys[i].max > 0 {
            keys[i].max
        } else {
            1_000_000
        };
        keys[i].used = 0;
        // 旧配置可能没有 max；复用后补齐，面板才能显示额度进度。
        keys[i].max = max;
        keys[i].remaining = max;
        keys[i].at = now;
        store_guest_keys(&keys);
        return Ok(keys);
    }
    let fresh = fetch_guest_key()?;
    keys.retain(|k| k.token != fresh.token);
    keys.push(fresh);
    if keys.len() > GUEST_KEY_COUNT {
        keys.sort_by_key(|k| k.at);
        keys.drain(0..keys.len() - GUEST_KEY_COUNT);
    }
    store_guest_keys(&keys);
    Ok(keys)
}

pub fn ensure_guest_keys() {
    if guest_keys().is_empty() {
        let _ = refresh_guest_keys();
    }
}

/// 刷新游客 Key（优先复用过期 Key）+ 清空 FAI 宿主记忆里的游客凭据缓存。
pub fn refresh_all() -> Result<Vec<GuestKey>, String> {
    let keys = refresh_guest_keys();
    {
        let mut s = state();
        s["usage"] = json!(0);
        s["refreshes"] = json!(s["refreshes"].as_u64().unwrap_or(0) + 1);
        s["last_refresh"] = json!(now_secs());
        let _ = set_state(&s);
    }
    // FAI 宿主在进程内缓存游客 Cookie；停掉后下一次请求会自动重启并重新领取。
    if crate::capy::running() {
        crate::capy::stop();
    }
    keys
}

/// 记账推进：返回 `(新的本轮累计, 是否触发更新游客 Key)`。
fn usage_after(used: u64, tokens: u64) -> (u64, bool) {
    let next = used.saturating_add(tokens);
    if next >= GUEST_REFRESH_TOKENS {
        (0, true)
    } else {
        (next, false)
    }
}

/// 每次 Ptero 请求结束后记账：累计到 0.75M token 自动更新游客 Key。
pub fn note_usage(model: &str, tokens: u64) {
    if !model.starts_with("ptero/") || tokens == 0 {
        return;
    }
    let mut s = state();
    let (next, hit) = usage_after(s["usage"].as_u64().unwrap_or(0), tokens);
    s["tokens_total"] = json!(s["tokens_total"]
        .as_u64()
        .unwrap_or(0)
        .saturating_add(tokens));
    s["usage"] = json!(next);
    let _ = set_state(&s);
    if hit {
        let _ = refresh_all();
    }
}

/// 面板进度：`(本轮累计, 阈值, 累计刷新次数)`（面板不展示，保留给自检/测试）。
#[allow(dead_code)]
pub fn usage_progress() -> (u64, u64, u64) {
    let s = state();
    (
        s["usage"].as_u64().unwrap_or(0),
        GUEST_REFRESH_TOKENS,
        s["refreshes"].as_u64().unwrap_or(0),
    )
}

// ─────────── 强制依赖 FreeAIControl ───────────

static LAST_ERROR: OnceLock<Mutex<String>> = OnceLock::new();

fn last_error_slot() -> &'static Mutex<String> {
    LAST_ERROR.get_or_init(|| Mutex::new(String::new()))
}

pub fn last_error() -> String {
    last_error_slot()
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default()
}

/// FreeAIControl 宿主是否已安装（Ptero Guest 的强制依赖）。
pub fn fai_installed() -> bool {
    crate::capy::installed()
        && crate::capy::dir()
            .join("plugins")
            .join("ptero.dll")
            .is_file()
}

/// 启动/维持 FAI 宿主 + 游客 Key + 本地 MCP 服务；返回依赖错误。
pub fn ensure_ready() -> Result<(), String> {
    if !crate::capy::installed() {
        return Err(format!(
            "Ptero Guest 强制依赖 FreeAIControl：未找到 {}",
            crate::capy::host_exe().display()
        ));
    }
    if !crate::capy::dir()
        .join("plugins")
        .join("ptero.dll")
        .is_file()
    {
        return Err(format!(
            "Ptero Guest 缺少渠道插件：请把 ptero.dll 放到 {}",
            crate::capy::dir().join("plugins").display()
        ));
    }
    let key = crate::capy::api_key();
    let _ = crate::plugins::save_key("ptero", &key);
    let ws = crate::agent::active_workspace().unwrap_or_else(crate::agent::workspace);
    crate::capy::ensure_host(&ws.display().to_string())?;
    ensure_guest_keys();
    start_mcp();
    Ok(())
}

// ─────────── 启动 / 预热 ───────────

/// 首次启动准备：`fai/plugins/ptero.yml` 模板 + 本机密钥写入凭据管理器。
pub fn seed() {
    let plugins = crate::capy::dir().join("plugins");
    let _ = std::fs::create_dir_all(&plugins);
    let yml = plugins.join("ptero.yml");
    if !yml.exists() {
        let _ = std::fs::write(
            &yml,
            "# Ptero Guest（ptero.pro MLP）插件配置\n\
             # 端点与模型列表已内置；免费模型清单由 01Code 自动从站点拉取。\n\
             # 如需覆盖，可取消注释：\n\
             # endpoint: https://ptero.pro/wp-json/mlp/v1/chat-stream\n\
             # models_url: https://ptero.pro/wp-json/mlp/v1/api-models\n",
        );
    }
    let key = crate::capy::api_key();
    let _ = crate::plugins::save_key("ptero", &key);
}

/// 启动预热：插件启用时后台拉取免费模型与游客 Key，并拉起本地 MCP 服务。
pub fn warm_up() {
    let enabled = crate::plugins::get("ptero")
        .map(|p| p.enabled)
        .unwrap_or(false);
    if !enabled {
        return;
    }
    start_mcp();
    std::thread::spawn(|| {
        let _ = refresh_models();
        ensure_guest_keys();
    });
}

// ─────────── 本地 MCP 服务（Streamable HTTP / JSON-RPC 2.0） ───────────

static MCP_STARTED: AtomicBool = AtomicBool::new(false);
static MCP_UP: AtomicBool = AtomicBool::new(false);
static MCP_ERR: OnceLock<Mutex<String>> = OnceLock::new();

fn mcp_err_slot() -> &'static Mutex<String> {
    MCP_ERR.get_or_init(|| Mutex::new(String::new()))
}

/// `(是否监听中, 错误信息)`，供插件面板显示。
pub fn mcp_status() -> (bool, String) {
    let up = MCP_UP.load(Ordering::Relaxed);
    let err = mcp_err_slot().lock().map(|g| g.clone()).unwrap_or_default();
    (up, err)
}

/// 本地 MCP 服务端点（给用户复制到 MCP 客户端）。
pub fn mcp_url() -> String {
    format!("http://127.0.0.1:{MCP_PORT}{MCP_PATH}")
}

/// 启动本地 MCP 服务（幂等）。绑定 127.0.0.1，只接受本机连接。
pub fn start_mcp() {
    if MCP_STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(|| {
        let listener = match TcpListener::bind(("127.0.0.1", MCP_PORT)) {
            Ok(l) => l,
            Err(e) => {
                if let Ok(mut g) = mcp_err_slot().lock() {
                    *g = format!("本地 MCP 端口 {MCP_PORT} 绑定失败：{e}");
                }
                MCP_STARTED.store(false, Ordering::SeqCst);
                return;
            }
        };
        MCP_UP.store(true, Ordering::Relaxed);
        for conn in listener.incoming() {
            match conn {
                Ok(stream) => {
                    std::thread::spawn(move || handle_conn(stream));
                }
                Err(_) => std::thread::sleep(Duration::from_millis(30)),
            }
        }
        // 监听循环意外退出时释放状态，下次预热/自检可以重新拉起。
        MCP_UP.store(false, Ordering::Relaxed);
        MCP_STARTED.store(false, Ordering::SeqCst);
    });
}

fn handle_conn(mut stream: TcpStream) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));
    let Some((is_get, body)) = read_http_body(&mut stream) else {
        return;
    };
    if is_get {
        // GET /health：给客户端一个明确的可达性应答，而不是 JSON 解析错误。
        let resp = json!({"status": "ok", "service": "ptero-guest"});
        let _ = write_http_json(&mut stream, &resp.to_string());
        return;
    }
    let req: Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(_) => {
            let resp = json!({
                "jsonrpc": "2.0", "id": null,
                "error": {"code": -32700, "message": "Parse error"}
            });
            let _ = write_http_json(&mut stream, &resp.to_string());
            return;
        }
    };
    match handle_mcp_json(&req) {
        Some(resp) => {
            let _ = write_http_json(&mut stream, &resp.to_string());
        }
        None => {
            // 通知（无 id）不需要响应体
            let _ = write_http_empty(&mut stream);
        }
    }
}

/// 读一个 HTTP/1.1 请求（支持 POST /mcp 与 GET /health），返回 `(是否 GET, JSON 请求体)`。
fn read_http_body(stream: &mut TcpStream) -> Option<(bool, Vec<u8>)> {
    let mut buf = Vec::with_capacity(4096);
    let mut tmp = [0u8; 4096];
    let (header_end, body_start);
    loop {
        let n = stream.read(&mut tmp).ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(bounds) = header_bounds(&buf) {
            (header_end, body_start) = bounds;
            break;
        }
        if buf.len() > 128 * 1024 {
            return None;
        }
    }
    let head = String::from_utf8_lossy(&buf[..header_end]).to_string();
    let mut lines = head.split(['\r', '\n']).filter(|s| !s.is_empty());
    let first = lines.next().unwrap_or("");
    let is_get = first.starts_with("GET ");
    let mut content_len = 0usize;
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") {
                content_len = v.trim().parse().unwrap_or(0).min(8 * 1024 * 1024);
            }
        }
    }
    if is_get {
        // GET：本地 MCP 只做健康检查，不解析 body
        return Some((true, Vec::new()));
    }
    let mut body = buf[body_start..].to_vec();
    while body.len() < content_len {
        let n = stream.read(&mut tmp).ok()?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&tmp[..n]);
    }
    // 没有 Content-Length 时（例如分块传输）保留已读到的整段，不截断成空。
    if content_len > 0 {
        body.truncate(content_len);
    }
    Some((false, body))
}

/// 兼容 CRLF / LF 两种请求头分隔。
fn header_bounds(buf: &[u8]) -> Option<(usize, usize)> {
    if let Some(p) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
        return Some((p, p + 4));
    }
    buf.windows(2)
        .position(|w| w == b"\n\n")
        .map(|p| (p, p + 2))
}

fn write_http_json(stream: &mut TcpStream, body: &str) -> std::io::Result<()> {
    write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nMcp-Session-Id: ptero-guest\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    )?;
    stream.flush()
}

fn write_http_empty(stream: &mut TcpStream) -> std::io::Result<()> {
    write!(
        stream,
        "HTTP/1.1 202 Accepted\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    )?;
    stream.flush()
}

fn mcp_tools() -> Value {
    json!([
        {
            "name": "ptero_guest_models",
            "description": "列出 Ptero Guest 当前可用的免费模型（自动从 ptero.pro 拉取，只含免费模型）。",
            "inputSchema": {"type": "object", "properties": {}}
        },
        {
            "name": "ptero_guest_chat",
            "description": "用指定的 Ptero Guest 免费模型对话；请求经本机 FreeAIControl 转发到 ptero.pro。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "model": {"type": "string", "description": "免费模型 ID（可先调用 ptero_guest_models 查询；缺省用第一个）"},
                    "prompt": {"type": "string", "description": "用户消息"}
                },
                "required": ["prompt"]
            }
        }
    ])
}

/// 处理一条 MCP JSON-RPC 消息；通知类返回 `None`。
pub fn handle_mcp_json(req: &Value) -> Option<Value> {
    let method = req["method"].as_str().unwrap_or("");
    let id = req.get("id").cloned().unwrap_or(Value::Null);
    if method.starts_with("notifications/") || req.get("id").is_none() {
        return None;
    }
    let result = match method {
        "initialize" => {
            // 回显客户端请求的协议版本，兼容使用 2025-06-18 等新版本的 MCP 客户端。
            let version = req["params"]["protocolVersion"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("2024-11-05")
                .to_string();
            json!({
                "protocolVersion": version,
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "ptero-guest", "version": env!("CARGO_PKG_VERSION")}
            })
        }
        "ping" => json!({}),
        "tools/list" => json!({"tools": mcp_tools()}),
        "tools/call" => {
            let name = req["params"]["name"].as_str().unwrap_or("");
            let args = &req["params"]["arguments"];
            match tool_call(name, args) {
                Ok(text) => json!({
                    "content": [{"type": "text", "text": text}],
                    "isError": false
                }),
                Err(e) => json!({
                    "content": [{"type": "text", "text": e}],
                    "isError": true
                }),
            }
        }
        _ => {
            return Some(json!({
                "jsonrpc": "2.0", "id": id,
                "error": {"code": -32601, "message": format!("Method not found: {method}")}
            }));
        }
    };
    Some(json!({"jsonrpc": "2.0", "id": id, "result": result}))
}

fn tool_call(name: &str, args: &Value) -> Result<String, String> {
    match name {
        "ptero_guest_models" => {
            let list = free_models();
            let mut out = String::from("Ptero Guest 免费模型：\n");
            for (i, m) in list.iter().enumerate() {
                out.push_str(&format!(
                    "{}. {} — {}{}\n",
                    i + 1,
                    m.id,
                    m.label,
                    if m.vision { "（支持图片）" } else { "" }
                ));
            }
            Ok(out)
        }
        "ptero_guest_chat" => {
            let prompt = args["prompt"]
                .as_str()
                .or_else(|| args["message"].as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or("缺少 prompt")?;
            let list = free_models();
            if list.is_empty() {
                return Err("没有可用的免费模型".into());
            }
            let model = args["model"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(&list[0].id);
            if !is_free_model(model) {
                return Err(format!("{model} 不是 Ptero Guest 免费模型"));
            }
            ensure_ready()?;
            chat_via_fai(model, prompt)
        }
        _ => Err(format!("未知工具：{name}")),
    }
}

/// MCP 工具调用走本机 FAI（与 01Code 聊天同一条链路），返回助手文本。
fn chat_via_fai(model: &str, prompt: &str) -> Result<String, String> {
    let key = crate::capy::api_key();
    let url = format!("http://127.0.0.1:{}/v1/chat/completions", crate::capy::PORT);
    let client = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(180))
        .user_agent(crate::gateway::CLIENT)
        .build()
        .map_err(|e| e.to_string())?;
    let body = json!({
        "model": format!("ptero/{model}"),
        "messages": [{"role": "user", "content": prompt}],
        "stream": false
    });
    let resp = client
        .post(&url)
        .bearer_auth(&key)
        .json(&body)
        .send()
        .map_err(|e| format!("调用本机 FreeAIControl 失败：{e}"))?;
    let status = resp.status();
    let text = resp.text().unwrap_or_default();
    if !status.is_success() {
        return Err(format!(
            "Ptero Guest 请求失败（HTTP {}）：{}",
            status.as_u16(),
            text.chars().take(300).collect::<String>()
        ));
    }
    let v: Value = serde_json::from_str(&text).map_err(|e| format!("响应不是 JSON：{e}"))?;
    if let Some(total) = v["usage"]["total_tokens"].as_u64() {
        note_usage(&format!("ptero/{model}"), total);
    }
    let content = v["choices"][0]["message"]["content"]
        .as_str()
        .unwrap_or("")
        .to_string();
    if content.trim().is_empty() {
        return Err("模型没有返回文本".into());
    }
    Ok(content)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn free_models_filter_keeps_only_free() {
        let v = json!({
            "models": [
                {"id": "free-a:x", "name": "Free A", "is_free": true, "premium_only": false, "supports_images": true},
                {"id": "paid-b:y", "name": "Paid B", "is_free": false, "premium_only": false},
                {"id": "premium-c:z", "name": "Premium C", "is_free": true, "premium_only": true},
                {"id": "", "name": "empty", "is_free": true}
            ]
        });
        let list = parse_free_models(&v);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, "free-a:x");
        assert!(list[0].free);
        assert!(list[0].vision);
    }

    #[test]
    fn free_models_accept_wrapped_and_string_numbers() {
        let wrapped = json!({
            "data": {"models": [{
                "model": "wrapped:x", "label": "Wrapped", "is_free": true,
                "context_length": "128000", "vision": true
            }]}
        });
        let list = parse_free_models(&wrapped);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, "wrapped:x");
        assert_eq!(list[0].label, "Wrapped");
        assert_eq!(list[0].ctx, 128_000);
        assert!(list[0].vision);

        let bare = json!([{"id": "bare:x", "is_free": true}]);
        assert_eq!(parse_free_models(&bare)[0].id, "bare:x");
    }

    #[test]
    fn numeric_picker_keeps_explicit_zero() {
        let v = json!({"remaining": 0, "data": {"remaining": 999}});
        // 显式 0（额度耗尽）不能被后面的兜底值覆盖。
        assert_eq!(pick_u64(&v, &["/remaining", "/data/remaining"]), 0);
    }

    #[test]
    fn usage_reaches_three_quarters_then_resets() {
        assert_eq!(usage_after(0, 100), (100, false));
        assert_eq!(usage_after(749_000, 999), (749_999, false));
        assert_eq!(usage_after(749_000, 1_000), (0, true));
        assert_eq!(usage_after(0, 750_000), (0, true));
    }

    #[test]
    fn stale_key_is_reused_before_fetching_new() {
        crate::agent::with_home("ptero-reuse", |_| {
            let now = now_secs();
            store_guest_keys(&[GuestKey {
                token: "oldkey1234567890".into(),
                used: 900_000,
                max: 1_000_000,
                remaining: 100_000,
                at: now - KEY_RESET_SECS - 10,
            }]);
            let keys = refresh_guest_keys().expect("过期 Key 应可直接复用");
            assert_eq!(keys.len(), 1);
            assert_eq!(keys[0].token, "oldkey1234567890");
            assert_eq!(keys[0].used, 0);
            assert_eq!(keys[0].remaining, 1_000_000);
            // 复用后领取时间刷新为当前，重新进入「已生效」
            assert_eq!(guest_key_rows()[0].4, GuestKeyStatus::Active);
        });
    }

    #[test]
    fn guest_key_status_covers_available_active_exhausted() {
        crate::agent::with_home("ptero-status", |_| {
            let now = now_secs();
            store_guest_keys(&[
                GuestKey {
                    token: "available1234567890".into(),
                    used: 1_000_000,
                    max: 1_000_000,
                    remaining: 0,
                    at: now.saturating_sub(KEY_RESET_SECS),
                },
                GuestKey {
                    token: "active1234567890".into(),
                    used: 10,
                    max: 1_000_000,
                    remaining: 999_990,
                    at: now,
                },
                GuestKey {
                    token: "exhausted1234567890".into(),
                    used: 1_000_000,
                    max: 1_000_000,
                    remaining: 0,
                    at: now,
                },
                GuestKey {
                    token: "legacy1234567890".into(),
                    used: 5,
                    max: 1_000_000,
                    remaining: 999_995,
                    at: 0,
                },
            ]);
            let rows = guest_key_rows();
            assert_eq!(rows[0].4, GuestKeyStatus::Available);
            assert_eq!(rows[1].4, GuestKeyStatus::Active);
            assert_eq!(rows[2].4, GuestKeyStatus::Exhausted);
            // 旧配置没有领取时间时，按可复用（黄）显示，避免永远卡在生效中。
            assert_eq!(rows[3].4, GuestKeyStatus::Available);
        });
    }

    #[test]
    fn guest_keys_roundtrip_in_isolated_home() {
        crate::agent::with_home("ptero-keys", |_| {
            store_guest_keys(&[
                GuestKey {
                    token: "abcdef123456789xyz".into(),
                    used: 10,
                    max: 1_000_000,
                    remaining: 999_990,
                    at: 1,
                },
                GuestKey {
                    token: "secondkey12345678".into(),
                    used: 0,
                    max: 1_000_000,
                    remaining: 1_000_000,
                    at: 2,
                },
            ]);
            let keys = guest_keys();
            assert_eq!(keys.len(), 2);
            assert_eq!(keys[0].token, "abcdef123456789xyz");
            assert_eq!(keys[0].max, 1_000_000);
            let rows = guest_key_rows();
            assert_eq!(rows.len(), 2);
            // 脱敏后不应出现完整 token
            assert!(!rows[0].0.contains("123456789xyz"));
            assert!(rows[0].0.contains('…'));
            // 记账：未到阈值只累加
            note_usage("ptero/free-model", 1_234);
            assert_eq!(usage_progress().0, 1_234);
            assert_eq!(usage_progress().2, 0);
            // 非 ptero 模型不参与记账
            note_usage("capy/xxx", 999_999);
            assert_eq!(usage_progress().0, 1_234);
        });
    }

    #[test]
    fn mcp_initialize_and_tools_list_are_valid_jsonrpc() {
        let init = handle_mcp_json(&json!({
            "jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": {"protocolVersion": "2024-11-05"}
        }))
        .expect("initialize 应有响应");
        assert_eq!(init["result"]["serverInfo"]["name"], "ptero-guest");
        assert!(init["result"]["capabilities"]["tools"].is_object());

        // 通知不应回包
        assert!(handle_mcp_json(&json!({
            "jsonrpc": "2.0", "method": "notifications/initialized"
        }))
        .is_none());

        let tools = handle_mcp_json(&json!({
            "jsonrpc": "2.0", "id": 2, "method": "tools/list"
        }))
        .expect("tools/list 应有响应");
        let names: Vec<&str> = tools["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|t| t["name"].as_str())
            .collect();
        assert!(names.contains(&"ptero_guest_models"));
        assert!(names.contains(&"ptero_guest_chat"));

        let unknown =
            handle_mcp_json(&json!({"jsonrpc": "2.0", "id": 3, "method": "nope"})).unwrap();
        assert_eq!(unknown["error"]["code"], -32601);
    }

    #[test]
    fn mcp_initialize_echoes_client_protocol_version() {
        let resp = handle_mcp_json(&json!({
            "jsonrpc": "2.0", "id": 9, "method": "initialize",
            "params": {"protocolVersion": "2025-06-18"}
        }))
        .unwrap();
        assert_eq!(resp["result"]["protocolVersion"], "2025-06-18");
    }

    #[test]
    fn http_header_bounds_accept_crlf_and_lf() {
        assert_eq!(
            header_bounds(b"POST /mcp HTTP/1.1\r\nContent-Length: 2\r\n\r\n{}"),
            Some((37, 41))
        );
        assert_eq!(
            header_bounds(b"POST /mcp HTTP/1.1\nContent-Length: 2\n\n{}"),
            Some((36, 38))
        );
    }

    #[test]
    fn short_tokens_keep_first_and_last_char() {
        assert_eq!(mask_token("abc"), "…");
        assert_eq!(mask_token("abcdefgh"), "a…h");
        assert!(mask_token("abcdef123456789xyz").starts_with("abcdef…"));
    }

    #[test]
    fn ptero_mcp_stress_handles_many_concurrent_requests() {
        use std::sync::Arc;
        let stop = Arc::new(AtomicBool::new(false));
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().unwrap();
        listener.set_nonblocking(true).unwrap();
        let stop_clone = stop.clone();
        let server = std::thread::spawn(move || {
            while !stop_clone.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let body = json!({
                            "jsonrpc": "2.0", "id": 1, "method": "tools/list"
                        })
                        .to_string();
                        let req = format!(
                            "POST /mcp HTTP/1.1\r\nHost: {addr}\r\nContent-Length: {}\r\n\r\n{}",
                            body.len(),
                            body
                        );
                        let _ = stream.write_all(req.as_bytes());
                        let _ = stream.flush();
                        let mut buf = [0u8; 512];
                        let _ = stream.read(&mut buf);
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(2));
                    }
                    Err(_) => break,
                }
            }
        });
        let mut threads = Vec::new();
        for _ in 0..16 {
            threads.push(std::thread::spawn(move || {
                for _ in 0..12 {
                    let resp = handle_mcp_json(&json!({
                        "jsonrpc": "2.0", "id": 7, "method": "tools/list"
                    }))
                    .unwrap();
                    assert_eq!(resp["jsonrpc"], "2.0");
                    assert!(resp["result"]["tools"].is_array());
                }
            }));
        }
        for t in threads {
            t.join().unwrap();
        }
        stop.store(true, Ordering::Relaxed);
        let _ = server.join();
    }
}
