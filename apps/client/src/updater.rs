//! 官方更新：国内版从 Gitee、国际版从 GitHub 检查最新版，下载单文件二进制、原地替换并重启。
//!
//! 只替换程序本体；`data/`（配置、账户、历史、记忆）、`plugins/`、`skills/`、
//! `fai/`、`clash/` 全部原样保留，因此更新后不会损坏已有数据或已安装的插件。

use serde_json::Value;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const REPO: &str = "Cheerimy-Studio/01Code";
pub const GITEE_OWNER: &str = "cheerimy-studio";
pub const GITEE_REPO: &str = "01Code";
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
const UA: &str = "01Code-updater";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Channel {
    China,
    Global,
}

impl Channel {
    pub fn from_config(value: Option<&str>) -> Self {
        match value.unwrap_or("").trim().to_ascii_lowercase().as_str() {
            "global" | "international" | "github" => Self::Global,
            _ => Self::China,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::China => "china",
            Self::Global => "global",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::China => "国内版",
            Self::Global => "国际版",
        }
    }

    /// 版本与官方市场的内容来源，供设置页明示渠道出处。
    pub fn source_label(self) -> &'static str {
        match self {
            Self::China => "Gitee",
            Self::Global => "GitHub",
        }
    }

    pub fn api_url(self) -> String {
        match self {
            Self::Global => format!("https://api.github.com/repos/{REPO}/releases/latest"),
            Self::China => {
                format!("https://gitee.com/api/v5/repos/{GITEE_OWNER}/{GITEE_REPO}/releases/latest")
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct Release {
    pub version: String,
    pub notes: String,
    pub asset_name: String,
    pub url: String,
    pub size: u64,
}

fn api_url_for(channel: Channel) -> String {
    channel.api_url()
}

fn client() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(30))
        .user_agent(UA)
        .build()
        .map_err(|e| e.to_string())
}

/// 比较 `1.2.3` 形式版本号；非数字段按 0 处理，后缀（如 `1.2.3-beta`）忽略。
pub fn version_gt(a: &str, b: &str) -> bool {
    let nums = |s: &str| -> Vec<u64> {
        s.trim()
            .trim_start_matches('v')
            .split(|c: char| !c.is_ascii_digit() && c != '.')
            .next()
            .unwrap_or("")
            .split('.')
            .map(|p| p.parse::<u64>().unwrap_or(0))
            .collect()
    };
    let (x, y) = (nums(a), nums(b));
    for i in 0..x.len().max(y.len()) {
        let (l, r) = (
            x.get(i).copied().unwrap_or(0),
            y.get(i).copied().unwrap_or(0),
        );
        if l != r {
            return l > r;
        }
    }
    false
}

/// 从 Release assets 里挑当前平台的可执行文件（纯函数，便于测试）。
pub fn asset_for_os(assets: &[Value]) -> Option<(String, String, u64)> {
    let wanted = ["coding01-windows-x86_64.exe", "windows-x86_64.exe"];

    for name in wanted {
        if let Some(a) = assets.iter().find(|a| a["name"].as_str() == Some(name)) {
            let url = a["browser_download_url"]
                .as_str()
                .or_else(|| a["download_url"].as_str())
                .unwrap_or("");
            if !url.is_empty() {
                return Some((
                    name.to_string(),
                    url.to_string(),
                    a["size"].as_u64().unwrap_or(0),
                ));
            }
        }
    }
    // 兜底：名字里带平台关键词的其它命名（自定义 Release 也能更新）。
    let key = "windows";
    assets
        .iter()
        .find(|a| {
            let n = a["name"].as_str().unwrap_or("").to_ascii_lowercase();
            n.contains(key) && (n.ends_with(".exe") || n.ends_with(".bin"))
        })
        .and_then(|a| {
            let name = a["name"].as_str()?.to_string();
            let url = a["browser_download_url"]
                .as_str()
                .or_else(|| a["download_url"].as_str())?
                .to_string();
            Some((name, url, a["size"].as_u64().unwrap_or(0)))
        })
}

fn fetch_json(url: &str, channel: Channel) -> Result<Value, String> {
    let mut req = client()?.get(url);
    req = match channel {
        Channel::Global => req.header("Accept", "application/vnd.github+json"),
        Channel::China => req.header("Accept", "application/json"),
    };
    let resp = req.send().map_err(|e| format!("检查更新失败：{e}"))?;
    let status = resp.status();
    if !status.is_success() {
        return Err(format!("检查更新失败（HTTP {}）", status.as_u16()));
    }
    resp.json().map_err(|e| format!("更新信息解析失败：{e}"))
}

/// 拉取最新 Release 信息；Gitee 暂无 `/releases/latest` 时回退到 Release 列表。
fn fetch_release(channel: Channel) -> Result<Value, String> {
    let latest = fetch_json(&api_url_for(channel), channel);
    match latest {
        Ok(v) => Ok(v),
        Err(e) if channel == Channel::China && e.contains("HTTP 404") => {
            let list = fetch_json(
                &format!("https://gitee.com/api/v5/repos/{GITEE_OWNER}/{GITEE_REPO}/releases"),
                channel,
            )?;
            list.as_array()
                .and_then(|arr| arr.first().cloned())
                .ok_or_else(|| "国内源暂无正式发行版，请稍后再试".to_string())
        }
        Err(e) => Err(e),
    }
}

/// 拉取最新 Release 信息；不下载文件。
pub fn check_for(channel: Channel) -> Result<Release, String> {
    let v = fetch_release(channel)?;
    let tag = v["tag_name"].as_str().unwrap_or("").trim();
    let version = tag.trim_start_matches('v').to_string();
    if version.is_empty() {
        return Err("Release 缺少版本号".into());
    }
    let assets = v["assets"]
        .as_array()
        .map(Vec::as_slice)
        .or_else(|| v["attach_files"].as_array().map(Vec::as_slice))
        .unwrap_or(&[]);
    let (asset_name, url, size) =
        asset_for_os(assets).ok_or_else(|| "该 Release 没有当前平台的可执行文件".to_string())?;
    Ok(Release {
        version,
        notes: v["body"].as_str().unwrap_or("").chars().take(600).collect(),
        asset_name,
        url,
        size,
    })
}

fn updates_dir() -> Result<PathBuf, String> {
    let dir = crate::config::app_dir().join("updates");
    std::fs::create_dir_all(&dir).map_err(|e| format!("无法创建更新目录：{e}"))?;
    Ok(dir)
}

fn backup_path(exe: &Path) -> PathBuf {
    exe.with_extension("exe.bak")
}

/// 防止把下载页 / 错误 HTML 当成程序本体换入。
fn is_windows_pe(path: &Path) -> bool {
    use std::io::Read;
    let Ok(mut f) = std::fs::File::open(path) else {
        return false;
    };
    let mut head = [0u8; 2];
    f.read_exact(&mut head).is_ok() && &head == b"MZ"
}

/// 原子换入新可执行文件；失败时回滚。不触碰 data/ 与插件目录。
fn swap_binary(exe: &Path, temp: &Path) -> Result<(), String> {
    let backup = backup_path(exe);
    if backup.exists() {
        let _ = std::fs::remove_file(&backup);
    }
    std::fs::rename(exe, &backup)
        .map_err(|e| format!("无法备份当前版本：{e}（请关闭其它 01Code 实例后重试）"))?;
    if let Err(e) = std::fs::rename(temp, exe) {
        let _ = std::fs::rename(&backup, exe);
        return Err(format!("安装更新失败：{e}"));
    }
    Ok(())
}

/// 下载并替换程序本体，随后启动新版本。失败时自动回滚到旧可执行文件。
pub fn download_and_install(rel: &Release) -> Result<(), String> {
    let dir = updates_dir()?;
    let temp = dir.join(format!("download-{}", rel.asset_name));
    {
        let mut resp = client()?
            .get(&rel.url)
            .header("Accept", "application/octet-stream")
            .send()
            .map_err(|e| format!("下载更新失败：{e}"))?;
        if !resp.status().is_success() {
            return Err(format!("下载更新失败（HTTP {}）", resp.status().as_u16()));
        }
        let mut file =
            std::fs::File::create(&temp).map_err(|e| format!("无法写入更新文件：{e}"))?;
        resp.copy_to(&mut file)
            .map_err(|e| format!("下载更新失败：{e}"))?;
        let _ = file.flush();
    }
    let downloaded = std::fs::metadata(&temp).map(|m| m.len()).unwrap_or(0);
    if downloaded == 0 || (rel.size > 0 && downloaded < rel.size / 2) {
        let _ = std::fs::remove_file(&temp);
        return Err("更新文件不完整，已取消安装".into());
    }
    if !is_windows_pe(&temp) {
        let _ = std::fs::remove_file(&temp);
        return Err("下载内容不是可执行程序，已取消安装".into());
    }

    let exe = std::env::current_exe().map_err(|e| format!("无法定位程序文件：{e}"))?;
    swap_binary(&exe, &temp)?;
    match std::process::Command::new(&exe).spawn() {
        Ok(_) => {
            // 新版本已启动；旧 exe 留作回滚副本，不影响 data/ 与插件目录。
            Ok(())
        }
        Err(e) => {
            let _ = std::fs::rename(&exe, &temp);
            let _ = std::fs::rename(backup_path(&exe), &exe);
            Err(format!("更新完成但无法启动新版本：{e}"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn version_comparison_handles_suffixes() {
        assert!(version_gt("0.0.8", "0.0.7"));
        assert!(version_gt("v1.2.0-beta", "1.1.9"));
        assert!(!version_gt("0.0.7", "0.0.7"));
        assert!(!version_gt("0.0.7", "0.0.8"));
    }

    /// 真机联调：确认 GitHub Releases API 与资产命名可被更新器识别。
    #[test]
    #[ignore]
    fn live_check_release() {
        let rel = check_for(Channel::Global).expect("应能读取最新 Release");
        eprintln!("latest v{} · {}", rel.version, rel.asset_name);
        assert!(!rel.version.is_empty());
    }

    /// 真机联调：国内版 Gitee Release 与资产命名应可被更新器识别。
    #[test]
    #[ignore]
    fn live_check_release_china() {
        let rel = check_for(Channel::China).expect("应能读取 Gitee 最新 Release");
        eprintln!("china latest v{} · {}", rel.version, rel.asset_name);
        assert_eq!(rel.asset_name, "coding01-windows-x86_64.exe");
    }

    #[test]
    fn rejects_non_pe_download() {
        let dir = std::env::temp_dir().join(format!(
            "01code-pe-test-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let html = dir.join("error.html");
        let exe = dir.join("ok.exe");
        std::fs::write(&html, "<html>404</html>").unwrap();
        std::fs::write(&exe, b"MZ\x90\x00").unwrap();
        assert!(!is_windows_pe(&html));
        assert!(is_windows_pe(&exe));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn binary_swap_keeps_user_data() {
        let dir = std::env::temp_dir().join(format!(
            "01code-updater-test-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("coding01.exe");
        let data = dir.join("data");
        let new = dir.join("new.exe");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("config.json"), "{\"ptero\":{}}").unwrap();
        std::fs::write(&exe, b"old").unwrap();
        std::fs::write(&new, b"new").unwrap();

        swap_binary(&exe, &new).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"new");
        assert!(backup_path(&exe).exists());
        assert_eq!(
            std::fs::read_to_string(data.join("config.json")).unwrap(),
            "{\"ptero\":{}}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn picks_platform_asset() {
        let assets = vec![
            json!({"name": "01Code-windows-x86_64.zip", "browser_download_url": "https://x/zip", "size": 10}),
            json!({"name": "coding01-windows-x86_64.exe", "browser_download_url": "https://x/exe", "size": 42}),
            json!({"name": "coding01-windows-invalid.zip", "browser_download_url": "https://x/zip2", "size": 43}),
        ];
        assert_eq!(
            asset_for_os(&assets).expect("应选到平台资产"),
            (
                "coding01-windows-x86_64.exe".into(),
                "https://x/exe".into(),
                42
            )
        );
    }
}
