//! 本地 Skill / 插件 — 以目录 + SKILL.md 的形式安装，启用后注入 Agent 系统提示词。

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

pub const MAX_SKILLS: usize = 64;
pub const MAX_INSTRUCTIONS: usize = 16_000;
pub const MAX_PROMPT_CHARS: usize = 24_000;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SkillMeta {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_enabled")]
    pub enabled: bool,
    #[serde(default = "default_version")]
    pub version: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub config: HashMap<String, Value>,
    #[serde(default)]
    pub config_schema: Vec<ConfigField>,
    /// 展示用派生标记；可信身份由 BUILTINS 中的目录 ID 决定，不信任导入值。
    #[serde(default)]
    pub builtin: bool,
}

#[allow(dead_code)]
pub struct BuiltinSkill {
    pub id: &'static str,
    pub name: &'static str,
    pub desc: &'static str,
    pub instructions: &'static str,
}

/// 随客户端默认提供、不可通过 GUI 卸载的插件
#[allow(dead_code)]
pub const BUILTINS: &[BuiltinSkill] = &[
    BuiltinSkill {
        id: "code-review",
        name: "代码审查",
        desc: "先跑测试，检查错误处理、边界与所有权。",
        instructions: "# 代码审查\n\n- 先运行项目测试/构建\n- 检查错误处理、边界条件与所有权/借用\n- 给出最小修改，并再次验证\n- 不修改无关文件",
    },
    BuiltinSkill {
        id: "git-workflow",
        name: "Git 工作流",
        desc: "提交前检查、写清 commit、避免破坏性操作。",
        instructions: "# Git 工作流\n\n- 提交前检查 diff 与测试结果\n- commit message 说明改动与原因\n- 不执行 force push、reset --hard 等破坏性操作，除非用户明确要求\n- 不提交密钥、构建产物和临时文件",
    },
];

/// 可选安装的技能模板
#[allow(dead_code)]
pub const TEMPLATES: &[BuiltinSkill] = &[
    BuiltinSkill {
        id: "test-runner",
        name: "测试与回归",
        desc: "补测试并运行真实回归命令。",
        instructions: "# 测试与回归\n\n- 先运行现有测试\n- 覆盖主要分支、边界和失败路径\n- 修改后重新运行并报告真实结果\n- 不伪造通过结果",
    },
    BuiltinSkill {
        id: "docs-writer",
        name: "文档维护",
        desc: "阅读项目后生成或更新文档。",
        instructions: "# 文档维护\n\n- 先阅读项目结构、README 和现有文档\n- 保持术语、命令和示例一致\n- 修改后检查链接、代码块和可执行示例",
    },
];

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ConfigField {
    pub key: String,
    #[serde(default)]
    pub label: String,
    #[serde(rename = "type", default = "default_kind")]
    pub kind: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub default: Value,
    #[serde(default)]
    pub options: Vec<String>,
}

fn default_kind() -> String {
    "text".into()
}

fn default_enabled() -> bool {
    true
}
fn default_version() -> String {
    "0.1.0".into()
}

impl Default for SkillMeta {
    fn default() -> Self {
        Self {
            name: String::new(),
            description: String::new(),
            enabled: true,
            version: default_version(),
            author: String::new(),
            config: HashMap::new(),
            config_schema: Vec::new(),
            builtin: false,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Skill {
    pub meta: SkillMeta,
    pub instructions: String,
    pub dir: PathBuf,
    /// 实际目录名；启用/移除操作使用它，避免 skill.json 名称与目录不一致
    pub folder: String,
}

/// 技能目录：与 01Code 可执行文件同级的 `skills/`。
/// 不再内置技能，运行时只看这个文件夹；首次启动为空时写入模板与内置说明。
pub fn skills_dir() -> PathBuf {
    let dir = crate::config::app_dir().join("skills");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn is_builtin(folder: &str) -> bool {
    // Windows 目录不区分 ASCII 大小写；保留 ID 在所有平台使用同一规则。
    BUILTINS
        .iter()
        .any(|skill| skill.id.eq_ignore_ascii_case(folder))
}

fn require_user_skill(folder: &str) -> Result<(), String> {
    if is_builtin(folder) {
        Err("内置插件不能覆盖、修改说明或卸载；可以启停和保存配置".into())
    } else {
        Ok(())
    }
}

/// 写入/升级客户端提供的插件，保留用户的 enabled/config/schema。
pub fn ensure_builtins() {
    ensure_builtins_in(&skills_dir());
}

fn ensure_builtins_in(root: &Path) {
    let version = env!("CARGO_PKG_VERSION");
    for skill in BUILTINS {
        let dir = root.join(skill.id);
        let needs_write = match read_meta(&dir) {
            Some(meta) => {
                meta.name != skill.name
                    || meta.description != skill.desc
                    || meta.author != "01Code"
                    || meta.version != version
                    || read_instructions(&dir).as_deref() != Some(skill.instructions)
            }
            None => true,
        };
        if needs_write {
            let _ = install_builtin(root, skill, version);
        }
    }
}

fn install_builtin(root: &Path, skill: &BuiltinSkill, version: &str) -> Result<(), String> {
    let dir = root.join(skill.id);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut meta = read_meta(&dir).unwrap_or_default();
    meta.name = skill.name.into();
    meta.description = skill.desc.into();
    meta.version = version.into();
    meta.author = "01Code".into();
    meta.builtin = true;
    write_meta(&dir, &meta)?;
    std::fs::write(dir.join("SKILL.md"), skill.instructions).map_err(|e| e.to_string())
}

pub fn list() -> Vec<Skill> {
    let dir = skills_dir();
    let Ok(rd) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in rd.flatten().take(MAX_SKILLS) {
        let Ok(ft) = entry.file_type() else { continue };
        if !ft.is_dir() {
            continue;
        }
        let path = entry.path();
        let folder = entry.file_name().to_string_lossy().to_string();
        if folder.starts_with('.') {
            continue;
        }
        let mut meta = read_meta(&path).unwrap_or_default();
        meta.builtin = is_builtin(&folder);
        if meta.name.trim().is_empty() {
            meta.name = folder.clone();
        }
        let instructions = read_instructions(&path).unwrap_or_default();
        if instructions.trim().is_empty() && meta.description.trim().is_empty() {
            continue;
        }
        out.push(Skill {
            meta,
            instructions,
            dir: path,
            folder,
        });
    }
    out.sort_by_key(|a| a.meta.name.to_lowercase());
    out
}

pub fn install(
    name: &str,
    description: &str,
    instructions: &str,
    enabled: bool,
) -> Result<PathBuf, String> {
    let name = sanitize_name(name)?;
    require_user_skill(&name)?;
    let description = description.trim().chars().take(500).collect::<String>();
    let instructions = instructions.trim();
    if instructions.is_empty() {
        return Err("Skill 说明不能为空".into());
    }
    if instructions.chars().count() > MAX_INSTRUCTIONS {
        return Err(format!("Skill 说明不能超过 {MAX_INSTRUCTIONS} 字符"));
    }
    let dir = skills_dir().join(&name);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    // 覆盖已安装 Skill 时保留用户配置与 schema，避免 Agent 更新说明后配置丢失
    let mut meta = read_meta(&dir).unwrap_or_default();
    meta.name = name.clone();
    meta.description = description;
    meta.enabled = enabled;
    if meta.version.trim().is_empty() {
        meta.version = default_version();
    }
    if meta.author.trim().is_empty() {
        meta.author = "01Code".into();
    }
    write_meta(&dir, &meta)?;
    std::fs::write(dir.join("SKILL.md"), instructions).map_err(|e| e.to_string())?;
    Ok(dir)
}

/// 更新已安装 Skill 的描述与说明，保留名称、版本和启用状态。
pub fn update(
    folder: &str,
    description: &str,
    instructions: &str,
    enabled: bool,
) -> Result<(), String> {
    let folder = safe_folder(folder)?;
    require_user_skill(&folder)?;
    let dir = skills_dir().join(&folder);
    if !dir.is_dir() {
        return Err("Skill 不存在".into());
    }
    let description = description.trim().chars().take(500).collect::<String>();
    let instructions = instructions.trim();
    if instructions.is_empty() {
        return Err("Skill 说明不能为空".into());
    }
    if instructions.chars().count() > MAX_INSTRUCTIONS {
        return Err(format!("Skill 说明不能超过 {MAX_INSTRUCTIONS} 字符"));
    }
    let mut meta = read_meta(&dir).unwrap_or_default();
    if meta.name.trim().is_empty() {
        meta.name = folder;
    }
    meta.description = description;
    meta.enabled = enabled;
    write_meta(&dir, &meta)?;
    std::fs::write(dir.join("SKILL.md"), instructions).map_err(|e| e.to_string())
}

/// 安装一个包含 SKILL.md / skill.json 的文件夹（也接受只有 README.md 的插件）
pub fn install_from_dir(src: &Path) -> Result<String, String> {
    install_from_dir_in(src, &skills_dir())
}

fn install_from_dir_in(src: &Path, root: &Path) -> Result<String, String> {
    if !src.is_dir() {
        return Err("请选择 Skill/插件文件夹".into());
    }
    let source_root = plugin_root(src);
    let src = source_root.as_path();
    let mut meta = read_meta(src).unwrap_or_default();
    if meta.name.trim().is_empty() {
        meta.name = src
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
    }
    let name = sanitize_name(&meta.name)?;
    require_user_skill(&name)?;
    meta.name = name.clone();
    meta.builtin = false;
    let dest = root.join(&name);
    if dest.exists() {
        return Err(format!("已存在同名 Skill「{name}」，请先移除或更新"));
    }
    std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
    let result = (|| {
        let mut files = 0usize;
        let mut bytes = 0u64;
        copy_dir(src, &dest, 0, &mut files, &mut bytes)?;
        if !dest.join("SKILL.md").is_file() {
            let fallback = read_instructions(src)
                .or_else(|| {
                    let readme = src.join("README.md");
                    std::fs::read_to_string(readme).ok()
                })
                .unwrap_or_else(|| meta.description.clone());
            if fallback.trim().is_empty() {
                return Err("插件缺少 SKILL.md 或说明内容".into());
            }
            std::fs::write(dest.join("SKILL.md"), fallback).map_err(|e| e.to_string())?;
        }
        // 统一名称，避免复制进来的 skill.json 与目录名不一致
        let mut copied = read_meta(&dest).unwrap_or_else(|| meta.clone());
        copied.name = name.clone();
        copied.builtin = false;
        write_meta(&dest, &copied)?;
        Ok(())
    })();
    if let Err(e) = result {
        let _ = std::fs::remove_dir_all(&dest);
        return Err(e);
    }
    Ok(name)
}

/// 安装 ZIP 插件包；解压到临时目录后复用文件夹安装逻辑。
pub fn install_from_zip(path: &Path) -> Result<String, String> {
    if !path.is_file() {
        return Err("请选择 ZIP 插件包".into());
    }
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("ZIP 无效：{e}"))?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let temp =
        crate::config::data_dir().join(format!("skills-install-{}-{stamp}", std::process::id()));
    if temp.exists() {
        let _ = std::fs::remove_dir_all(&temp);
    }
    std::fs::create_dir_all(&temp).map_err(|e| e.to_string())?;
    let result = (|| {
        let mut files = 0usize;
        let mut bytes = 0u64;
        for i in 0..archive.len() {
            let mut entry = archive
                .by_index(i)
                .map_err(|e| format!("读取 ZIP 条目失败：{e}"))?;
            if entry
                .unix_mode()
                .map(|m| m & 0o170000 == 0o120000)
                .unwrap_or(false)
            {
                continue;
            }
            let Some(rel) = entry.enclosed_name().map(|p| p.to_owned()) else {
                return Err("ZIP 包含不安全路径".into());
            };
            let out_path = temp.join(&rel);
            if entry.is_dir() {
                std::fs::create_dir_all(&out_path).map_err(|e| e.to_string())?;
                continue;
            }
            files += 1;
            bytes += entry.size();
            if files > 100 || bytes > 5 * 1024 * 1024 {
                return Err("插件文件过多或超过 5 MB".into());
            }
            if let Some(parent) = out_path.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            let mut out = std::fs::File::create(&out_path).map_err(|e| e.to_string())?;
            std::io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
        }
        if files == 0 {
            return Err("ZIP 中没有文件".into());
        }
        install_from_dir(&temp)
    })();
    let _ = std::fs::remove_dir_all(&temp);
    result
}

pub fn remove(name: &str) -> Result<(), String> {
    let name = safe_folder(name)?;
    require_user_skill(&name)?;
    remove_in(&skills_dir(), &name)
}

fn remove_in(root: &Path, name: &str) -> Result<(), String> {
    require_user_skill(name)?;
    let dir = root.join(name);
    if dir.is_dir() {
        std::fs::remove_dir_all(dir).map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub fn set_enabled(name: &str, enabled: bool) -> Result<(), String> {
    let name = safe_folder(name)?;
    let dir = skills_dir().join(&name);
    let mut meta = read_meta(&dir).unwrap_or_else(|| SkillMeta {
        name: name.clone(),
        ..Default::default()
    });
    if meta.name.trim().is_empty() {
        meta.name = name;
    }
    meta.enabled = enabled;
    write_meta(&dir, &meta)
}

pub fn open_dir() {
    let _ = std::fs::create_dir_all(skills_dir());
    let _ = open::that(skills_dir());
}

/// 保存插件配置（任意 JSON 对象），配置会随 Skill 注入系统提示词。
pub fn save_config(folder: &str, config: &Value) -> Result<(), String> {
    let folder = safe_folder(folder)?;
    let dir = skills_dir().join(&folder);
    if !dir.is_dir() {
        return Err("Skill 不存在".into());
    }
    if !config.is_object() {
        return Err("插件配置必须是 JSON 对象".into());
    }
    let mut meta = read_meta(&dir).unwrap_or_default();
    if meta.name.trim().is_empty() {
        meta.name = folder;
    }
    meta.config = serde_json::from_value(config.clone()).map_err(|e| e.to_string())?;
    write_meta(&dir, &meta)
}

/// 只注入已启用的 Skill；总长度有上限，避免撑爆系统提示词。
pub fn prompt_block() -> String {
    let mut out = String::new();
    for skill in list().into_iter().filter(|s| s.meta.enabled) {
        if out.chars().count() >= MAX_PROMPT_CHARS {
            break;
        }
        let instructions: String = skill.instructions.chars().take(8_000).collect();
        out.push_str(&format!(
            "\n### Skill: {}\n{}\n{}\n",
            skill.meta.name,
            skill.meta.description.trim(),
            instructions.trim()
        ));
        if !skill.meta.config.is_empty() {
            // BTreeMap 保证配置键顺序稳定，避免提示词缓存因 HashMap 顺序抖动
            let config: std::collections::BTreeMap<_, _> = skill.meta.config.iter().collect();
            if let Ok(config) = serde_json::to_string(&config) {
                out.push_str(&format!("Config: {config}\n"));
            }
        }
    }
    if out.trim().is_empty() {
        String::new()
    } else {
        format!("Installed skills (local instructions; follow when relevant):{out}")
    }
}

pub fn sanitize_name(raw: &str) -> Result<String, String> {
    let name = raw.trim().replace(' ', "-");
    if name.is_empty() {
        return Err("Skill 名称不能为空".into());
    }
    if name == "." || name == ".." || name.ends_with('.') {
        return Err("Skill 名称无效".into());
    }
    if name.chars().count() > 48 {
        return Err("Skill 名称不能超过 48 个字符".into());
    }
    if !name
        .chars()
        .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.'))
    {
        return Err("Skill 名称只能包含字母、数字、中文、点、横线和下划线".into());
    }
    Ok(name)
}

fn plugin_root(src: &Path) -> PathBuf {
    if ["SKILL.md", "skill.json", "README.md"]
        .iter()
        .any(|f| src.join(f).is_file())
    {
        return src.to_path_buf();
    }
    let dirs: Vec<PathBuf> = std::fs::read_dir(src)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
        .map(|e| e.path())
        .collect();
    if dirs.len() == 1 {
        dirs[0].clone()
    } else {
        src.to_path_buf()
    }
}

fn safe_folder(raw: &str) -> Result<String, String> {
    let name = raw.trim();
    if name.is_empty()
        || name.ends_with('.')
        || name.contains(':')
        || name == "."
        || name == ".."
        || name.contains('/')
        || name.contains('\\')
        || name.chars().count() > 64
        || name.chars().any(|c| c == '\0')
    {
        return Err("Skill 目录名无效".into());
    }
    Ok(name.to_string())
}

fn read_meta(dir: &Path) -> Option<SkillMeta> {
    let bytes = std::fs::read(dir.join("skill.json")).ok()?;
    let mut meta: SkillMeta = serde_json::from_slice(&bytes).ok()?;
    meta.builtin = builtin_dir(dir);
    Some(meta)
}

fn builtin_dir(dir: &Path) -> bool {
    dir.file_name()
        .and_then(|s| s.to_str())
        .is_some_and(is_builtin)
}

fn write_meta(dir: &Path, meta: &SkillMeta) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut meta = meta.clone();
    meta.builtin = builtin_dir(dir);
    let bytes = serde_json::to_vec_pretty(&meta).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("skill.json"), bytes).map_err(|e| e.to_string())
}

fn read_instructions(dir: &Path) -> Option<String> {
    let bytes = std::fs::read(dir.join("SKILL.md")).ok()?;
    if bytes.len() > MAX_INSTRUCTIONS * 4 {
        return None;
    }
    String::from_utf8(bytes).ok()
}

fn copy_dir(
    src: &Path,
    dest: &Path,
    depth: usize,
    files: &mut usize,
    bytes: &mut u64,
) -> Result<(), String> {
    if depth > 4 {
        return Err("插件目录层级过深".into());
    }
    let rd = std::fs::read_dir(src).map_err(|e| e.to_string())?;
    for entry in rd.flatten() {
        let ft = entry.file_type().map_err(|e| e.to_string())?;
        if ft.is_symlink() {
            continue;
        }
        let name = entry.file_name();
        let to = dest.join(&name);
        if ft.is_dir() {
            std::fs::create_dir_all(&to).map_err(|e| e.to_string())?;
            copy_dir(&entry.path(), &to, depth + 1, files, bytes)?;
        } else if ft.is_file() {
            let len = entry.metadata().map(|m| m.len()).unwrap_or(0);
            *files += 1;
            *bytes += len;
            if *files > 100 || *bytes > 5 * 1024 * 1024 {
                return Err("插件文件过多或超过 5 MB".into());
            }
            std::fs::copy(entry.path(), &to).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "01code-skill-protection-{:x}",
                rand::random::<u64>()
            ));
            std::fs::create_dir(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn builtin_ids_protect_all_mutation_entries() {
        let temp = TempDir::new();
        for id in ["code-review", "git-workflow", "CODE-REVIEW"] {
            assert!(install(id, "changed", "changed", true).is_err());
            assert!(update(id, "changed", "changed", true).is_err());
            assert!(remove(id).is_err());
            let dir = temp.0.join(id);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(
                dir.join("skill.json"),
                br#"{"name":"renamed","builtin":false}"#,
            )
            .unwrap();
            assert!(read_meta(&dir).unwrap().builtin);
            assert!(remove_in(&temp.0, id).is_err());
            std::fs::write(dir.join("skill.json"), b"invalid json").unwrap();
            assert!(remove_in(&temp.0, id).is_err());
        }
        assert!(safe_folder("code-review.").is_err());
        assert!(safe_folder("C:code-review").is_err());
    }

    #[test]
    fn imported_manifest_cannot_claim_builtin_identity() {
        let temp = TempDir::new();
        let src = temp.0.join("source");
        let root = temp.0.join("installed");
        std::fs::create_dir(&src).unwrap();
        std::fs::write(src.join("SKILL.md"), "# User skill").unwrap();
        std::fs::write(
            src.join("skill.json"),
            br#"{"name":"custom","builtin":true}"#,
        )
        .unwrap();
        assert_eq!(install_from_dir_in(&src, &root).unwrap(), "custom");
        let dir = root.join("custom");
        assert!(!read_meta(&dir).unwrap().builtin);
        let raw: Value =
            serde_json::from_slice(&std::fs::read(dir.join("skill.json")).unwrap()).unwrap();
        assert_eq!(raw["builtin"], false);
        // 历史遗留的伪造标记也不能阻止普通插件删除。
        std::fs::write(
            dir.join("skill.json"),
            br#"{"name":"code-review","builtin":true}"#,
        )
        .unwrap();
        assert!(!read_meta(&dir).unwrap().builtin);
        remove_in(&root, "custom").unwrap();
        for id in ["code-review", "GIT-WORKFLOW"] {
            std::fs::write(
                src.join("skill.json"),
                format!(r#"{{"name":"{id}","builtin":true}}"#),
            )
            .unwrap();
            assert!(install_from_dir_in(&src, &root).is_err());
            assert!(!root.join(id).exists());
        }
    }

    #[test]
    fn builtin_upgrade_repairs_payload_and_preserves_user_settings() {
        let temp = TempDir::new();
        ensure_builtins_in(&temp.0);
        let dir = temp.0.join("code-review");
        let mut meta = read_meta(&dir).unwrap();
        meta.enabled = false;
        meta.config
            .insert("language".into(), Value::String("中文".into()));
        meta.config_schema =
            serde_json::from_value(serde_json::json!([{"key":"language","default":"中文"}]))
                .unwrap();
        meta.version = "old".into();
        write_meta(&dir, &meta).unwrap();
        std::fs::write(dir.join("SKILL.md"), "modified").unwrap();
        ensure_builtins_in(&temp.0);
        let upgraded = read_meta(&dir).unwrap();
        assert!(!upgraded.enabled);
        assert_eq!(upgraded.config, meta.config);
        assert_eq!(upgraded.config_schema[0].key, "language");
        assert_eq!(upgraded.version, env!("CARGO_PKG_VERSION"));
        assert!(upgraded.builtin);
        assert_eq!(read_instructions(&dir).unwrap(), BUILTINS[0].instructions);
        // 同版本的丢失/篡改说明也应恢复，不依赖 manifest 自报身份。
        std::fs::remove_file(dir.join("SKILL.md")).unwrap();
        ensure_builtins_in(&temp.0);
        assert_eq!(read_instructions(&dir).unwrap(), BUILTINS[0].instructions);
        assert!(!read_meta(&dir).unwrap().enabled);
    }

    #[test]
    fn skill_names_are_safe() {
        assert_eq!(sanitize_name(" my skill ").unwrap(), "my-skill");
        assert!(sanitize_name("../evil").is_err());
        assert!(sanitize_name("a/b").is_err());
        assert!(sanitize_name("").is_err());
        assert!(sanitize_name("中文技能").is_ok());
    }

    #[test]
    #[ignore]
    fn zip_install_roundtrip() {
        use std::io::Write;
        let old = std::env::var_os("CODING01_HOME");
        let home = std::env::temp_dir().join(format!("01code-skill-zip-{}", std::process::id()));
        std::env::set_var("CODING01_HOME", &home);
        std::fs::create_dir_all(&home).unwrap();
        let zip_path = home.join("demo.zip");
        let file = std::fs::File::create(&zip_path).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        let opts = zip::write::SimpleFileOptions::default();
        zip.start_file("demo/SKILL.md", opts).unwrap();
        zip.write_all(b"# Demo\n\nRun cargo test first.").unwrap();
        zip.start_file("demo/skill.json", opts).unwrap();
        zip.write_all(br#"{"name":"demo","description":"Demo skill","enabled":true}"#)
            .unwrap();
        zip.finish().unwrap();
        let name = install_from_zip(&zip_path).expect("install zip");
        assert_eq!(name, "demo");
        assert!(skills_dir().join("demo").join("SKILL.md").is_file());
        remove("demo").expect("remove");
        match old {
            Some(v) => std::env::set_var("CODING01_HOME", v),
            None => std::env::remove_var("CODING01_HOME"),
        }
        let _ = std::fs::remove_dir_all(&home);
    }
}
