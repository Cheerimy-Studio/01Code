//! 自定义渠道（任意 OpenAI 兼容端点）。
//!
//! 与内置插件分开存放：内置清单不可改，自定义渠道可以随时改地址、路径与模型列表。
//! 存储位置是 config 里的 `custom_plugins` 数组，读出来后与内置插件合并进同一个列表，
//! 因此模型命名、路由、凭据、UI 全部复用 `plugins.rs` 那一套，不需要第二份实现。

use crate::config;
use crate::plugins::{self, safe_id_pub};
use serde_json::{json, Value};

/// 自定义渠道的可编辑字段。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CustomProvider {
    /// 渠道 ID，同时作为凭据 account 与模型前缀
    pub id: String,
    pub name: String,
    /// 形如 `https://api.example.com/v1`
    pub base_url: String,
    pub chat_path: String,
    pub models_path: String,
    /// 逗号 / 分号 / 换行分隔的模型 ID
    pub models: String,
    /// 免鉴权端点（本机回环或公开端点）
    pub no_auth: bool,
}

impl CustomProvider {
    /// 新建一个带默认路径与默认 ID 的空渠道。
    pub fn blank() -> Self {
        Self {
            id: plugins::new_custom_id(),
            name: String::new(),
            base_url: String::new(),
            chat_path: "/chat/completions".into(),
            models_path: "/models".into(),
            models: String::new(),
            no_auth: false,
        }
    }

    /// 模型 ID 列表（按分隔符拆开、去空）。
    pub fn model_list(&self) -> Vec<String> {
        self.models
            .split(['，', ',', ';', '\n', ' '])
            .map(str::trim)
            .filter(|m| !m.is_empty())
            .map(str::to_string)
            .collect()
    }

    /// 转成插件清单 JSON，复用 `plugins.rs` 的同一套解析与路由逻辑。
    pub fn to_manifest(&self) -> Value {
        let models: Vec<Value> = self
            .model_list()
            .into_iter()
            .map(|m| json!({"id": m, "label": m, "free": true, "ctx": 0}))
            .collect();
        let name = self.name.trim();
        json!({
            "id": self.id,
            "name": if name.is_empty() { "自定义渠道" } else { name },
            "description": format!("自定义 OpenAI 兼容端点 · {}", self.base_url.trim()),
            "version": "1.0.0",
            "author": "自定义",
            "kind": "provider",
            "provider": {
                "base_url": self.base_url.trim(),
                "chat_path": self.chat_path.trim(),
                "models_path": self.models_path.trim(),
                "auth": if self.no_auth { "none" } else { "bearer" },
                "tools": true,
                "console_url": "",
                "auth_hint": "本地端点通常不需要 Key；云端服务请粘贴该服务商控制台的 API Key。",
                "models": models
            }
        })
    }
}

fn string(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap_or_default().trim().to_string()
}

/// 读出所有自定义渠道，顺序即配置数组顺序。
pub fn list() -> Vec<CustomProvider> {
    config::read()["custom_plugins"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|v| {
                    let id = safe_id_pub(&string(v, "id"))?;
                    let path = |key: &str, def: &str| {
                        let s = string(v, key);
                        if s.is_empty() {
                            def.to_string()
                        } else {
                            s
                        }
                    };
                    Some(CustomProvider {
                        id,
                        name: string(v, "name"),
                        base_url: string(v, "base_url"),
                        chat_path: path("chat_path", "/chat/completions"),
                        models_path: path("models_path", "/models"),
                        models: string(v, "models"),
                        no_auth: v["no_auth"].as_bool().unwrap_or(false),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// 校验并保存一个自定义渠道（ID 已存在则覆盖）。返回最终 ID。
pub fn save(c: &CustomProvider) -> Result<String, String> {
    let id = safe_id_pub(&c.id).ok_or("渠道 ID 只能包含字母、数字、- _ .")?;
    let base = c.base_url.trim().trim_end_matches('/');
    if base.is_empty() {
        return Err("请填写端点地址".into());
    }
    // 本地回环端点允许 http，其余必须 https：凭据会被发到该主机
    let local = base.starts_with("http://127.0.0.1")
        || base.starts_with("http://localhost")
        || base.starts_with("http://[::1]");
    if !base.starts_with("https://") && !local {
        return Err("端点必须是 https:// 开头（本机 localhost 可用 http）".into());
    }
    if c.model_list().is_empty() {
        return Err("至少填写一个模型 ID".into());
    }
    if plugins::is_builtin_id(&id) {
        return Err(format!("ID「{id}」与内置插件冲突，请换一个"));
    }
    let mut cfg = config::read();
    let existing = cfg["custom_plugins"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let entry = json!({
        "id": id,
        "name": c.name.trim(),
        "base_url": base,
        "chat_path": c.chat_path.trim(),
        "models_path": c.models_path.trim(),
        "models": c.model_list().join(","),
        "no_auth": c.no_auth
    });
    let mut out: Vec<Value> = Vec::with_capacity(existing.len() + 1);
    let mut replaced = false;
    for v in existing {
        if string(&v, "id") == id {
            out.push(entry.clone());
            replaced = true;
        } else {
            out.push(v);
        }
    }
    if !replaced {
        out.push(entry);
    }
    cfg["custom_plugins"] = Value::Array(out);
    config::write(&cfg)?;
    plugins::invalidate();
    Ok(id)
}

/// 删除自定义渠道，并一并清掉它的凭据。
pub fn remove(id: &str) -> Result<(), String> {
    let mut cfg = config::read();
    let existing = cfg["custom_plugins"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let kept: Vec<Value> = existing
        .into_iter()
        .filter(|v| string(v, "id") != id)
        .collect();
    cfg["custom_plugins"] = Value::Array(kept);
    config::write(&cfg)?;
    let _ = plugins::clear_key(id);
    plugins::invalidate();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> CustomProvider {
        CustomProvider {
            id: "custom9".into(),
            name: "本地 Ollama".into(),
            base_url: "http://localhost:11434/v1".into(),
            chat_path: "/chat/completions".into(),
            models_path: "/models".into(),
            models: "qwen2.5:7b, llama3".into(),
            no_auth: true,
        }
    }

    #[test]
    fn manifest_keeps_models_and_paths() {
        let m = sample().to_manifest();
        assert_eq!(m["provider"]["base_url"], "http://localhost:11434/v1");
        assert_eq!(m["provider"]["auth"], "none");
        let models: Vec<&str> = m["provider"]["models"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x["id"].as_str().unwrap())
            .collect();
        assert_eq!(models, vec!["qwen2.5:7b", "llama3"]);
    }

    #[test]
    fn model_list_splits_on_common_separators() {
        let mut c = sample();
        c.models = "a\nb;c，d  e".into();
        assert_eq!(c.model_list(), vec!["a", "b", "c", "d", "e"]);
    }

    #[test]
    fn rejects_plaintext_remote_endpoint() {
        let mut c = sample();
        c.base_url = "http://api.example.com/v1".into();
        assert!(save(&c).is_err(), "远程 http 端点必须被拒绝");
    }

    #[test]
    fn blank_channel_has_usable_defaults() {
        let c = CustomProvider::blank();
        assert!(!c.id.is_empty());
        assert_eq!(c.chat_path, "/chat/completions");
        assert_eq!(c.models_path, "/models");
        assert!(!c.no_auth, "默认需要填 Key");
        // 新 ID 不能撞上内置插件
        assert!(!plugins::is_builtin_id(&c.id));
    }

    #[test]
    fn rejects_builtin_id_collision() {
        let mut c = sample();
        c.id = "zai".into();
        let err = save(&c).unwrap_err();
        assert!(err.contains("冲突"), "应提示 ID 冲突：{err}");
    }

    #[test]
    fn rejects_empty_models() {
        let mut c = sample();
        c.models = "  , ;\n ".into();
        assert!(save(&c).is_err(), "没有模型时不该保存成功");
    }
}
