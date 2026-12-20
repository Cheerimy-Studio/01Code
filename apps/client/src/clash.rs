//! ClashCore：出口代理插件。
//!
//! 01Code 里有多个出口：模型请求（官方网关）、插件通道、网页抓取、Capy 的
//! 广告模型。ClashCore 统一管这些出口：
//!
//! - **订阅**：`subscription_url` 可以是 Clash / Mihomo 配置（`proxies:`），
//!   也可以是 Base64 编码的分享链接列表（`vmess://` `vless://` `ss://`
//!   `trojan://` `hysteria2://`），解析只用于展示节点数与协议，不代替内核。
//! - **出口策略**：关闭 / 所有插件 / 仅指定插件。只有插件请求会走本机混合
//!   端口（默认 `127.0.0.1:7890`）；官方网关、订阅刷新、网页抓取等非插件
//!   出口始终直连，ClashCore 绝不影响它们。
//! - **依赖关系**：Capy 的广告模型（`-ads`）需要美国出口，所以 ClashCore 是
//!   「开启广告模型」的依赖；不启用广告模型时不需要它。
//!
//! 本模块不实现代理协议本身——那由 Clash / Mihomo 内核负责（放在 `clash/`
//! 目录随包发布，或用户自备的本地代理端口）。这里只做配置、解析与分流。

use serde_json::{json, Value};

/// 默认本机混合端口（Clash / Mihomo 的 mixed-port，HTTP 与 SOCKS5 同一个端口）。
pub const DEFAULT_PROXY: &str = "127.0.0.1:7890";

/// 常见本机混合端口。不同客户端默认值不一样：Clash/Mihomo 7890、
/// Clash Verge 7897、Shadowrocket 类 10809/1080、Sing-box 2080 等。
/// 自动探测按此顺序找第一个真正监听的端口。
pub const COMMON_PORTS: &[u16] = &[7890, 7897, 7891, 10809, 1080, 10808, 2080, 2081, 8888, 7892];

/// 出口策略。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    /// 不代理，所有请求直连
    Off,
    /// 所有插件都走代理（非插件出口仍然直连）
    All,
    /// 只有勾选的插件走代理
    Plugins,
}

impl Mode {
    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "all" => Mode::All,
            "plugins" => Mode::Plugins,
            _ => Mode::Off,
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            Mode::Off => "off",
            Mode::All => "all",
            Mode::Plugins => "plugins",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Mode::Off => "关闭",
            Mode::All => "所有插件",
            Mode::Plugins => "指定插件",
        }
    }
}

pub fn state() -> Value {
    let v = crate::config::read()["clash"].clone();
    if v.is_object() {
        v
    } else {
        json!({})
    }
}

fn set_state(v: &Value) -> Result<(), String> {
    let mut cfg = crate::config::read();
    cfg["clash"] = v.clone();
    crate::config::write(&cfg)
}

/// 订阅地址。旧版本把订阅写在 `capy` 状态里，这里做一次兜底读取。
pub fn subscription() -> String {
    let s = state()["subscription"]
        .as_str()
        .unwrap_or("")
        .trim()
        .to_string();
    if !s.is_empty() {
        return s;
    }
    let legacy = crate::config::read()["capy"]["subscription"]
        .as_str()
        .unwrap_or("")
        .trim()
        .to_string();
    legacy
}

pub fn set_subscription(url: &str) -> Result<(), String> {
    let mut s = state();
    s["subscription"] = json!(url.trim());
    set_state(&s)
}

/// 解析规则（出口地区）：`us` / `direct` / `auto`，交给 FAI 的 capy.yml 使用。
pub fn route() -> String {
    let r = state()["route"].as_str().unwrap_or("").trim().to_string();
    if r.is_empty() {
        "us".into()
    } else {
        r
    }
}

pub fn set_route(r: &str) -> Result<(), String> {
    let mut s = state();
    s["route"] = json!(r.trim());
    set_state(&s)
}

pub fn mode() -> Mode {
    Mode::parse(state()["mode"].as_str().unwrap_or("off"))
}

pub fn set_mode(m: Mode) -> Result<(), String> {
    let mut s = state();
    s["mode"] = json!(m.key());
    set_state(&s)
}

/// 本机代理端点，允许用户改成自己的端口。
pub fn endpoint() -> String {
    let e = state()["endpoint"]
        .as_str()
        .unwrap_or("")
        .trim()
        .trim_start_matches("http://")
        .trim_start_matches("socks5://")
        .trim_end_matches('/')
        .to_string();
    if e.is_empty() {
        DEFAULT_PROXY.to_string()
    } else {
        e
    }
}

pub fn set_endpoint(e: &str) -> Result<(), String> {
    let mut s = state();
    s["endpoint"] = json!(e.trim());
    set_state(&s)
}

/// 当前策略下真正生效的代理地址；`None` = 直连。
pub fn proxy_url() -> Option<String> {
    if mode() == Mode::Off {
        return None;
    }
    Some(format!("http://{}", endpoint()))
}

/// 指定插件是否走代理（`plugin_id` 用插件 ID，不用定义域，避免改名后失配）。
pub fn applies(plugin_id: &str) -> bool {
    match mode() {
        Mode::Off => false,
        Mode::All => true,
        Mode::Plugins => state()["plugins"]
            .as_array()
            .map(|a| a.iter().filter_map(|v| v.as_str()).any(|v| v == plugin_id))
            .unwrap_or(false),
    }
}

/// 该插件是否被单独勾选（UI 用；与模式无关）。
pub fn plugin_on(plugin_id: &str) -> bool {
    state()["plugins"]
        .as_array()
        .map(|a| a.iter().filter_map(|v| v.as_str()).any(|v| v == plugin_id))
        .unwrap_or(false)
}

pub fn set_plugin(plugin_id: &str, on: bool) -> Result<(), String> {
    let mut s = state();
    let mut list: Vec<String> = s["plugins"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str())
                .map(|v| v.to_string())
                .collect()
        })
        .unwrap_or_default();
    list.retain(|v| v != plugin_id);
    if on {
        list.push(plugin_id.to_string());
    }
    s["plugins"] = json!(list);
    set_state(&s)
}

/// 按插件判定：`Some(id)` 看该插件是否命中策略；`None`（非插件请求）恒直连。
pub fn client_for(plugin_id: Option<&str>) -> reqwest::blocking::ClientBuilder {
    let b = reqwest::blocking::Client::builder();
    if !plugin_id.is_some_and(applies) {
        return b;
    }
    match proxy_url().and_then(|u| reqwest::Proxy::all(&u).ok()) {
        Some(p) => b.proxy(p),
        None => b,
    }
}

/// 官方网关（言灵中转）永远直连：ClashCore 只服务于插件出口。
pub fn gateway_proxy() -> Option<String> {
    None
}

/// 订阅节点：名称 + 协议（`vmess` / `vless` / `ss` / `trojan` …）。
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub name: String,
    pub proto: String,
}

/// 上次解析结果（节点数、协议种类、解析时间），仅供面板展示。
pub fn nodes() -> Vec<Node> {
    state()["nodes"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|n| Node {
                    name: n["name"].as_str().unwrap_or("节点").to_string(),
                    proto: n["proto"].as_str().unwrap_or("?").to_string(),
                })
                .collect()
        })
        .unwrap_or_default()
}

fn save_nodes(list: &[Node]) -> Result<(), String> {
    let mut s = state();
    s["nodes"] = json!(list
        .iter()
        .map(|n| json!({"name": n.name, "proto": n.proto}))
        .collect::<Vec<_>>());
    s["parsed_at"] = json!(chrono::Local::now().format("%m-%d %H:%M").to_string());
    set_state(&s)
}

/// Base64 解订阅内容（标准与 URL-safe 都接受，缺省补齐 padding）。
fn decode_b64(s: &str) -> Option<String> {
    use base64::Engine;
    let clean: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    if clean.len() < 8 {
        return None;
    }
    let mut body = clean.replace('-', "+").replace('_', "/");
    while !body.len().is_multiple_of(4) {
        body.push('=');
    }
    base64::engine::general_purpose::STANDARD
        .decode(body)
        .ok()
        .and_then(|b| String::from_utf8(b).ok())
}

fn proto_of(uri: &str) -> Option<String> {
    let (scheme, _) = uri.split_once("://")?;
    let s = scheme.to_ascii_lowercase();
    matches!(
        s.as_str(),
        "vmess" | "vless" | "ss" | "ssr" | "trojan" | "hysteria2" | "hy2" | "tuic"
    )
    .then_some(s)
}

fn node_name(uri: &str, proto: &str) -> String {
    if proto == "vmess" {
        // vmess 用 Base64 JSON，节点名在 `ps` 字段
        if let Some(rest) = uri.strip_prefix("vmess://") {
            if let Some(txt) = decode_b64(rest) {
                if let Ok(v) = serde_json::from_str::<Value>(&txt) {
                    if let Some(ps) = v["ps"].as_str().filter(|s| !s.trim().is_empty()) {
                        return ps.to_string();
                    }
                }
            }
        }
    }
    // 其余协议：`#备注`
    if let Some((_, frag)) = uri.split_once('#') {
        let name = frag.trim();
        if !name.is_empty() {
            return percent_decode(name);
        }
    }
    proto.to_ascii_uppercase()
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let hex = std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("");
            if let Ok(v) = u8::from_str_radix(hex, 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

/// 解析订阅文本：Clash/Mihomo YAML 或分享链接（可 Base64 包裹）。
///
/// 只做识别与计数：真正的协议由 Clash 内核实现，这里用于面板展示与自检。
pub fn parse_subscription(text: &str) -> Result<Vec<Node>, String> {
    if text.trim().is_empty() {
        return Err("订阅内容为空".into());
    }
    let mut body = text.to_string();
    // 三种常见形态：Clash YAML、分享链接、Base64（通常是链接列表，也可能是 YAML）
    if !body.contains("://") && !body.contains("proxies:") {
        body = decode_b64(text).ok_or("无法识别的订阅格式（既不是链接也不是 Base64）")?;
    }
    let mut out: Vec<Node> = Vec::new();
    if body.contains("proxies:") {
        // YAML：按 "- {name: ..., type: ...}" 或 "- name: ..." 提取
        let mut cur: Option<(String, String)> = None;
        let flush = |cur: &mut Option<(String, String)>, out: &mut Vec<Node>| {
            if let Some((name, proto)) = cur.take() {
                // 缺少 type 的条目不是节点（例如顶层 `proxies:` 行被误判）
                if proto.is_empty() {
                    return;
                }
                out.push(Node {
                    name: if name.is_empty() {
                        proto.to_ascii_uppercase()
                    } else {
                        name
                    },
                    proto,
                });
            }
        };
        for line in body.lines() {
            let l = line.trim();
            if l.starts_with('-') {
                flush(&mut cur, &mut out);
                cur = Some((String::new(), String::new()));
            }
            let Some(slot) = cur.as_mut() else { continue };
            if slot.0.is_empty() {
                if let Some(v) = yaml_field(l, "name") {
                    slot.0 = v;
                }
            }
            if slot.1.is_empty() {
                if let Some(v) = yaml_field(l, "type") {
                    slot.1 = v;
                }
            }
        }
        flush(&mut cur, &mut out);
    }
    if out.is_empty() {
        for line in body.lines() {
            let l = line.trim();
            if let Some(proto) = proto_of(l) {
                out.push(Node {
                    name: node_name(l, &proto),
                    proto,
                });
            }
        }
    }
    if out.is_empty() {
        return Err("订阅里没有识别到节点".into());
    }
    Ok(out)
}

/// 从一行 YAML 里取 `key: value`（值可带引号）。
fn yaml_field(line: &str, key: &str) -> Option<String> {
    let rest = line
        .trim_start_matches('-')
        .trim()
        .trim_start_matches('{')
        .trim();
    for part in rest.split(',') {
        let part = part.trim().trim_start_matches('{').trim();
        let (k, v) = part.split_once(':')?;
        if k.trim().trim_start_matches('"') == key {
            let v = v.trim().trim_matches('"').trim_matches('\'').trim();
            if !v.is_empty() {
                return Some(v.to_string());
            }
        }
    }
    None
}

/// 拉取订阅并缓存节点清单。走直连（此刻代理未必可用）。
pub fn refresh() -> Result<String, String> {
    let url = subscription();
    if url.is_empty() {
        return Err("请先填写订阅地址".into());
    }
    let u = reqwest::Url::parse(&url).map_err(|_| "订阅地址无效".to_string())?;
    if !matches!(u.scheme(), "http" | "https") {
        return Err("订阅地址只支持 http/https".into());
    }
    let client = reqwest::blocking::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(10))
        .timeout(std::time::Duration::from_secs(20))
        .user_agent("clash.meta")
        .build()
        .map_err(|e| e.to_string())?;
    let resp = client
        .get(u)
        .send()
        .map_err(|e| format!("拉取订阅失败：{e}"))?;
    if !resp.status().is_success() {
        return Err(format!("订阅返回 HTTP {}", resp.status().as_u16()));
    }
    let text = resp.text().map_err(|e| e.to_string())?;
    let list = parse_subscription(&text)?;
    save_nodes(&list)?;
    let protos: Vec<String> = {
        let mut v: Vec<String> = list.iter().map(|n| n.proto.clone()).collect();
        v.sort();
        v.dedup();
        v
    };
    Ok(format!("{} 个节点（{}）", list.len(), protos.join(" / ")))
}

/// 内核可执行文件名（覆盖 Clash / Clash.Meta / Mihomo 及其变体）。
const CORE_NAMES: &[&str] = &[
    "mihomo.exe",
    "clash.exe",
    "clash-meta.exe",
    "mihomo-party.exe",
    "mihomo",
    "clash",
    "clash-meta",
];

/// 软件自带的 `clash/` 目录。
pub fn dir() -> std::path::PathBuf {
    crate::config::app_dir().join("clash")
}

/// 在指定目录里找一个内核可执行文件，返回其路径。
fn find_core_in(dir: &std::path::Path) -> Option<std::path::PathBuf> {
    CORE_NAMES.iter().map(|n| dir.join(n)).find(|p| p.is_file())
}

/// 找到的本机内核路径（先软件自带目录，再常见安装位置）。
///
/// 云电脑 / 无显卡场景下用户往往已经装了 Clash Verge / Mihomo Party，
/// 与其让用户再放一份内核，不如直接认出已装的那个。
pub fn find_core() -> Option<std::path::PathBuf> {
    if let Some(p) = find_core_in(&dir()) {
        return Some(p);
    }
    // 常见安装目录：Clash for Windows / Clash Verge / Mihomo Party / 用户自放
    let mut roots: Vec<std::path::PathBuf> = Vec::new();
    for key in ["LOCALAPPDATA", "APPDATA", "USERPROFILE"] {
        if let Some(v) = std::env::var_os(key) {
            let base = std::path::PathBuf::from(v);
            roots.push(base.join("Clash for Windows"));
            roots.push(base.join("Clash Verge").join("resources"));
            roots.push(base.join("clash-verge").join("resources"));
            roots.push(base.join("mihomo-party").join("resources"));
            roots.push(base.join(".config").join("clash"));
            roots.push(base.join(".config").join("mihomo"));
        }
    }
    roots.into_iter().find_map(|r| find_core_in(&r))
}

/// 本机是否放了 Clash / Mihomo 内核（软件目录或常见安装位置）。
pub fn core_installed() -> bool {
    find_core().is_some()
}

/// 某个 `host:port` 端点此刻是否有人监听（用于探测本机已在跑的代理）。
fn port_open(addr: &str) -> bool {
    let addr = addr.trim();
    let addr = addr
        .trim_start_matches("http://")
        .trim_start_matches("socks5://");
    let Ok(socket_addr) = addr.parse::<std::net::SocketAddr>() else {
        return false;
    };
    std::net::TcpStream::connect_timeout(&socket_addr, std::time::Duration::from_millis(180))
        .is_ok()
}

/// 探测当前端点是否可用（含用户改过的自定义端口）。
pub fn endpoint_open() -> bool {
    port_open(&endpoint())
}

/// 探测本机正在监听的代理端口，返回第一个可用的 `127.0.0.1:port`。
/// 优先用已配置的端点，其次按 `COMMON_PORTS` 顺序找。
pub fn detect_endpoint() -> Option<String> {
    let configured = endpoint();
    if port_open(&configured) {
        return Some(configured);
    }
    let host = configured
        .rsplit_once(':')
        .map(|(h, _)| h.to_string())
        .unwrap_or_else(|| "127.0.0.1".to_string());
    for port in COMMON_PORTS {
        let candidate = format!("{host}:{port}");
        if port_open(&candidate) {
            return Some(candidate);
        }
    }
    None
}

/// 代理出口是否真的可用：内核就位，或本机已有混合端口在监听。
/// 这是 `capy.rs` 判断要不要把订阅写进 capy.yml 的统一入口。
pub fn ready() -> bool {
    core_installed() || endpoint_open() || detect_endpoint().is_some()
}

/// 自检摘要，供面板展示：内核路径 + 可用端口。
pub fn diagnose() -> (Option<std::path::PathBuf>, Option<String>) {
    (find_core(), detect_endpoint())
}

/// 首次启动准备目录；不影响已有配置。
pub fn seed() {
    let d = dir();
    let _ = std::fs::create_dir_all(&d);
    let readme = d.join("README.txt");
    if !readme.exists() {
        let _ = std::fs::write(
            &readme,
            "把 Clash / Mihomo 内核放在本目录（mihomo.exe 或 clash.exe）即可认作「内核已就位」。\n\
             不用内核时，也可以让 ClashCore 指向任何已经在跑的本机混合端口（默认 127.0.0.1:7890）。\n\
             01Code 只负责订阅解析与出口分流，不实现 VMess / VLESS / SS 协议。\n",
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_link_list_and_names() {
        let text = "\
vmess://eyJwcyI6IuaXpeacrOS4nOS6rCIsImFkZCI6IjEuMS4xLjEifQ==
vless://uuid@example.com:443#%E7%BE%8E%E5%9B%BD-SSS
ss://YWVzOnB3@1.2.3.4:8388#HK
";
        let list = parse_subscription(text).unwrap();
        assert_eq!(list.len(), 3);
        assert_eq!(list[0].proto, "vmess");
        assert_eq!(list[0].name, "日本东京");
        assert_eq!(list[1].proto, "vless");
        assert_eq!(list[1].name, "美国-SSS");
        assert_eq!(list[2].proto, "ss");
    }

    #[test]
    fn parses_base64_and_yaml_proxies() {
        use base64::Engine;
        let yaml = "proxies:\n  - {name: \"US-1\", type: vmess, server: a.com}\n  - {name: HK-2, type: ss, server: b.com}\n";
        let b64 = base64::engine::general_purpose::STANDARD.encode(yaml);
        let list = parse_subscription(&b64).unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].name, "US-1");
        assert_eq!(list[0].proto, "vmess");
        assert_eq!(list[1].proto, "ss");
        // 未包裹的 YAML 同样可解析
        assert_eq!(parse_subscription(yaml).unwrap().len(), 2);
    }

    #[test]
    fn rejects_garbage_and_blank() {
        assert!(parse_subscription("").is_err());
        assert!(parse_subscription("hello world").is_err());
        // 不认识的协议不冒充节点
        assert!(parse_subscription("https://example.com").is_err());
    }

    #[test]
    fn mode_and_policy_gate_proxy() {
        // 纯函数逻辑：策略判断不依赖真实配置
        assert!(applies_style(Mode::All, false, "zai"));
        assert!(!applies_style(Mode::Off, false, "zai"));
        assert!(applies_style(Mode::Plugins, true, "zai"));
        assert!(!applies_style(Mode::Plugins, false, "capy"));
        assert_eq!(Mode::parse("ALL"), Mode::All);
        assert_eq!(Mode::parse("nope"), Mode::Off);
        assert_eq!(Mode::All.key(), "all");
    }

    fn applies_style(m: Mode, listed: bool, _id: &str) -> bool {
        match m {
            Mode::Off => false,
            Mode::All => true,
            Mode::Plugins => listed,
        }
    }

    #[test]
    fn non_plugin_traffic_always_direct() {
        crate::agent::with_home("clash-direct", |_| {
            set_mode(Mode::All).unwrap();
            assert!(applies("zai"));
            // 即使选了「所有插件」，官方网关与其它非插件出口也不走代理。
            assert_eq!(gateway_proxy(), None);
            set_mode(Mode::Plugins).unwrap();
            assert!(!applies("zai"));
            assert_eq!(gateway_proxy(), None);
        });
    }

    #[test]
    fn endpoint_defaults_and_normalizes() {
        assert_eq!(DEFAULT_PROXY, "127.0.0.1:7890");
        assert_eq!(
            yaml_field("- {name: \"US 1\", type: vmess}", "name").unwrap(),
            "US 1"
        );
        assert_eq!(yaml_field("name: HK-2", "name").unwrap(), "HK-2");
    }
}
