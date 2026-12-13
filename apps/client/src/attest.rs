//! 01Code 客户端防伪/请求签名。
//!
//! 设备私钥保存在系统钥匙串；模型请求带 Ed25519 签名、时间戳、nonce 和 body hash。
//! 如构建/运行环境配置了 `CODING01_ATTEST_SECRET`，客户端会向网关申请短期 attest token，
//! 网关可据此识别官方 01Code 调用并应用优惠。

use base64::Engine;
use ed25519_dalek::{Signer, SigningKey};
use hmac::{Hmac, Mac};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

struct Token {
    value: String,
    expires: Instant,
    key_id: String,
}

fn token_cache() -> &'static Mutex<HashMap<String, Token>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Token>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn key_cache() -> &'static Mutex<HashMap<String, SigningKey>> {
    static CACHE: OnceLock<Mutex<HashMap<String, SigningKey>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn secret() -> Option<String> {
    option_env!("CODING01_ATTEST_SECRET")
        .map(str::to_string)
        .or_else(|| std::env::var("CODING01_ATTEST_SECRET").ok())
        .filter(|s| !s.trim().is_empty())
}

fn entry(base: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new("01Code", &format!("attest:{base}")).map_err(|e| e.to_string())
}

fn signing_key(base: &str) -> Result<SigningKey, String> {
    if let Some(key) = key_cache().lock().ok().and_then(|c| c.get(base).cloned()) {
        return Ok(key);
    }
    let key = if let Ok(seed) = entry(base)?.get_password() {
        match base64::engine::general_purpose::STANDARD.decode(seed) {
            Ok(bytes) if bytes.len() == 32 => {
                let mut arr = [0u8; 32];
                arr.copy_from_slice(&bytes);
                SigningKey::from_bytes(&arr)
            }
            _ => {
                let key = SigningKey::generate(&mut rand::rngs::OsRng);
                let seed = base64::engine::general_purpose::STANDARD.encode(key.to_bytes());
                entry(base)?
                    .set_password(&seed)
                    .map_err(|e| format!("无法保存设备签名密钥：{e}"))?;
                key
            }
        }
    } else {
        let key = SigningKey::generate(&mut rand::rngs::OsRng);
        let seed = base64::engine::general_purpose::STANDARD.encode(key.to_bytes());
        entry(base)?
            .set_password(&seed)
            .map_err(|e| format!("无法保存设备签名密钥：{e}"))?;
        key
    };
    if let Ok(mut cache) = key_cache().lock() {
        cache.insert(base.to_string(), key.clone());
    }
    Ok(key)
}

fn public_and_id(key: &SigningKey) -> (String, String) {
    let public = key.verifying_key().to_bytes();
    let hash = Sha256::digest(public);
    let id = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(&hash[..16]);
    (base64::engine::general_purpose::STANDARD.encode(public), id)
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn nonce() -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(rand::random::<[u8; 16]>())
}

fn cached(base: &str, key_id: &str) -> Option<String> {
    let cache = token_cache().lock().ok()?;
    let token = cache.get(base)?;
    if token.key_id == key_id && token.expires > Instant::now() + Duration::from_secs(30) {
        Some(token.value.clone())
    } else {
        None
    }
}

/// 向网关登记设备公钥并换取短期 attest token；网关未启用时静默失败。
pub fn refresh(base: &str, user_key: &str) -> Result<(), String> {
    let Some(secret) = secret() else {
        return Err("未配置 CODING01_ATTEST_SECRET".into());
    };
    let key = signing_key(base)?;
    let (public_key, key_id) = public_and_id(&key);
    if cached(base, &key_id).is_some() {
        return Ok(());
    }
    let ts = now();
    let nonce = nonce();
    let proof_text = format!(
        "01code\n{}\n{}\n{}\n{}\n{}",
        env!("CARGO_PKG_VERSION"),
        public_key,
        key_id,
        ts,
        nonce
    );
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).map_err(|e| e.to_string())?;
    mac.update(proof_text.as_bytes());
    let proof = base64::engine::general_purpose::STANDARD.encode(mac.finalize().into_bytes());
    let body = json!({
        "client_id": "01code",
        "version": env!("CARGO_PKG_VERSION"),
        "public_key": public_key,
        "key_id": key_id,
        "timestamp": ts,
        "nonce": nonce,
        "proof": proof
    });
    let resp = crate::gateway::http()?
        .post(format!("{base}/api/client/attest"))
        .bearer_auth(user_key)
        .header("X-01Code-Client", crate::gateway::CLIENT)
        .json(&body)
        .send()
        .map_err(|e| e.to_string())?;
    let status = resp.status();
    let text = resp.text().unwrap_or_default();
    if !status.is_success() {
        return Err(format!(
            "attest HTTP {}：{}",
            status.as_u16(),
            truncate(&text, 200)
        ));
    }
    let v: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let token = v["attest_token"]
        .as_str()
        .or_else(|| v["token"].as_str())
        .ok_or("attest 响应缺少 attest_token")?;
    let expires = v["expires_in"].as_u64().unwrap_or(3600).clamp(60, 86_400);
    if let Ok(mut cache) = token_cache().lock() {
        cache.insert(
            base.to_string(),
            Token {
                value: token.to_string(),
                expires: Instant::now() + Duration::from_secs(expires),
                key_id,
            },
        );
    }
    Ok(())
}

pub fn refresh_async(base: &str, user_key: &str) {
    if secret().is_none() {
        return;
    }
    let base = base.to_string();
    let key = user_key.to_string();
    std::thread::spawn(move || {
        let _ = refresh(&base, &key);
    });
}

/// 为一次 HTTP 请求生成签名头；失败时返回空集合，不阻塞正常调用。
pub fn sign_headers(base: &str, method: &str, path: &str, body: &[u8]) -> Vec<(String, String)> {
    let Ok(key) = signing_key(base) else {
        return Vec::new();
    };
    let (public_key, key_id) = public_and_id(&key);
    let ts = now();
    let nonce = nonce();
    let body_hash = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(body));
    let canonical = format!("{method}\n{path}\n{ts}\n{nonce}\n{body_hash}");
    let signature = key.sign(canonical.as_bytes());
    let signature = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(signature.to_bytes());
    let mut headers = vec![
        ("X-01Code-Sig-Version".to_string(), "1".to_string()),
        ("X-01Code-Key-Id".to_string(), key_id.clone()),
        ("X-01Code-Public-Key".to_string(), public_key),
        ("X-01Code-Timestamp".to_string(), ts.to_string()),
        ("X-01Code-Nonce".to_string(), nonce),
        ("X-01Code-Signature".to_string(), signature),
    ];
    if let Some(token) = cached(base, &key_id) {
        headers.push(("X-01Code-Attest".to_string(), token));
    }
    headers
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let t: String = s.chars().take(max).collect();
        format!("{t}…")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_and_ids_are_stable() {
        let key = SigningKey::from_bytes(&[7u8; 32]);
        let (public, id) = public_and_id(&key);
        assert!(!public.is_empty());
        assert!(!id.is_empty());
        assert_eq!(public_and_id(&key).1, id);
    }
}
