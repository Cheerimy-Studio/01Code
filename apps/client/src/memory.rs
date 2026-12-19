//! 项目记忆 — 由 Agent 自己写入、跨会话保留的长期笔记。
//!
//! 存储位置固定在应用数据目录下，按工作区隔离，不写进用户仓库，避免污染 git。
//! 每轮请求会把最近若干条记忆注入 system prompt，让模型在新会话里仍记得
//! 项目约定、用户偏好和已经确认过的结论。

use std::{
    collections::hash_map::DefaultHasher,
    hash::{Hash, Hasher},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

/// 单条记忆的最大字符数，防止模型一次写入超长文本挤占上下文。
const MAX_ENTRY_CHARS: usize = 600;
/// 记忆文件上限，超出后从最旧的条目开始丢弃。
const MAX_FILE_BYTES: usize = 64 * 1024;
/// 注入 system prompt 的上限。
const MAX_INJECT_CHARS: usize = 2_400;

fn root() -> PathBuf {
    crate::config::data_dir().join("memory")
}

/// 工作区指纹：路径哈希 + 目录名，既可读又不会因重名互相覆盖。
fn workspace_key(ws: &Path) -> String {
    let mut hasher = DefaultHasher::new();
    ws.to_string_lossy().to_lowercase().hash(&mut hasher);
    let name = ws
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "workspace".into())
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect::<String>();
    format!("{name}-{:016x}", hasher.finish())
}

/// 记忆文件路径（每个工作区一个）。
pub fn path(ws: &Path) -> PathBuf {
    root().join(workspace_key(ws)).join("MEMORY.md")
}

fn read_raw(ws: &Path) -> String {
    std::fs::read_to_string(path(ws)).unwrap_or_default()
}

/// 本地日期（UTC）。不引入 chrono，仅用于记忆条目排序与粗粒度时间感。
fn stamp() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0) as i64;
    let (y, m, d) = civil_from_days(secs.div_euclid(86_400));
    format!("{y:04}-{m:02}-{d:02}")
}

/// Howard Hinnant 的 days → civil date 算法。
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn normalize_entry(content: &str) -> String {
    let flat = content
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let flat = flat.trim_start_matches(['-', '*', '·']).trim();
    let clipped: String = flat.chars().take(MAX_ENTRY_CHARS).collect();
    if flat.chars().count() > MAX_ENTRY_CHARS {
        format!("{clipped}…")
    } else {
        clipped
    }
}

/// 读取全部记忆原文（用于 read_memory 工具）。
pub fn load(ws: &Path) -> String {
    let raw = read_raw(ws);
    if raw.lines().any(|l| l.trim_start().starts_with("- ")) {
        raw.trim_end().to_string()
    } else {
        "（暂无项目记忆）".to_string()
    }
}

/// 注入 system prompt 的记忆块；无记忆时返回空串。
pub fn prompt_block(ws: &Path) -> String {
    let raw = read_raw(ws);
    let entries: Vec<&str> = raw
        .lines()
        .filter(|l| l.trim_start().starts_with("- "))
        .collect();
    if entries.is_empty() {
        return String::new();
    }
    let mut picked: Vec<String> = Vec::new();
    let mut used = 0usize;
    // 从最新往回取，保证优先保留最近的结论
    for line in entries.iter().rev() {
        let len = line.chars().count() + 1;
        if used + len > MAX_INJECT_CHARS && !picked.is_empty() {
            break;
        }
        picked.push((*line).to_string());
        used += len;
    }
    picked.reverse();
    format!(
        "项目记忆（你自己在以往会话中记录的内容，可作为参考；与当前实际观察冲突时以实际观察为准）：\n{}\n\
需要更新时用 save_memory 写入；需要完整内容时用 read_memory。",
        picked.join("\n")
    )
}

fn write_all(ws: &Path, entries: &[String]) -> Result<(), String> {
    let p = path(ws);
    let dir = p.parent().ok_or("记忆目录无效")?;
    std::fs::create_dir_all(dir).map_err(|e| format!("创建记忆目录失败：{e}"))?;
    let mut text = String::from("# 01Code 项目记忆\n\n");
    for e in entries {
        text.push_str(e);
        text.push('\n');
    }
    // 超限时从最早的条目开始丢弃
    let mut lines: Vec<String> = entries.to_vec();
    while text.len() > MAX_FILE_BYTES && lines.len() > 1 {
        lines.remove(0);
        text = format!("# 01Code 项目记忆\n\n{}\n", lines.join("\n"));
    }
    crate::config::private_write_bytes(&p, text.as_bytes())
}

/// 追加一条记忆；重复内容会被跳过，避免同一结论反复写入。
pub fn append(ws: &Path, content: &str) -> Result<String, String> {
    let entry = normalize_entry(content);
    if entry.is_empty() {
        return Err("记忆内容为空".into());
    }
    let line = format!("- {} · {entry}", stamp());
    let raw = read_raw(ws);
    if raw.lines().any(|l| l.trim() == line.trim()) {
        return Ok("这条记忆已经存在，未重复写入".into());
    }
    // 去掉日期后比较，避免同一天同一句话写两遍
    let body = format!(" · {entry}");
    if raw.lines().any(|l| l.trim_end().ends_with(&body)) {
        return Ok("这条记忆已经存在，未重复写入".into());
    }
    let mut lines: Vec<String> = raw
        .lines()
        .filter(|l| l.trim_start().starts_with("- "))
        .map(|l| l.to_string())
        .collect();
    lines.push(line);
    write_all(ws, &lines)?;
    Ok(format!("已记住（当前共 {} 条）：{entry}", lines.len()))
}

/// 用新内容替换一条旧记忆（按包含关系匹配，需唯一）。
pub fn replace(ws: &Path, old: &str, content: &str) -> Result<String, String> {
    let old = old.trim();
    if old.is_empty() {
        return Err("replace_old 不能为空".into());
    }
    let entry = normalize_entry(content);
    if entry.is_empty() {
        return Err("记忆内容为空".into());
    }
    let raw = read_raw(ws);
    let mut lines: Vec<String> = raw
        .lines()
        .filter(|l| l.trim_start().starts_with("- "))
        .map(|l| l.to_string())
        .collect();
    let hits: Vec<usize> = lines
        .iter()
        .enumerate()
        .filter(|(_, l)| l.contains(old))
        .map(|(i, _)| i)
        .collect();
    match hits.len() {
        0 => return Err("没有找到要替换的记忆".into()),
        1 => {}
        n => return Err(format!("匹配到 {n} 条记忆，请给出更精确的片段")),
    }
    lines[hits[0]] = format!("- {} · {entry}", stamp());
    write_all(ws, &lines)?;
    Ok(format!("已更新记忆：{entry}"))
}

/// 删除包含指定片段的记忆（需唯一）。
pub fn forget(ws: &Path, needle: &str) -> Result<String, String> {
    let needle = needle.trim();
    if needle.is_empty() {
        return Err("forget 需要指定要删除的片段".into());
    }
    let raw = read_raw(ws);
    let mut lines: Vec<String> = raw
        .lines()
        .filter(|l| l.trim_start().starts_with("- "))
        .map(|l| l.to_string())
        .collect();
    let before = lines.len();
    lines.retain(|l| !l.contains(needle));
    let removed = before - lines.len();
    if removed == 0 {
        return Err("没有找到匹配的记忆".into());
    }
    write_all(ws, &lines)?;
    Ok(format!("已删除 {removed} 条记忆"))
}

/// 测试专用：在独立数据目录（`CODING01_HOME`）里跑 async 闭包，结束后还原环境。
///
/// 记忆的根目录是 `config::data_dir()/memory`，而 data_dir 每次调用都读
/// `CODING01_HOME`。并行用例里谁改了这个变量，其它模块（history / browser /
/// skills / agent）的用例就可能把记忆写进别人的临时目录，表现为随机
/// 测试专用：在独立数据目录（`CODING01_HOME`）里跑闭包，结束后还原环境。
///
/// 记忆的根目录是 `config::data_dir()/memory`，而 data_dir 每次调用都读
/// `CODING01_HOME`。并行用例里谁改了这个变量，其它模块的用例就可能把记忆
/// 写进别人的临时目录，表现为随机「读不到刚写入的记忆」。
/// 整段持有跨模块测试锁，保证与其它改环境变量的用例互不踩踏。
#[cfg(test)]
pub(crate) fn isolated<T>(name: &str, f: impl FnOnce() -> T) -> T {
    let _guard = crate::agent::test_lock();
    let prev = std::env::var_os("CODING01_HOME");
    let dir = std::env::temp_dir().join(format!("01code-memory-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::env::set_var("CODING01_HOME", &dir);
    let out = f();
    match prev {
        Some(v) => std::env::set_var("CODING01_HOME", v),
        None => std::env::remove_var("CODING01_HOME"),
    }
    let _ = std::fs::remove_dir_all(&dir);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_ws(name: &str) -> PathBuf {
        // 名字带进程号 + 纳秒时间戳：CI 上多次运行/并行 job 不会共用同一个
        // workspace_key，避免上一次残留的 MEMORY.md 让 replace 的唯一性断言失败。
        let uniq = format!(
            "{}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0),
            name
        );
        let dir = std::env::temp_dir().join(format!("01code-memory-test-{uniq}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// 清掉测试工作区及其记忆文件，避免在用户 AppData 里留下测试残留。
    fn cleanup(ws: &Path) {
        let p = path(ws);
        let _ = std::fs::remove_file(&p);
        if let Some(dir) = p.parent() {
            let _ = std::fs::remove_dir(dir);
        }
        let _ = std::fs::remove_dir_all(ws);
    }

    #[test]
    fn append_is_deduplicated_and_readable() {
        isolated("append", || {
            let ws = temp_ws("append");
            let first = append(&ws, "项目用 Rust + egui，不使用 WebView").unwrap();
            assert!(first.contains("已记住"));
            let again = append(&ws, "项目用 Rust + egui，不使用 WebView").unwrap();
            assert!(again.contains("已经存在"));
            let text = load(&ws);
            assert_eq!(text.lines().filter(|l| l.starts_with("- ")).count(), 1);
            cleanup(&ws);
        });
    }

    #[test]
    fn multi_line_entry_is_flattened() {
        isolated("flatten", || {
            let ws = temp_ws("flatten");
            append(&ws, "\n- 第一条约定\n  第二条约定\n").unwrap();
            let text = load(&ws);
            assert!(text.contains("第一条约定 第二条约定"));
            assert_eq!(text.lines().filter(|l| l.starts_with("- ")).count(), 1);
            cleanup(&ws);
        });
    }

    #[test]
    fn prompt_block_keeps_latest_entries() {
        isolated("block", || {
            let ws = temp_ws("block");
            for i in 0..8 {
                append(&ws, &format!("约定编号 {i}")).unwrap();
            }
            let block = prompt_block(&ws);
            assert!(block.contains("约定编号 7"));
            assert!(block.contains("项目记忆"));
            cleanup(&ws);
        });
    }

    #[test]
    fn replace_and_forget_are_unique_checked() {
        isolated("replace", || {
            let ws = temp_ws("replace");
            append(&ws, "构建命令是 cargo build").unwrap();
            assert!(replace(&ws, "cargo build", "构建命令是 cargo build --release").is_ok());
            assert!(load(&ws).contains("--release"));
            assert!(forget(&ws, "--release").is_ok());
            assert!(load(&ws).contains("暂无项目记忆"));
            cleanup(&ws);
        });
    }

    #[test]
    fn workspace_key_is_stable_and_distinct() {
        let a = workspace_key(Path::new("C:/work/alpha"));
        let b = workspace_key(Path::new("C:/work/alpha"));
        let c = workspace_key(Path::new("C:/work/beta"));
        assert_eq!(a, b);
        assert_ne!(a, c);
    }

    #[test]
    fn civil_date_matches_known_epoch() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(20_000), (2024, 10, 4));
    }
}
