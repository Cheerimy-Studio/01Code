//! 同发行版更新：国内版从 Gitee、国际版从 GitHub 检查最新版，下载单文件二进制、原地替换并重启。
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
pub const CURRENT_VERSION: &str = concat!(env!("CARGO_PKG_VERSION"), "-Opensource");
const EDITION: &str = "Opensource";
const BINARY_MARKER: &[u8] = b"01Code:edition=Opensource:";
const EXE: &str = "coding01-windows-x86_64.exe";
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
            Self::Global => format!("https://api.github.com/repos/{REPO}/releases"),
            Self::China => {
                format!("https://gitee.com/api/v5/repos/{GITEE_OWNER}/{GITEE_REPO}/releases")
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
    digest: Option<String>,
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
            .trim_start_matches(['v', 'V'])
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
    assets.iter().find_map(|a| {
        if a["name"].as_str() != Some(EXE) {
            return None;
        }
        let url = a["browser_download_url"]
            .as_str()
            .or_else(|| a["download_url"].as_str())?;
        if !url.starts_with("https://") {
            return None;
        }
        Some((EXE.into(), url.into(), a["size"].as_u64().unwrap_or(0)))
    })
}

/// 只接受精确的三段式稳定版本。按数字比较，不能依赖发布时间或列表顺序。
fn release_number(tag: &str) -> Option<[u64; 3]> {
    let tag = tag.strip_prefix(['v', 'V'])?;
    let version = tag.strip_suffix(EDITION)?.strip_suffix('-')?;
    let mut parts = version.split('.');
    let mut result = [0; 3];
    for part in &mut result {
        let s = parts.next()?;
        if !s.bytes().all(|b| b.is_ascii_digit()) || (s.len() > 1 && s.starts_with('0')) {
            return None;
        }
        *part = s.parse().ok()?;
    }
    parts.next().is_none().then_some(result)
}

fn latest_in_page(page: &[Value]) -> Option<([u64; 3], &Value)> {
    page.iter()
        .filter_map(|item| {
            if item
                .get("draft")
                .is_some_and(|v| v.as_bool() != Some(false))
                || item
                    .get("prerelease")
                    .is_some_and(|v| v.as_bool() != Some(false))
            {
                return None;
            }
            Some((release_number(item["tag_name"].as_str()?)?, item))
        })
        .max_by_key(|(number, _)| *number)
}

#[cfg(test)]
mod channel_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn filters_editions_and_sorts_numerically() {
        let other = if EDITION == "Official" {
            "Opensource"
        } else {
            "Official"
        };
        let items = json!([
          {"tag_name":format!("v99.0.0-{other}")},
          {"tag_name":format!("v2.10.2-{EDITION}")},
          {"tag_name":format!("v3.0.0-{EDITION}"),"prerelease":true},
          {"tag_name":format!("v3.0.0-{EDITION}"),"draft":true},
          {"tag_name":format!("V2.9.9-{EDITION}")},
          {"tag_name":"v9.0.0"}
        ]);
        assert_eq!(
            latest_in_page(items.as_array().unwrap()).unwrap().0,
            [2, 10, 2]
        );
        assert!(latest_in_page(&[json!({"tag_name":format!("v3.0.0-{other}")})]).is_none());
        for bad in [
            "v1..3",
            "1.2.3",
            "vv1.2.3",
            "v1.2.3-rc",
            "v1.2",
            "v1.2.3.4",
            "v1.2.03",
            "v+1.2.3",
        ] {
            assert_eq!(release_number(&format!("{bad}-{EDITION}")), None);
        }
    }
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

/// 国内与国际源只决定下载站点。发行版在编译时固定。
fn fetch_release(channel: Channel) -> Result<Value, String> {
    let mut best = None;
    let mut highest = None;
    for page in 1..=10 {
        let v = fetch_json(
            &format!("{}?per_page=100&page={page}", channel.api_url()),
            channel,
        )?;
        let items = v.as_array().ok_or("更新源没有返回发行列表")?;
        if let Some((number, item)) = latest_in_page(items) {
            if Some(number) > highest {
                highest = Some(number);
                best = Some(item.clone());
            }
        }
        if items.len() < 100 {
            break;
        }
    }
    best.ok_or_else(|| format!("{} 暂无 {EDITION} 正式版", channel.source_label()))
}

pub fn check_for(channel: Channel) -> Result<Release, String> {
    let v = fetch_release(channel)?;
    let tag = v["tag_name"].as_str().ok_or("缺少版本标签")?;
    let version = tag[1..].to_string();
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
        digest: assets
            .iter()
            .find(|a| a["name"] == asset_name)
            .and_then(|a| a["digest"].as_str())
            .map(str::to_owned),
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

fn valid_binary(bytes: &[u8], digest: Option<&str>) -> bool {
    use sha2::{Digest, Sha256};
    let marker = std::hint::black_box(BINARY_MARKER);
    bytes.windows(marker.len()).any(|w| w == marker)
        && digest.is_none_or(|value| format!("sha256:{:x}", Sha256::digest(bytes)) == value)
}

/// 下载并替换程序本体，随后启动新版本。失败时自动回滚到旧可执行文件。
pub fn download_and_install(rel: &Release) -> Result<(), String> {
    if release_number(&format!("v{}", rel.version)).is_none()
        || !version_gt(&rel.version, CURRENT_VERSION)
        || rel.asset_name != EXE
    {
        return Err("不允许跨发行版更新或回退版本".into());
    }
    const LIMIT: u64 = 128 * 1024 * 1024;
    if rel.size > LIMIT {
        return Err("更新包超过 128 MB".into());
    }
    let dir = updates_dir()?;
    let temp = dir.join(format!("download-{}", rel.asset_name));
    {
        let resp = client()?
            .get(&rel.url)
            .header("Accept", "application/octet-stream")
            .send()
            .map_err(|e| format!("下载更新失败：{e}"))?;
        if !resp.status().is_success() {
            return Err(format!("下载更新失败（HTTP {}）", resp.status().as_u16()));
        }
        let mut file =
            std::fs::File::create(&temp).map_err(|e| format!("无法写入更新文件：{e}"))?;
        std::io::copy(&mut std::io::Read::take(resp, LIMIT + 1), &mut file)
            .map_err(|e| format!("下载更新失败：{e}"))?;
        file.flush().map_err(|e| format!("写入更新文件失败：{e}"))?;
    }
    let downloaded = std::fs::metadata(&temp).map(|m| m.len()).unwrap_or(0);
    if downloaded > LIMIT || downloaded == 0 || (rel.size > 0 && downloaded != rel.size) {
        let _ = std::fs::remove_file(&temp);
        return Err("更新文件不完整，已取消安装".into());
    }
    if !is_windows_pe(&temp) {
        let _ = std::fs::remove_file(&temp);
        return Err("下载内容不是可执行程序，已取消安装".into());
    }

    let bytes = std::fs::read(&temp).map_err(|e| format!("无法读取更新文件：{e}"))?;
    if !valid_binary(&bytes, rel.digest.as_deref()) {
        let _ = std::fs::remove_file(&temp);
        return Err("更新文件的发行版或 SHA-256 校验失败".into());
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
    fn rejects_wrong_assets_and_mismatched_payloads() {
        assert!(asset_for_os(&[
            json!({"name":"other-windows.exe","browser_download_url":"https://x/file"})
        ])
        .is_none());
        assert!(
            asset_for_os(&[json!({"name":EXE,"browser_download_url":"http://x/file"})]).is_none()
        );
        assert!(!valid_binary(b"MZ-other", None));
        assert!(valid_binary(BINARY_MARKER, None));
        assert!(!valid_binary(BINARY_MARKER, Some("sha256:invalid")));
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
