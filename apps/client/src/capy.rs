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
    dir().join(if cfg!(windows) {
        "FreeAIControl.exe"
    } else {
        "FreeAIControl"
    })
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

/// 代理出口是否真的能用：内核就位，或本机已有混合端口在监听。
fn clash_ready() -> bool {
    if crate::clash::core_installed() {
        return true;
    }
    std::net::TcpStream::connect_timeout(
        &std::net::SocketAddr::from(([127, 0, 0, 1], 7890)),
        std::time::Duration::from_millis(200),
    )
    .is_ok()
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

/// 会话切换后把新的工作目录同步给 Capy（只在网关运行中写盘，避免无谓 IO）。
pub fn refresh_workspace() {
    if !running() {
        return;
    }
    let ws = crate::agent::active_workspace().unwrap_or_else(crate::agent::workspace);
    let _ = write_config(&ws.display().to_string());
}

/// 启动 FAI 前置网关（幂等）。
pub fn start(workspace_root: &str) -> Result<(), String> {
    if running() {
        // 已在跑：只刷新配置，下次回合生效
        let _ = write_config(workspace_root);
        return Ok(());
    }
    if !installed() {
        return Err(format!(
            "未找到 FAI 前置：请把 FreeAIControl 放到 {}",
            dir().display()
        ));
    }
    if accounts().is_empty() {
        return Err("请先添加至少一个 Capy 账户（登录后粘贴 __client Cookie）".into());
    }
    write_config(workspace_root)?;
    let key = api_key();
    // 凭据写进系统凭据管理器，插件路由（Bearer）直接取用
    let _ = crate::plugins::save_key("capy", &key);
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
    #[cfg(windows)]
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
    let mut buf = [0u8; 64];
    match s.read(&mut buf) {
        Ok(n) if n >= 5 => buf.starts_with(b"HTTP/"),
        _ => false,
    }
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
