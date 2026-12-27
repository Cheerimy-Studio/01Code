use serde_json::Value;
use std::io::Read;

pub const AUTH_EXPIRED: &str = "登录已失效，请重新配置 API Key";
const MAX_MODELS_BYTES: u64 = 4 * 1024 * 1024;
use std::sync::OnceLock;
pub const CLIENT: &str = concat!("01Code/", env!("CARGO_PKG_VERSION"));

fn build() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        // 慢网络/移动网络下 30s 容易在首包前超时；连接与总超时分开设置
        .connect_timeout(std::time::Duration::from_secs(15))
        .timeout(std::time::Duration::from_secs(60))
        .no_proxy()
        .user_agent(CLIENT)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| e.to_string())
}

pub fn http() -> Result<reqwest::blocking::Client, String> {
    // 网关请求恒直连：ClashCore 只影响插件出口，不碰登录/账户/模型同步。
    // 复用连接池：模型同步与账户请求共享 TLS 连接，避免每次重新握手。
    static C: OnceLock<Result<reqwest::blocking::Client, String>> = OnceLock::new();
    C.get_or_init(build).clone()
}

pub fn base(input: &str) -> Result<String, String> {
    let u = reqwest::Url::parse(input.trim()).map_err(|_| "请输入有效的API 地址")?;
    let host = u.host_str().unwrap_or("");
    let loopback = host == "localhost"
        || host == "[::1]"
        || host
            .parse::<std::net::IpAddr>()
            .map(|ip| ip.is_loopback())
            .unwrap_or(false);
    // 生产必须 HTTPS；本机回环允许 HTTP，便于与本地网关联调
    if (u.scheme() != "https" && !(u.scheme() == "http" && loopback))
        || u.host_str().is_none()
        || !u.username().is_empty()
        || u.password().is_some()
        || u.query().is_some()
        || u.fragment().is_some()
    {
        return Err("请使用 HTTPS 地址（本地联调可用 http://127.0.0.1:端口）".into());
    }
    // 主机名大小写、默认端口和路径中的点段必须与实际 HTTP 请求使用同一地址。
    Ok(u.as_str()
        .trim_end_matches('/')
        .trim_end_matches("/v1")
        .into())
}

fn entry(base: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new("01Code-OpenAI", base).map_err(|e| e.to_string())
}

pub fn key(base: &str) -> Result<String, String> {
    entry(base)?
        .get_password()
        .map_err(|_| "请先配置 API Key".into())
}

pub fn save_key(base: &str, key: &str) -> Result<(), String> {
    entry(base)?
        .set_password(key)
        .map_err(|e| format!("无法保存到系统凭据管理器：{e}"))
}

pub fn forget(base: &str) -> Result<(), String> {
    match entry(base)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

pub fn get(base: &str, key: &str, path: &str) -> Result<Value, String> {
    let base = self::base(base)?;
    if path != "/v1/models" {
        return Err("网关接口路径无效".into());
    }
    let r = http()?
        .get(format!("{base}{path}"))
        .bearer_auth(key)
        .header(reqwest::header::ACCEPT, "application/json")
        .header(reqwest::header::CACHE_CONTROL, "no-store")
        .send()
        .map_err(|e| e.to_string())?;
    let status = r.status().as_u16();
    if status == 401 {
        return Err(AUTH_EXPIRED.into());
    }
    let success = (200..300).contains(&status);
    let limit = if success { MAX_MODELS_BYTES } else { 16 * 1024 };
    let mut bytes = Vec::new();
    r.take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "读取模型列表失败")?;
    if success && bytes.len() as u64 > limit {
        return Err("网关模型列表超过 4 MB".into());
    }
    if !success {
        let text = String::from_utf8_lossy(&bytes);
        let detail = serde_json::from_str::<Value>(&text)
            .ok()
            .and_then(|v| {
                v["error"]["message"]
                    .as_str()
                    .or_else(|| v["message"].as_str())
                    .map(str::to_string)
            })
            .filter(|s| !s.trim().is_empty() && (key.is_empty() || !s.contains(key)))
            .unwrap_or_default();
        let detail = if detail.is_empty() {
            String::new()
        } else {
            format!("：{}", detail.chars().take(180).collect::<String>())
        };
        return Err(format!("服务端返回 HTTP {status}{detail}"));
    }
    serde_json::from_slice(&bytes).map_err(|_| "服务端返回的 JSON 格式无效".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origin_validation() {
        assert_eq!(
            base("https://EXAMPLE.org:443/prefix/./v1/").unwrap(),
            "https://example.org/prefix"
        );
        assert_eq!(
            base("https://example.org/v1/").unwrap(),
            "https://example.org"
        );
        // 本地联调：仅回环地址允许 HTTP
        assert_eq!(
            base("http://127.0.0.1:8100/v1/").unwrap(),
            "http://127.0.0.1:8100"
        );
        assert_eq!(
            base("http://localhost:8100").unwrap(),
            "http://localhost:8100"
        );
        assert_eq!(base("http://[::1]:8080/v1").unwrap(), "http://[::1]:8080");
        for v in [
            "http://example.org",
            "http://192.168.1.10:8100",
            "https://user:pw@example.org",
            "https://example.org/?key=x",
            "https://example.org/#x",
        ] {
            assert!(base(v).is_err());
        }
    }

    #[test]
    fn api_path_must_be_relative() {
        assert!(get("https://example.org", "k", "https://evil.example").is_err());
        assert!(get("https://example.org", "k", "//evil.example").is_err());
    }

    #[test]
    #[ignore]
    fn keyring_roundtrip() {
        let base = "https://keyring-test.invalid";
        save_key(base, "secret-value").expect("save_key");
        assert_eq!(key(base).expect("key"), "secret-value");
        forget(base).expect("forget");
    }
}
