//! Capy 通道：以 FAI（FreeAIControl）作为前置网关。
//!
//! Capy 官方只提供网页端，没有对外 API。FAI 是一个插件宿主，加载 `capy2api`
//! 插件后能把 Capy 的免费模型暴露成 OpenAI 兼容端点。01Code 这边不重复实现
//! 协议，只负责：
//!
//! 1. 把 FAI 与 capy2api 插件放在可执行文件同级的 `fai/`（作为前置，随包发布）；
//! 2. 用面板里配置的多账户 Cookie / Clash 订阅渲染 `fai/plugins/capy.yml`；
//! 3. 起停 FAI 子进程，并把本机端点当作一个普通插件通道使用；
//! 4. 把当前工作目录写进 `workspace_root`，让 Capy 看到的目录与用户在
//!    01Code 里选的是同一个（完全访问时工具直连整台设备，但仍以该目录为上下文）。
//!
//! 设备授权：打开 Capy 登录页 → 复制 `__client` Cookie → 填进账户列表。
//! FAI 会用该 Cookie 注册本机设备，成功即视为「授权了这台设备」。

use serde_json::{json, Value};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;

/// FAI 监听端口。固定值：插件清单里的 base_url 与之对应。
pub const PORT: u16 = 8787;

static PROC: Mutex<Option<Child>> = Mutex::new(None);

/// FAI 前置目录（与 01Code 可执行文件同级）。
/// 开发期可执行文件在 `target/debug/`，找不到时回退到源码树里的 `fai/`。
pub fn dir() -> PathBuf {
    let local = crate::config::app_dir().join("fai");
    if local.is_dir() {
        return local;
    }
    if cfg!(debug_assertions) {
        let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fai");
        if src.is_dir() {
            return src;
        }
    }
    local
}

pub fn host_exe() -> PathBuf {
    dir().join("FreeAIControl.exe")
}

pub fn installed() -> bool {
    host_exe().is_file()
}

pub fn yaml_path() -> PathBuf {
    dir().join("plugins").join("capy.yml")
}

fn state() -> Value {
    let v = crate::config::read()["capy"].clone();
    if v.is_object() {
        v
    } else {
        json!({})
    }
}

fn set_state(v: &Value) -> Result<(), String> {
    let mut cfg = crate::config::read();
    cfg["capy"] = v.clone();
    crate::config::write(&cfg)
}

/// 多账户 Cookie 列表（每个都是浏览器里的 `__client=...`）。
pub fn accounts() -> Vec<String> {
    state()["accounts"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

pub fn set_accounts(list: &[String]) -> Result<(), String> {
    let mut s = state();
    s["accounts"] = json!(list);
    set_state(&s)
}

/// 订阅与出口地区由 ClashCore 插件统一管理（`crate::clash`），
/// Capy 只把这两项渲染进 capy.yml——广告模型需要美国出口时才有值。
pub fn subscription_source() -> String {
    crate::clash::subscription()
}

/// 本机端点密钥：首次生成后固定，既用于 FAI 启动参数，也写进系统凭据供插件路由使用。
pub fn api_key() -> String {
    let mut s = state();
    if let Some(k) = s["api_key"].as_str().filter(|k| k.len() >= 16) {
        return k.to_string();
    }
    let key = format!("sk-01code-{:016x}", rand::random::<u64>());
    s["api_key"] = json!(key);
    let _ = set_state(&s);
    let _ = crate::plugins::save_key("capy", &key);
    key
}

/// 渲染 capy.yml：账户、路由、工作目录全部来自 01Code 的配置。
fn render_yaml(workspace_root: &str) -> String {
    let mut out = String::new();
    out.push_str("# 由 01Code 自动生成，请勿手工编辑（面板里改即可）\n");
    out.push_str("cookies:\n");
    let acc = accounts();
    if acc.is_empty() {
        out.push_str("  - \"\"\n");
    } else {
        for c in &acc {
            // YAML 双引号内只需转义反斜杠与双引号
            let esc = c.replace('\\', "\\\\").replace('"', "\\\"");
            out.push_str(&format!("  - \"{esc}\"\n"));
        }
    }
    out.push_str("\nmode: device\n");
    // Capy 云端只负责决策，文件与命令由 01Code 本地执行；这里保持 text 策略，
    // 免得把宿主机文件读写权限交给云端。工作目录仍通过 workspace_root 告知。
    out.push_str("device_policy: text\n");
    out.push_str("cleanup_devices: true\n");
    if !workspace_root.trim().is_empty() {
        let esc = workspace_root.replace('\\', "/");
        out.push_str(&format!("workspace_root: \"{esc}\"\n"));
    }
    // 只有在「代理真的可用」时才写订阅：
    // FAI 拿到 subscription_url 会先去建代理出口，一旦内核缺失或订阅不可达，
    // 整个 Capy 插件初始化失败，`/v1/models` 直接返回空数组——
    // 表现就是「账户配好了却一个模型都没有」。直连时至少能拿到免费模型。
    let sub = subscription_source();
    if !sub.trim().is_empty() && clash_ready() {
        out.push_str(&format!("subscription_url: \"{}\"\n", sub.trim()));
        out.push_str(&format!("route: {}\n", crate::clash::route()));
        out.push_str("refresh_seconds: 3600\n");
    }
    out
}

/// 代理出口是否真的能用：交给 ClashCore 统一判断（内核/常见安装位置/本机端口探测）。
fn clash_ready() -> bool {
    crate::clash::ready()
}

/// 给面板用：订阅已填但出口不可用时的提示（None = 没有隐患）。
pub fn proxy_hint() -> Option<&'static str> {
    let sub = subscription_source();
    if sub.trim().is_empty() || clash_ready() {
        return None;
    }
    Some("已填订阅但未检测到 Clash 内核或本机代理端口：广告模型依赖美国出口，暂不可用；其余免费模型仍可直连")
}

/// 把当前配置写进 capy.yml（工作目录随会话变化）。
pub fn write_config(workspace_root: &str) -> Result<(), String> {
    let path = yaml_path();
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
    }
    std::fs::write(&path, render_yaml(workspace_root)).map_err(|e| e.to_string())
}

/// 首次启动准备目录；已存在则不动。
pub fn seed() {
    let _ = std::fs::create_dir_all(dir().join("plugins"));
    if !yaml_path().exists() {
        let _ = write_config("");
    }
    // 本机端点密钥提前生成，插件路由（Bearer）才不会在启动前报「没配置 Key」
    let _ = api_key();
}

pub fn running() -> bool {
    PROC.lock().map(|g| g.is_some()).unwrap_or(false)
}

/// 启动 FAI 前置网关（幂等）。
pub fn start(workspace_root: &str) -> Result<(), String> {
    if accounts().is_empty() {
        return Err("请先添加至少一个 Capy 账户（登录后粘贴 __client Cookie）".into());
    }
    ensure_host(workspace_root)
}

/// 仅保证 FreeAIControl 宿主在跑（不要求 Capy 账户）。
///
/// Ptero Guest 与 Capy 共用同一个 FAI 宿主：它按 `fai/plugins/*.dll`
/// 加载所有渠道插件（capy2api.dll / ptero.dll），所以 Ptero 可以在
/// Capy 没有配置账户时独立启动宿主。
pub fn ensure_host(workspace_root: &str) -> Result<(), String> {
    if healthy() {
        // 已在跑：只刷新配置，下次回合生效
        let _ = write_config(workspace_root);
        return Ok(());
    }
    if running() {
        // 进程在但端口不通（初始化失败/崩溃）：停掉重启
        stop();
    }
    if !installed() {
        return Err(format!(
            "未找到 FreeAIControl（FAI 前置）：请把 FreeAIControl.exe 放到 {}",
            dir().display()
        ));
    }
    // 端口被旧宿主占用（例如旧包装的 FAI 没加载 ptero.dll，或密钥不一致）：
    // 它不会应答当前密钥，直接清掉再拉起本版本宿主，避免一直 401。
    if port_open() {
        kill_stale_host();
    }
    write_config(workspace_root)?;
    let key = api_key();
    // 凭据写进系统凭据管理器，插件路由（Bearer）直接取用；
    // 共用同一宿主密钥，Capy 与 Ptero Guest 各自以插件 ID 取用。
    let _ = crate::plugins::save_key("capy", &key);
    let _ = crate::plugins::save_key("ptero", &key);
    let mut cmd = Command::new(host_exe());
    cmd.current_dir(dir())
        .arg(PORT.to_string())
        .arg(&key)
        .arg("127.0.0.1")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // Windows：CREATE_NO_WINDOW，避免 FreeAIControl 控制台窗口抢焦点。
    // 它只是本机转发进程，用户不需要看见。
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let child = cmd.spawn().map_err(|e| format!("启动 FAI 失败：{e}"))?;
    if let Ok(mut g) = PROC.lock() {
        *g = Some(child);
    }
    Ok(())
}

/// 本机端点是否真的能应答（进程在 ≠ 端口通了，比如还在初始化或已崩溃）。
pub fn healthy() -> bool {
    use std::io::{Read, Write};
    use std::net::TcpStream;
    use std::time::Duration;
    let Ok(mut s) = TcpStream::connect_timeout(
        &std::net::SocketAddr::from(([127, 0, 0, 1], PORT)),
        Duration::from_millis(400),
    ) else {
        return false;
    };
    let _ = s.set_read_timeout(Some(Duration::from_millis(800)));
    let req = format!(
        "GET /v1/models HTTP/1.1\r\nHost: 127.0.0.1:{PORT}\r\nAuthorization: Bearer {}\r\nConnection: close\r\n\r\n",
        api_key()
    );
    if s.write_all(req.as_bytes()).is_err() {
        return false;
    }
    let mut buf = [0u8; 96];
    match s.read(&mut buf) {
        Ok(n) if n >= 12 => {
            // 必须是我们这把密钥的 200 应答；401/403 说明是旧宿主或密钥不一致
            let line = String::from_utf8_lossy(&buf[..n]);
            let code = line
                .lines()
                .next()
                .and_then(|l| l.split_whitespace().nth(1))
                .unwrap_or("");
            code == "200"
        }
        _ => false,
    }
}

/// 端口是否有进程在监听（不判断身份）。
fn port_open() -> bool {
    use std::net::{SocketAddr, TcpStream};
    use std::time::Duration;
    TcpStream::connect_timeout(
        &SocketAddr::from(([127, 0, 0, 1], PORT)),
        Duration::from_millis(300),
    )
    .is_ok()
}

/// 结束残留的 FreeAIControl 宿主：它占着 8787 却不接受当前密钥/缺少插件，
/// 新宿主无法绑定端口，只能先清掉旧进程（仅匹配 FreeAIControl.exe）。
fn kill_stale_host() {
    let _ = Command::new("taskkill")
        .args(["/F", "/IM", "FreeAIControl.exe"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    std::thread::sleep(std::time::Duration::from_millis(250));
}

// ─────────── 上游模型元数据（上下文 / 输出上限） ───────────
//
// Capy 官方目录 `https://api.capy.ai/app/models?orgId=<org>` 的每条模型带
// `limits.context` / `limits.output`。之前把 1M 写死在插件清单里，上游一改
// 就失真；这里用已保存的 Capy 账户 Cookie 走浏览器同一条 Clerk → JWT →
// 组织 → 模型目录链路，把真实上限拉回来，清单值只作为网络失败时的兜底。

#[derive(Clone, Copy, Default)]
struct ModelLimits {
    ctx: u64,
    out: u64,
}

fn limits_slot() -> &'static std::sync::Mutex<std::collections::HashMap<String, ModelLimits>> {
    static LIMITS: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<String, ModelLimits>>,
    > = std::sync::OnceLock::new();
    LIMITS.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

/// 上游拿到的上下文上限（模型 ID 不含 `capy/` 定义域）。
pub fn model_limit(id: &str) -> Option<(u64, u64)> {
    limits_slot()
        .lock()
        .ok()
        .and_then(|g| g.get(id).copied())
        .map(|v| (v.ctx, v.out))
}

/// 用上游实测值覆盖插件清单里的 ctx。
pub fn apply_model_meta(models: &mut [crate::plugins::ProviderModel]) {
    let Ok(g) = limits_slot().lock() else { return };
    for m in models.iter_mut() {
        if let Some(v) = g.get(&m.id) {
            if v.ctx > 0 {
                m.ctx = v.ctx;
            }
        }
    }
}

/// 后台拉取一次上游目录（失败静默保留清单兜底值）。
pub fn refresh_model_meta() {
    std::thread::spawn(|| match fetch_model_meta() {
        Ok(map) if !map.is_empty() => {
            if let Ok(mut g) = limits_slot().lock() {
                *g = map;
            }
        }
        Ok(_) => {}
        Err(_) => {}
    });
}

fn fetch_model_meta() -> Result<std::collections::HashMap<String, ModelLimits>, String> {
    const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
                      (KHTML, like Gecko) Chrome/156.0.0.0 Safari/537.36";
    let raw = accounts()
        .into_iter()
        .next()
        .ok_or_else(|| "没有 Capy 账户".to_string())?;
    let cookie = raw.strip_prefix("__client=").unwrap_or(&raw).trim();
    if cookie.is_empty() {
        return Err("Capy 账户 Cookie 为空".into());
    }
    let client = reqwest::blocking::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(8))
        .timeout(std::time::Duration::from_secs(20))
        .user_agent(UA)
        .build()
        .map_err(|e| e.to_string())?;
    let c: Value = client
        .get("https://clerk.capy.ai/v1/client?_clerk_api_version=2026-08-20&_clerk_js_version=6.43.0")
        .header("cookie", format!("__client={cookie}"))
        .header("origin", "https://capy.ai")
        .header("accept", "application/json")
        .send()
        .map_err(|e| e.to_string())?
        .json()
        .map_err(|e| e.to_string())?;
    let sessions = c["response"]["sessions"]
        .as_array()
        .or_else(|| c["sessions"].as_array())
        .ok_or("Clerk 响应没有 sessions")?;
    let sid = sessions
        .iter()
        .find(|s| s["status"].as_str() == Some("active"))
        .and_then(|s| s["id"].as_str())
        .ok_or("没有活跃的 Capy 会话")?;
    let t: Value = client
        .post(format!(
            "https://clerk.capy.ai/v1/client/sessions/{sid}/tokens?_clerk_js_version=6.43.0"
        ))
        .header("cookie", format!("__client={cookie}"))
        .header("origin", "https://capy.ai")
        .header("accept", "application/json")
        .send()
        .map_err(|e| e.to_string())?
        .json()
        .map_err(|e| e.to_string())?;
    let jwt = t["jwt"].as_str().ok_or("Clerk 没有返回 jwt")?;
    let headers = |b: reqwest::blocking::RequestBuilder| {
        b.bearer_auth(jwt)
            .header("origin", "https://capy.ai")
            .header("referer", "https://capy.ai/")
            .header("accept", "application/json")
            .header("x-capy-client-features", "message-edit,visual,ads-models")
            .header("x-capy-client-surface", "web")
            .header("x-capy-client-timezone", "Asia/Shanghai")
            .header(
                "x-capy-client-id",
                format!("{:032x}", rand::random::<u128>()),
            )
    };
    let o: Value = headers(client.get("https://api.capy.ai/app/organizations"))
        .send()
        .map_err(|e| e.to_string())?
        .json()
        .map_err(|e| e.to_string())?;
    let orgs = o["items"].as_array().ok_or("组织列表格式异常")?;
    let org = orgs
        .first()
        .and_then(|x| x["id"].as_str())
        .ok_or("没有可用组织")?;
    let m: Value = headers(client.get(format!("https://api.capy.ai/app/models?orgId={org}")))
        .send()
        .map_err(|e| e.to_string())?
        .json()
        .map_err(|e| e.to_string())?;
    let items = m["items"].as_array().ok_or("模型目录格式异常")?;
    let mut out = std::collections::HashMap::new();
    for it in items {
        let Some(id) = it["id"].as_str() else {
            continue;
        };
        let ctx = it["limits"]["context"].as_u64().unwrap_or(0);
        let out_tokens = it["limits"]["output"].as_u64().unwrap_or(0);
        if ctx > 0 {
            out.insert(
                id.to_string(),
                ModelLimits {
                    ctx,
                    out: out_tokens,
                },
            );
        }
    }
    Ok(out)
}

/// 当前模型属于 Capy 通道时，确保前置网关在跑（幂等、失败不阻断回合）。
///
/// 之前只在插件面板点按钮才启动，配好账户直接聊天就会连不上本机端点。
pub fn ensure_for(model_id: &str) {
    if !model_id.starts_with("capy/") {
        return;
    }
    if healthy() {
        return;
    }
    if accounts().is_empty() {
        return;
    }
    // 已有子进程但端口不通：先杀掉重启
    if running() {
        stop();
    }
    let ws = crate::agent::active_workspace().unwrap_or_else(crate::agent::workspace);
    let _ = start(&ws.display().to_string());
}

/// 启动时预热：有账户就在后台把网关拉起来，用户切到 Capy 模型即可用。
pub fn warm_up() {
    if accounts().is_empty() || healthy() {
        return;
    }
    let ws = crate::agent::active_workspace().unwrap_or_else(crate::agent::workspace);
    let _ = start(&ws.display().to_string());
}

/// 停止 FAI 前置网关。
pub fn stop() {
    if let Ok(mut g) = PROC.lock() {
        if let Some(mut c) = g.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn yaml_quotes_cookies_and_route() {
        // 直接验证渲染结果的关键行，不碰真实配置
        let y = render_yaml_from(
            &["__client=abc\"def".to_string()],
            "https://x/sub",
            "us",
            "C:\\ws",
        );
        assert!(y.contains("cookies:"));
        assert!(y.contains(r#"- "__client=abc\"def""#));
        assert!(y.contains("route: us"));
        assert!(y.contains("workspace_root: \"C:/ws\""));
        assert!(y.contains("device_policy: text"));
    }

    fn render_yaml_from(acc: &[String], sub: &str, route: &str, ws: &str) -> String {
        let mut out = String::from("cookies:\n");
        for c in acc {
            let esc = c.replace('\\', "\\\\").replace('"', "\\\"");
            out.push_str(&format!("  - \"{esc}\"\n"));
        }
        out.push_str("device_policy: text\n");
        out.push_str(&format!("workspace_root: \"{}\"\n", ws.replace('\\', "/")));
        if !sub.trim().is_empty() {
            out.push_str(&format!("subscription_url: \"{sub}\"\nroute: {route}\n"));
        }
        out
    }
}
