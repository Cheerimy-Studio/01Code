//! 官方插件 / 技能市场：目录以 GitHub 仓库 `plugins/` `skills/` 为准。
//!
//! 发布包不再内置这些文件；用户在「插件中心 → 官方市场」里按需下载启用。
//! 更新只覆盖清单/技能文件，不碰本机 `data/`（配置、凭据、启停状态）。

use serde_json::Value;
use std::time::Duration;

pub const REPO: &str = "Cheerimy-Studio/01Code";
pub const GITEE_OWNER: &str = "cheerimy-studio";
pub const GITEE_REPO: &str = "01Code";
const API: &str = "https://api.github.com";
const UA: &str = "01Code-market";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Plugin,
    Skill,
}

#[derive(Clone, Debug)]
pub struct Item {
    pub kind: Kind,
    pub id: String,
    pub name: String,
    pub description: String,
    pub version: String,
    /// `(相对路径, 下载地址)`：插件只有 `<id>.json`，技能有 `SKILL.md` / `skill.json`。
    pub files: Vec<(String, String)>,
    /// 新版插件声明的官方依赖插件 ID；升级时缺失或版本过低会一并安装。
    pub requires: Vec<String>,
}

fn client() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(30))
        .user_agent(UA)
        .build()
        .map_err(|e| e.to_string())
}

fn github_get(path: &str) -> Result<Value, String> {
    let resp = client()?
        .get(format!("{API}/repos/{REPO}/contents/{path}"))
        .header("Accept", "application/vnd.github+json")
        .send()
        .map_err(|e| format!("拉取官方目录失败：{e}"))?;
    if !resp.status().is_success() {
        return Err(format!(
            "拉取官方目录失败（HTTP {}）",
            resp.status().as_u16()
        ));
    }
    resp.json().map_err(|e| format!("目录解析失败：{e}"))
}

fn gitee_get(path: &str) -> Result<Value, String> {
    let resp = client()?
        .get(format!(
            "https://gitee.com/api/v5/repos/{GITEE_OWNER}/{GITEE_REPO}/contents/{path}"
        ))
        .header("Accept", "application/json")
        .send()
        .map_err(|e| format!("拉取官方目录失败：{e}"))?;
    if !resp.status().is_success() {
        return Err(format!(
            "拉取官方目录失败（HTTP {}）",
            resp.status().as_u16()
        ));
    }
    resp.json().map_err(|e| format!("目录解析失败：{e}"))
}

fn api_get_for(channel: crate::updater::Channel, path: &str) -> Result<Value, String> {
    match channel {
        crate::updater::Channel::China => match gitee_get(path) {
            Ok(v) if v.is_array() => Ok(v),
            _ => github_get(path),
        },
        crate::updater::Channel::Global => github_get(path),
    }
}

fn download_text(url: &str) -> Result<String, String> {
    let resp = client()?
        .get(url)
        .header("Accept", "application/octet-stream")
        .send()
        .map_err(|e| format!("下载失败：{e}"))?;
    if !resp.status().is_success() {
        return Err(format!("下载失败（HTTP {}）", resp.status().as_u16()));
    }
    resp.text().map_err(|e| e.to_string())
}

/// 只接受安全 ID，避免仓库路径穿越到本地目录之外。
pub fn safe_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn parse_requires(v: &Value) -> Vec<String> {
    let arr = v["requires"]
        .as_array()
        .or_else(|| v["dependencies"].as_array());
    let Some(arr) = arr else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for x in arr {
        let id = x.as_str().unwrap_or("");
        if safe_id(id) && !out.iter().any(|s| s == id) {
            out.push(id.to_string());
        }
    }
    out
}

fn plugin_item(entry: &Value) -> Option<Item> {
    let filename = entry["name"].as_str()?;
    if !filename.ends_with(".json") {
        return None;
    }
    let id = filename.trim_end_matches(".json").to_string();
    if !safe_id(&id) {
        return None;
    }
    let url = entry["download_url"].as_str()?.to_string();
    let text = download_text(&url).ok()?;
    let v: Value = serde_json::from_str(&text).ok()?;
    Some(Item {
        kind: Kind::Plugin,
        id,
        name: v["name"].as_str().unwrap_or("未命名插件").to_string(),
        description: v["description"].as_str().unwrap_or("").to_string(),
        version: v["version"].as_str().unwrap_or("1.0.0").to_string(),
        files: vec![(filename.to_string(), url)],
        requires: parse_requires(&v),
    })
}

fn skill_item(entry: &Value, channel: crate::updater::Channel) -> Option<Item> {
    if entry["type"].as_str() != Some("dir") {
        return None;
    }
    let id = entry["name"].as_str()?.to_string();
    if !safe_id(&id) {
        return None;
    }
    let children = api_get_for(channel, &format!("skills/{id}")).ok()?;
    let arr = children.as_array()?;
    let mut files = Vec::new();
    for f in arr {
        let name = f["name"].as_str().unwrap_or("");
        if matches!(name, "SKILL.md" | "skill.json") {
            if let Some(url) = f["download_url"].as_str() {
                files.push((name.to_string(), url.to_string()));
            }
        }
    }
    if files.is_empty() {
        return None;
    }
    let meta = files
        .iter()
        .find(|(n, _)| n == "skill.json")
        .and_then(|(_, u)| download_text(u).ok())
        .and_then(|t| serde_json::from_str::<Value>(&t).ok());
    let readme = files
        .iter()
        .find(|(n, _)| n == "SKILL.md")
        .and_then(|(_, u)| download_text(u).ok())
        .unwrap_or_default();
    let name = meta
        .as_ref()
        .and_then(|v| v["name"].as_str())
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| {
            readme
                .lines()
                .find_map(|l| l.trim().strip_prefix("# ").map(str::to_string))
        })
        .unwrap_or_else(|| id.clone());
    let description = meta
        .as_ref()
        .and_then(|v| v["description"].as_str())
        .unwrap_or("")
        .to_string();
    let version = meta
        .as_ref()
        .and_then(|v| v["version"].as_str())
        .unwrap_or("1.0.0")
        .to_string();
    Some(Item {
        kind: Kind::Skill,
        id,
        name,
        description,
        version,
        files,
        requires: Vec::new(),
    })
}

/// 按渠道拉取官方插件与技能清单（网络调用，调用方应放到后台线程）。
pub fn catalog_for(channel: crate::updater::Channel) -> Result<Vec<Item>, String> {
    let plugins = api_get_for(channel, "plugins")?;
    let skills = api_get_for(channel, "skills")?;
    let mut out: Vec<Item> = plugins
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(plugin_item)
        .collect();
    out.extend(
        skills
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|e| skill_item(e, channel)),
    );
    if out.is_empty() {
        return Err("官方目录为空".into());
    }
    Ok(out)
}

fn local_version(item: &Item) -> Option<String> {
    match item.kind {
        Kind::Plugin => {
            let path = crate::plugins::dir().join(format!("{}.json", item.id));
            let v: Value = serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
            Some(v["version"].as_str().unwrap_or("").to_string())
        }
        Kind::Skill => {
            let path = crate::skills::skills_dir()
                .join(&item.id)
                .join("skill.json");
            let v: Value = serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
            Some(v["version"].as_str().unwrap_or("").to_string())
        }
    }
}

/// 本地是否已安装且版本不低于官方版本。
pub fn installed(item: &Item) -> bool {
    local_version(item).is_some_and(|v| !crate::updater::version_gt(&item.version, &v))
}

pub fn has_update(item: &Item) -> bool {
    local_version(item).is_some_and(|v| crate::updater::version_gt(&item.version, &v))
}

fn dep_needs_install(dep: &Item) -> bool {
    match local_version(dep) {
        Some(local) => crate::updater::version_gt(&dep.version, &local),
        None => true,
    }
}

/// 下载并无损安装；新版插件声明的官方依赖缺失或版本过低时一并安装/升级。
/// 返回随主插件一并安装的依赖显示名。
pub fn install(item: &Item, catalog: &[Item]) -> Result<Vec<String>, String> {
    fn visit(
        item: &Item,
        catalog: &[Item],
        chain: &mut Vec<String>,
        done: &mut Vec<String>,
        installed: &mut Vec<String>,
    ) -> Result<(), String> {
        if chain.contains(&item.id) || done.contains(&item.id) {
            return Ok(());
        }
        chain.push(item.id.clone());
        for dep_id in &item.requires {
            if let Some(dep) = catalog
                .iter()
                .find(|x| x.kind == Kind::Plugin && &x.id == dep_id)
            {
                if dep_needs_install(dep) {
                    visit(dep, catalog, chain, done, installed)?;
                    installed.push(dep.name.clone());
                }
            }
        }
        install_one(item)?;
        done.push(item.id.clone());
        Ok(())
    }
    let mut chain = Vec::new();
    let mut done = Vec::new();
    let mut installed = Vec::new();
    visit(item, catalog, &mut chain, &mut done, &mut installed)?;
    Ok(installed)
}

/// 插件先写临时文件再替换并保留旧版本备份；技能先在临时目录完整写入后整体换入。
fn install_one(item: &Item) -> Result<(), String> {
    if !safe_id(&item.id) {
        return Err("无效的插件 ID".into());
    }
    let root = match item.kind {
        Kind::Plugin => crate::plugins::dir(),
        Kind::Skill => crate::skills::skills_dir().join(&item.id),
    };
    let tmp_root = match item.kind {
        Kind::Plugin => root.join(format!(".{}.tmp", item.id)),
        Kind::Skill => crate::skills::skills_dir().join(format!(".{}.tmp", item.id)),
    };
    if tmp_root.exists() {
        let _ = std::fs::remove_dir_all(&tmp_root);
    }
    std::fs::create_dir_all(&tmp_root).map_err(|e| format!("无法创建临时目录：{e}"))?;
    let mut staged = Vec::new();
    for (name, url) in &item.files {
        if name.contains('/') || name.contains('\\') || name == ".." {
            return Err("官方文件包含非法路径".into());
        }
        let text = download_text(url)?;
        let p = tmp_root.join(name);
        std::fs::write(&p, text).map_err(|e| format!("写入 {name} 失败：{e}"))?;
        staged.push((name.clone(), p));
    }
    std::fs::create_dir_all(&root).map_err(|e| format!("无法创建目录：{e}"))?;
    match item.kind {
        Kind::Plugin => {
            for (name, tmp) in staged {
                let target = root.join(&name);
                let old = std::fs::read(&target).ok();
                if let Err(e) = std::fs::rename(&tmp, &target) {
                    if let Some(bytes) = old {
                        let _ = std::fs::write(&target, bytes);
                    }
                    let _ = std::fs::remove_dir_all(&tmp_root);
                    return Err(format!("安装 {name} 失败：{e}"));
                }
            }
            let _ = std::fs::remove_dir_all(&tmp_root);
        }
        Kind::Skill => {
            let backup = crate::skills::skills_dir().join(format!(".{}.backup", item.id));
            if backup.exists() {
                let _ = std::fs::remove_dir_all(&backup);
            }
            if root.exists() {
                std::fs::rename(&root, &backup).map_err(|e| format!("备份旧技能失败：{e}"))?;
            }
            if let Err(e) = std::fs::rename(&tmp_root, &root) {
                if backup.exists() {
                    let _ = std::fs::rename(&backup, &root);
                }
                return Err(format!("安装技能失败：{e}"));
            }
            let _ = std::fs::remove_dir_all(&backup);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 真机联调：确认 GitHub 官方目录能被市场识别。
    #[test]
    #[ignore]
    fn live_catalog() {
        let list = catalog_for(crate::updater::Channel::Global).expect("应能读取官方目录");
        eprintln!("official items: {}", list.len());
        assert!(list.iter().any(|i| i.kind == Kind::Plugin));
        assert!(list.iter().any(|i| i.kind == Kind::Skill));
    }

    /// 真机联调：国内版走 Gitee 时也应完整读到插件与技能。
    #[test]
    #[ignore]
    fn live_catalog_china() {
        let list = catalog_for(crate::updater::Channel::China).expect("应能读取 Gitee 官方目录");
        eprintln!("china official items: {}", list.len());
        assert!(list.iter().any(|i| i.kind == Kind::Plugin));
        assert!(list.iter().any(|i| i.kind == Kind::Skill));
    }

    #[test]
    fn repo_official_folders_are_valid() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let plugins = root.join("plugins");
        let skills = root.join("skills");
        assert!(plugins.is_dir());
        assert!(skills.is_dir());
        let mut plugin_count = 0;
        for e in std::fs::read_dir(&plugins).unwrap().flatten() {
            let p = e.path();
            if p.extension().and_then(|x| x.to_str()) != Some("json") {
                continue;
            }
            let v: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
            assert!(v["id"].as_str().is_some());
            assert!(v["name"].as_str().is_some());
            plugin_count += 1;
        }
        assert!(plugin_count >= 5);
        for folder in ["code-review", "git-workflow"] {
            let dir = skills.join(folder);
            assert!(dir.join("SKILL.md").is_file());
            assert!(dir.join("skill.json").is_file());
        }
    }

    #[test]
    fn safe_ids_reject_path_traversal() {
        assert!(safe_id("zai"));
        assert!(safe_id("code-review"));
        assert!(!safe_id("../evil"));
        assert!(!safe_id("a/b"));
        assert!(!safe_id(""));
    }

    #[test]
    fn requires_are_parsed_and_sanitized() {
        let v = serde_json::json!({"requires": ["fai", "clashcore", "../evil", "fai"]});
        assert_eq!(parse_requires(&v), vec!["fai", "clashcore"]);
        let old = serde_json::json!({"dependencies": ["fai"]});
        assert_eq!(parse_requires(&old), vec!["fai"]);
        assert!(parse_requires(&serde_json::json!({})).is_empty());
    }
}
