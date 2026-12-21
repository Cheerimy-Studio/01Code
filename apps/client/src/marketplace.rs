//! 官方插件 / 技能市场：目录以 GitHub 仓库 `plugins/` `skills/` 为准。
//!
//! 发布包不再内置这些文件；用户在「插件中心 → 官方市场」里按需下载启用。
//! 更新只覆盖清单/技能文件，不碰本机 `data/`（配置、凭据、启停状态）。
//!
//! 下载一律走「渠道自己的内容接口」，不用 API 返回的 `download_url`：
//! GitHub 的 `download_url` 指向 `raw.githubusercontent.com`，国内经常整段
//! 不可达，清单下载失败会被静默丢弃，表现就是「官方目录为空 / 拉不到插件」。
//! 这里改成 `api.github.com/contents/<path>` + `Accept: application/vnd.github.raw`
//! 与 Gitee 的 `/raw/main/<path>`，两条都在各自渠道内直连；任一渠道失败时
//! 再试另一条。

use serde_json::Value;
use std::time::Duration;

pub const REPO: &str = "Cheerimy-Studio/01Code";
pub const GITEE_OWNER: &str = "cheerimy-studio";
pub const GITEE_REPO: &str = "01Code";
const API: &str = "https://api.github.com";
const GITEE_API: &str = "https://gitee.com/api/v5";
const GITEE_RAW: &str = "https://gitee.com";
const UA: &str = "01Code-market";

/// 社区投稿入口：仓库的 Issue 表单。审核通过后由 `community-submission`
/// 工作流自动合并，清单里的 `author` 保留原作者。
pub const SUBMIT_URL: &str =
    "https://github.com/Cheerimy-Studio/01Code/issues/new?template=plugin-submission.yml";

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
    /// `(本地文件名, 仓库相对路径)`：插件只有 `<id>.json`，技能有 `SKILL.md` / `skill.json`。
    pub files: Vec<(String, String)>,
    /// 依赖的插件 id：必须已安装才能下载启用。
    pub requires: Vec<String>,
    /// 依赖的文件（相对软件目录）：必须存在才能下载启用。
    pub requires_files: Vec<String>,
}

fn client() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(30))
        .user_agent(UA)
        .build()
        .map_err(|e| e.to_string())
}

fn other(channel: crate::updater::Channel) -> crate::updater::Channel {
    match channel {
        crate::updater::Channel::China => crate::updater::Channel::Global,
        crate::updater::Channel::Global => crate::updater::Channel::China,
    }
}

/// 当前配置的渠道：国内版走 Gitee，国际版走 GitHub。
fn channel() -> crate::updater::Channel {
    crate::updater::Channel::from_config(crate::config::read()["update_channel"].as_str())
}

/// 目录接口：列出 `plugins/` 或 `skills/` 下的条目。
fn api_get(channel: crate::updater::Channel, path: &str) -> Result<Value, String> {
    let (url, accept) = match channel {
        crate::updater::Channel::Global => (
            format!("{API}/repos/{REPO}/contents/{path}"),
            "application/vnd.github+json",
        ),
        crate::updater::Channel::China => (
            format!("{GITEE_API}/repos/{GITEE_OWNER}/{GITEE_REPO}/contents/{path}"),
            "application/json",
        ),
    };
    let resp = client()?
        .get(url)
        .header("Accept", accept)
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

fn api_get_any(channel: crate::updater::Channel, path: &str) -> Result<Value, String> {
    api_get(channel, path).or_else(|first| api_get(other(channel), path).map_err(|_| first))
}

/// 文件内容：走渠道自己的 raw 接口，绕开 `raw.githubusercontent.com`。
fn raw_text(channel: crate::updater::Channel, path: &str) -> Result<String, String> {
    let (url, accept) = match channel {
        crate::updater::Channel::Global => (
            format!("{API}/repos/{REPO}/contents/{path}"),
            "application/vnd.github.raw",
        ),
        crate::updater::Channel::China => (
            format!("{GITEE_RAW}/{GITEE_OWNER}/{GITEE_REPO}/raw/main/{path}"),
            "text/plain",
        ),
    };
    let resp = client()?
        .get(url)
        .header("Accept", accept)
        .send()
        .map_err(|e| format!("下载 {path} 失败：{e}"))?;
    if !resp.status().is_success() {
        return Err(format!(
            "下载 {path} 失败（HTTP {}）",
            resp.status().as_u16()
        ));
    }
    resp.text().map_err(|e| format!("读取 {path} 失败：{e}"))
}

fn fetch_text(channel: crate::updater::Channel, path: &str) -> Result<String, String> {
    raw_text(channel, path).or_else(|first| raw_text(other(channel), path).map_err(|_| first))
}

/// 只接受安全 ID，避免仓库路径穿越到本地目录之外。
pub fn safe_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn str_list(v: &Value) -> Vec<String> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| x.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

fn plugin_item(channel: crate::updater::Channel, entry: &Value) -> Option<Item> {
    let filename = entry["name"].as_str()?;
    if !filename.ends_with(".json") {
        return None;
    }
    let id = filename.trim_end_matches(".json").to_string();
    if !safe_id(&id) {
        return None;
    }
    let path = format!("plugins/{filename}");
    let text = fetch_text(channel, &path).ok()?;
    let v: Value = serde_json::from_str(&text).ok()?;
    Some(Item {
        kind: Kind::Plugin,
        id,
        name: v["name"].as_str().unwrap_or("未命名插件").to_string(),
        description: v["description"].as_str().unwrap_or("").to_string(),
        version: v["version"].as_str().unwrap_or("1.0.0").to_string(),
        files: vec![(filename.to_string(), path)],
        requires: str_list(&v["requires"]),
        requires_files: str_list(&v["requires_files"]),
    })
}

fn skill_item(channel: crate::updater::Channel, entry: &Value) -> Option<Item> {
    if entry["type"].as_str() != Some("dir") {
        return None;
    }
    let id = entry["name"].as_str()?.to_string();
    if !safe_id(&id) {
        return None;
    }
    // 直接按约定路径取文件，比再列一次子目录少一次请求、少一处失败点。
    let readme = fetch_text(channel, &format!("skills/{id}/SKILL.md")).ok()?;
    let mut files = vec![("SKILL.md".to_string(), format!("skills/{id}/SKILL.md"))];
    let meta = fetch_text(channel, &format!("skills/{id}/skill.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok());
    if meta.is_some() {
        files.push(("skill.json".to_string(), format!("skills/{id}/skill.json")));
    }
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
        requires: meta
            .as_ref()
            .map(|v| str_list(&v["requires"]))
            .unwrap_or_default(),
        requires_files: meta
            .as_ref()
            .map(|v| str_list(&v["requires_files"]))
            .unwrap_or_default(),
    })
}

/// 拉取官方插件与技能清单（网络调用，调用方应放到后台线程）。
pub fn catalog() -> Result<Vec<Item>, String> {
    catalog_for(channel())
}

pub fn catalog_for(channel: crate::updater::Channel) -> Result<Vec<Item>, String> {
    let plugins = api_get_any(channel, "plugins")?;
    let skills = api_get_any(channel, "skills")?;
    let plugin_entries = plugins.as_array().map(Vec::as_slice).unwrap_or(&[]);
    let mut out: Vec<Item> = plugin_entries
        .iter()
        .filter_map(|e| plugin_item(channel, e))
        .collect();
    // 目录里有清单却一个都没解析出来，说明是下载环节坏了；把原因带出去，
    // 而不是让界面显示成「官方目录为空」。
    if out.is_empty() && !plugin_entries.is_empty() {
        let first = plugin_entries
            .iter()
            .filter_map(|e| e["name"].as_str())
            .find(|n| n.ends_with(".json"))
            .unwrap_or("plugins/");
        let reason = fetch_text(channel, &format!("plugins/{first}"))
            .err()
            .unwrap_or_else(|| "清单内容无法解析".into());
        return Err(format!("官方插件清单下载失败：{reason}"));
    }
    out.extend(
        skills
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|e| skill_item(channel, e)),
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

fn plugin_installed(id: &str) -> bool {
    let dir = crate::plugins::dir();
    dir.join(format!("{id}.json")).is_file() || dir.join(id).join("plugin.json").is_file()
}

/// 依赖的显示名：优先读本地清单里的 `name`，没装就按官方 id 映射，最后退回 id。
fn dep_name(id: &str) -> String {
    let dir = crate::plugins::dir();
    for p in [
        dir.join(format!("{id}.json")),
        dir.join(id).join("plugin.json"),
    ] {
        if let Ok(t) = std::fs::read_to_string(&p) {
            if let Ok(v) = serde_json::from_str::<Value>(&t) {
                if let Some(n) = v["name"].as_str().filter(|s| !s.is_empty()) {
                    return n.to_string();
                }
            }
        }
    }
    match id {
        "fai" => "FreeAIControl",
        "clashcore" => "ClashCore",
        "capy" => "Capy",
        "ptero" => "Ptero Guest",
        "zai" => "Z-AI",
        "zhipu" => "智谱 BigModel",
        other => other,
    }
    .to_string()
}

/// 缺失的依赖（空 = 齐全）。插件依赖按显示名返回，文件依赖按路径返回。
pub fn missing_deps(item: &Item) -> Vec<String> {
    let mut out = Vec::new();
    for id in &item.requires {
        if !plugin_installed(id) {
            out.push(dep_name(id));
        }
    }
    for path in &item.requires_files {
        if !crate::config::app_dir().join(path).is_file() {
            out.push(path.clone());
        }
    }
    out
}

/// 依赖解析：能顺手补装的依赖（按目录顺序，去重）+ 补不了的缺失项。
///
/// 「补不了」指依赖不在官方目录里（例如 `fai/FreeAIControl.exe` 这种随包文件
/// 缺失），只能提示用户自己处理；能补的则先装依赖再装本体，省掉用户手动
/// 一个个点、也避免装到一半才发现缺东西。
pub fn resolve_deps(item: &Item, catalog: &[Item]) -> (Vec<Item>, Vec<String>) {
    let mut install: Vec<Item> = Vec::new();
    let mut blocked: Vec<String> = Vec::new();
    for id in &item.requires {
        if plugin_installed(id) {
            continue;
        }
        match catalog
            .iter()
            .find(|c| c.kind == Kind::Plugin && &c.id == id)
        {
            Some(dep) if !install.iter().any(|d| d.id == dep.id) => install.push(dep.clone()),
            Some(_) => {}
            None => blocked.push(dep_name(id)),
        }
    }
    for path in &item.requires_files {
        if !crate::config::app_dir().join(path).is_file() {
            blocked.push(path.clone());
        }
    }
    (install, blocked)
}

/// 卡片按钮的四种状态。抽成纯函数，UI 只负责画，逻辑可单测。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// 可下载启用
    Install,
    /// 有新版本可更新
    Update,
    /// 已安装且最新
    Installed,
    /// 依赖不齐，先装依赖
    Blocked,
}

pub fn action(item: &Item, catalog: &[Item]) -> Action {
    let installed = installed(item);
    let update = has_update(item);
    // 目录里能补装的依赖不算「拦路」——点下去会自动先装依赖。
    let (_, blocked) = resolve_deps(item, catalog);
    if !blocked.is_empty() && (!installed || update) {
        Action::Blocked
    } else if update {
        Action::Update
    } else if installed {
        Action::Installed
    } else {
        Action::Install
    }
}

/// 下载并无损安装：插件先写临时文件再替换并保留旧版本备份；技能先在临时目录
/// 完整写入后整体换入，避免中途失败留下半套文件。
///
/// 依赖不齐时直接拒绝——半套组件装上去只会让用户在别处撞到更难懂的报错。
pub fn install(item: &Item) -> Result<(), String> {
    if !safe_id(&item.id) {
        return Err("无效的插件 ID".into());
    }
    let missing = missing_deps(item);
    if !missing.is_empty() {
        return Err(format!("缺少依赖：{}", missing.join("、")));
    }
    let channel = channel();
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
    for (name, path) in &item.files {
        if name.contains('/') || name.contains('\\') || name == ".." {
            return Err("官方文件包含非法路径".into());
        }
        let text = fetch_text(channel, path)?;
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

    /// 真机联调：确认官方目录能被市场识别，且清单能真正下载下来。
    #[test]
    #[ignore]
    fn live_catalog() {
        for channel in [
            crate::updater::Channel::Global,
            crate::updater::Channel::China,
        ] {
            let list = catalog_for(channel).expect("应能读取官方目录");
            eprintln!("{}: official items: {}", channel.as_str(), list.len());
            assert!(list.iter().any(|i| i.kind == Kind::Plugin));
            assert!(list.iter().any(|i| i.kind == Kind::Skill));
            // 清单真的解析出了名字，而不是占位
            assert!(list
                .iter()
                .filter(|i| i.kind == Kind::Plugin)
                .all(|i| i.name != "未命名插件"));
        }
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

    /// 官方清单里的依赖必须指向真实存在的插件 id，否则市场会永远装不上。
    #[test]
    fn official_requires_point_at_official_plugins() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let plugins = root.join("plugins");
        let mut ids = Vec::new();
        for e in std::fs::read_dir(&plugins).unwrap().flatten() {
            let p = e.path();
            if p.extension().and_then(|x| x.to_str()) != Some("json") {
                continue;
            }
            let v: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
            ids.push(v["id"].as_str().unwrap_or("").to_string());
        }
        for e in std::fs::read_dir(&plugins).unwrap().flatten() {
            let p = e.path();
            if p.extension().and_then(|x| x.to_str()) != Some("json") {
                continue;
            }
            let v: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
            for dep in str_list(&v["requires"]) {
                assert!(
                    ids.contains(&dep),
                    "{} 依赖了不存在的插件 {dep}",
                    v["id"].as_str().unwrap_or("?")
                );
            }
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
    fn missing_deps_reports_uninstalled_plugin_and_absent_file() {
        let item = Item {
            kind: Kind::Plugin,
            id: "unit-test-dep".into(),
            name: "Unit".into(),
            description: String::new(),
            version: "1.0.0".into(),
            files: Vec::new(),
            requires: vec!["no-such-plugin-xyz".into()],
            requires_files: vec!["no/such/file.bin".into()],
        };
        let missing = missing_deps(&item);
        assert_eq!(missing.len(), 2);
        assert!(missing.iter().any(|m| m == "no/such/file.bin"));
        assert!(install(&item).is_err(), "依赖缺失时必须拒绝安装");
        assert_eq!(action(&item, &[]), Action::Blocked);
    }

    /// 依赖齐全的组件不该被拦；没有依赖声明的更不该。
    #[test]
    fn action_is_install_when_dependencies_are_satisfied() {
        let item = Item {
            kind: Kind::Plugin,
            id: "unit-test-free".into(),
            name: "Free".into(),
            description: String::new(),
            version: "1.0.0".into(),
            files: Vec::new(),
            requires: Vec::new(),
            requires_files: Vec::new(),
        };
        assert!(missing_deps(&item).is_empty());
        assert_eq!(action(&item, &[]), Action::Install);
    }

    /// 目录里有的依赖要能被自动补装；目录里没有的才算拦路。
    #[test]
    fn resolve_deps_installs_known_and_blocks_unknown() {
        let dep = Item {
            kind: Kind::Plugin,
            id: "unit-dep-known".into(),
            name: "Known".into(),
            description: String::new(),
            version: "1.0.0".into(),
            files: Vec::new(),
            requires: Vec::new(),
            requires_files: Vec::new(),
        };
        let item = Item {
            kind: Kind::Plugin,
            id: "unit-needs-two".into(),
            name: "Needs".into(),
            description: String::new(),
            version: "1.0.0".into(),
            files: Vec::new(),
            requires: vec!["unit-dep-known".into(), "unit-dep-absent".into()],
            requires_files: Vec::new(),
        };
        let (install, blocked) = resolve_deps(&item, std::slice::from_ref(&dep));
        assert_eq!(install.len(), 1);
        assert_eq!(install[0].id, "unit-dep-known");
        assert_eq!(blocked.len(), 1);
        assert_eq!(blocked[0], "unit-dep-absent");
        // 还有补不了的依赖 → 仍然拦路
        assert_eq!(action(&item, std::slice::from_ref(&dep)), Action::Blocked);

        // 只依赖目录里有的插件时不该拦路：点下去会自动先装依赖。
        let only_known = Item {
            requires: vec!["unit-dep-known".into()],
            ..item.clone()
        };
        let (install, blocked) = resolve_deps(&only_known, std::slice::from_ref(&dep));
        assert_eq!(install.len(), 1);
        assert!(blocked.is_empty());
        assert_eq!(
            action(&only_known, std::slice::from_ref(&dep)),
            Action::Install
        );
    }

    /// 真机联调：从官方目录下载并安装一个插件，确认下载链路真的通。
    /// 会写进测试可执行文件同级的 `plugins/`，结束后清理。
    #[test]
    #[ignore]
    fn live_install_plugin() {
        let list = catalog().expect("应能读取官方目录");
        let item = list
            .iter()
            .find(|i| i.kind == Kind::Plugin && i.id == "fai")
            .expect("官方目录里应有 fai 插件");
        let target = crate::plugins::dir().join("fai.json");
        let _ = std::fs::remove_file(&target);
        install(item).expect("应能安装 fai 插件");
        let text = std::fs::read_to_string(&target).expect("安装后应存在 fai.json");
        let v: Value = serde_json::from_str(&text).expect("装出来的清单应是合法 JSON");
        assert_eq!(v["id"].as_str(), Some("fai"));
        assert_eq!(v["name"].as_str(), Some("FreeAIControl"));
        eprintln!("installed fai.json ({} bytes)", text.len());
        let _ = std::fs::remove_file(&target);
    }
}
