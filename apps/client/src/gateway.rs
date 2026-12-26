use serde_json::Value;
use std::sync::OnceLock;
pub const CLIENT: &str = concat!("01Code/", env!("CARGO_PKG_VERSION"));

fn build() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        // 慢网络/移动网络下 30s 容易在首包前超时；连接与总超时分开设置
        .connect_timeout(std::time::Duration::from_secs(15))
        .timeout(std::time::Duration::from_secs(60))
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
    let u = reqwest::Url::parse(input.trim()).map_err(|_| "请输入有效的网关地址")?;
    let host = u.host_str().unwrap_or("");
    let loopback = host == "localhost"
        || host == "::1"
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
    Ok(input
        .trim()
        .trim_end_matches('/')
        .trim_end_matches("/v1")
        .into())
}

fn entry(base: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new("01Code", base).map_err(|e| e.to_string())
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
    let r = http()?
        .get(format!("{base}{path}"))
        .bearer_auth(key)
        .header("X-01Code-Client", CLIENT)
        .send()
        .map_err(|e| e.to_string())?;
    let status = r.status().as_u16();
    let body: Value = r.json().unwrap_or(Value::Null);
    if status == 401 {
        return Err("登录已失效，请重新配置 API Key".into());
    }
    if !(200..300).contains(&status) {
        return Err(format!("网关返回 HTTP {status}"));
    }
    Ok(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origin_validation() {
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
    #[ignore]
    fn keyring_roundtrip() {
        let base = "https://keyring-test.invalid";
        save_key(base, "secret-value").expect("save_key");
        assert_eq!(key(base).expect("key"), "secret-value");
        forget(base).expect("forget");
    }
}
