//! 内置字体：界面与正文的字体全部随可执行文件打包，不再运行时扫描系统字体。
//!
//! 之前 `setup_fonts` 会在每台机器上依次找 微软雅黑 / 黑体 / 苹方 / 文泉驿：
//!   * 不同机器落到不同字体 → 字宽、行高、墨迹重心都不同，排版对不齐；
//!   * 拉丁字母来自 egui 默认的 Ubuntu-Light，中文又落到雅黑，两套字体混排；
//!   * 精简版系统 / 非中文系统缺少中文字体时直接出现方块。
//!
//! 现在四份开源字体的**常用字子集**（SIL OFL 1.1，许可证见 `assets/fonts/OFL-*.txt`）
//! 以 deflate 压缩形式编进程序，启动时一次性解压进内存：
//!   * Noto Sans SC Regular  —— 界面正文（中英文同一套字体）
//!   * Noto Sans SC Bold     —— 标题 / 强调（`theme::bold` → 族 `o1bold`）
//!   * Noto Serif SC Regular —— AI 正文 / Markdown（`theme::serif` → 族 `o1serif`）
//!   * JetBrains Mono        —— 等宽（代码、端点、路径；中文回退到 Noto Sans SC）
//!
//! 子集覆盖：GB2312 全部 6763 个汉字 + 本程序源码/文档里出现的所有字符
//! + 常用标点 / 符号 / 全角字符。
//!
//! **生僻字不在子集里**：`SysFallback` 会把一份系统字体排在每个族最后，
//! 只在找不到字形时参与回退，缺字不会变方块。
//!
//! emoji 仍用 egui 自带的 NotoEmoji / emoji-icon-font 作最后兜底（随 egui 编译）。

use eframe::egui::{FontData, FontDefinitions, FontFamily};
use std::io::Read;

/// 粗体族名，`theme::bold` 与绘制度量共用。
pub const FAMILY_BOLD: &str = "o1bold";
/// 衬线（正文）族名，`theme::serif` 与绘制度量共用。
pub const FAMILY_SERIF: &str = "o1serif";

/// 字体资源（deflate 压缩）与元信息。顺序即回退链的顺序。
pub struct PackedFont {
    /// 资源名（同时是 egui 里的 font_data key 后缀）
    name: &'static str,
    /// 压缩字节
    z: &'static [u8],
    /// 解压后应得的字节数（防损坏 / 诊断）
    raw_len: usize,
}

const SANS_REGULAR: PackedFont = PackedFont {
    name: "NotoSansSC-Regular.otf",
    z: include_bytes!("../assets/fonts/NotoSansSC-Regular.otf.z"),
    raw_len: 1_610_264,
};
const SANS_BOLD: PackedFont = PackedFont {
    name: "NotoSansSC-Bold.otf",
    z: include_bytes!("../assets/fonts/NotoSansSC-Bold.otf.z"),
    raw_len: 1_600_304,
};
const SERIF_REGULAR: PackedFont = PackedFont {
    name: "NotoSerifSC-Regular.otf",
    z: include_bytes!("../assets/fonts/NotoSerifSC-Regular.otf.z"),
    raw_len: 2_309_972,
};
const MONO_REGULAR: PackedFont = PackedFont {
    name: "JetBrainsMono-Regular.ttf",
    z: include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf.z"),
    raw_len: 270_224,
};

const PROPORTIONAL_CHAIN: &[&PackedFont] = &[&SANS_REGULAR];
const MONOSPACE_CHAIN: &[&PackedFont] = &[&MONO_REGULAR, &SANS_REGULAR];
const BOLD_CHAIN: &[&PackedFont] = &[&SANS_BOLD, &SANS_REGULAR];
const SERIF_CHAIN: &[&PackedFont] = &[&SERIF_REGULAR, &SANS_REGULAR];

/// 解压一份字体（纯内存，不落盘）。长度与 `raw_len` 不一致视为损坏，返回 None。
fn unpack(font: &PackedFont) -> Option<Vec<u8>> {
    use flate2::read::ZlibDecoder;
    let mut out = Vec::with_capacity(font.raw_len);
    ZlibDecoder::new(font.z).read_to_end(&mut out).ok()?;
    (out.len() == font.raw_len).then_some(out)
}

/// 启动时解压全部字体并「泄漏」为 `'static`：进程内只需要一份，
/// 泄漏是有意的（与之前系统字体 mmap 的 `Box::leak` 同理）。
fn unpacked_fonts() -> &'static [(&'static PackedFont, &'static [u8])] {
    use std::sync::OnceLock;
    static CACHE: OnceLock<Vec<(&'static PackedFont, &'static [u8])>> = OnceLock::new();
    CACHE
        .get_or_init(|| {
            [&SANS_REGULAR, &SANS_BOLD, &SERIF_REGULAR, &MONO_REGULAR]
                .into_iter()
                .filter_map(|f| {
                    let bytes = unpack(f)?;
                    let leaked: &'static [u8] = Box::leak(bytes.into_boxed_slice());
                    Some((f, leaked))
                })
                .collect()
        })
        .as_slice()
}

/// 取一份已解压字体的字节（给 `widgets` 的矢量度量用）。
pub fn bytes_of(font: &PackedFont) -> Option<&'static [u8]> {
    unpacked_fonts()
        .iter()
        .find(|(f, _)| f.name == font.name)
        .map(|(_, b)| *b)
}

/// 某个字体族在程序里的实际回退链（按顺序取第一个含该字形的字体）。
/// 返回 `None` 表示未知族，由调用方回落到位图量测。
pub fn fallback_chain(family: &FontFamily) -> Option<&'static [&'static PackedFont]> {
    match family {
        FontFamily::Proportional => Some(PROPORTIONAL_CHAIN),
        FontFamily::Monospace => Some(MONOSPACE_CHAIN),
        FontFamily::Name(name) if name.as_ref() == FAMILY_BOLD => Some(BOLD_CHAIN),
        FontFamily::Name(name) if name.as_ref() == FAMILY_SERIF => Some(SERIF_CHAIN),
        _ => None,
    }
}

/// 构造 egui 的字体表：内置子集族 + 系统字体只作「缺字回退」。
pub fn definitions() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    // 默认的 Ubuntu-Light / Hack 不再参与排版：拉丁字母统一用 Noto Sans SC /
    // JetBrains Mono，避免同一行里西文和中文来自两套度量不同的字体。
    fonts.font_data.remove("Ubuntu-Light");
    fonts.font_data.remove("Hack");

    let mut builtin = Vec::new();
    for (f, bytes) in unpacked_fonts() {
        let key = format!("o1-{}", f.name);
        fonts
            .font_data
            .insert(key.clone(), FontData::from_static(bytes));
        builtin.push((f.name, key));
    }
    let key_of = |name: &str| -> Option<String> {
        builtin
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, k)| k.clone())
    };

    // 系统字体只做缺字兜底：排在每个族最后。正常排版（GB2312 常用字 + 程序用字）
    // 永远命中内置子集，不会用到它们；只有生僻字 / 罕见字才回退过去。
    let sys = SysFallback::load();
    let sys_keys: Vec<String> = sys.keys.clone();
    for (key, data) in sys.data {
        fonts.font_data.insert(key, data);
    }
    let chain = |primary: String, rest: &[String]| -> Vec<String> {
        let mut v = vec![primary];
        v.extend(rest.iter().cloned());
        v.push("NotoEmoji-Regular".to_owned());
        v.push("emoji-icon-font".to_owned());
        v.extend(sys_keys.iter().cloned());
        v
    };
    let sans = key_of(SANS_REGULAR.name).expect("o1 sans 必须解压成功");
    let bold = key_of(SANS_BOLD.name).expect("o1 bold 必须解压成功");
    let serif = key_of(SERIF_REGULAR.name).expect("o1 serif 必须解压成功");
    let mono = key_of(MONO_REGULAR.name).expect("o1 mono 必须解压成功");
    fonts
        .families
        .insert(FontFamily::Proportional, chain(sans.clone(), &[]));
    fonts.families.insert(
        FontFamily::Monospace,
        chain(mono, std::slice::from_ref(&sans)),
    );
    fonts.families.insert(
        FontFamily::Name(FAMILY_BOLD.into()),
        chain(bold, std::slice::from_ref(&sans)),
    );
    fonts
        .families
        .insert(FontFamily::Name(FAMILY_SERIF.into()), chain(serif, &[sans]));
    fonts
}

/// 系统缺字兜底：按平台找一份系统字体（微软雅黑 / 苹方 / Noto CJK），
/// 用 `FontData::from_owned` 直接交给 egui；找不到就完全靠内置子集。
struct SysFallback {
    keys: Vec<String>,
    data: Vec<(String, FontData)>,
}

impl SysFallback {
    fn load() -> Self {
        let mut keys = Vec::new();
        let mut data = Vec::new();
        for (key, path) in sys_font_candidates() {
            if let Ok(bytes) = std::fs::read(&path) {
                if bytes.len() > 1024 {
                    keys.push(key.to_owned());
                    data.push((key.to_owned(), FontData::from_owned(bytes)));
                    break;
                }
            }
        }
        Self { keys, data }
    }
}

/// 系统字体候选（仅作缺字兜底）。
fn sys_font_candidates() -> Vec<(&'static str, String)> {
    let mut out = Vec::new();
    #[cfg(windows)]
    {
        let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".to_string());
        for (key, name) in [
            ("o1-sys-msyh", "msyh.ttc"),
            ("o1-sys-simsun", "simsun.ttc"),
            ("o1-sys-simhei", "simhei.ttf"),
        ] {
            out.push((key, format!("{}\\Fonts\\{}", windir, name)));
        }
    }
    #[cfg(target_os = "macos")]
    {
        for (key, path) in [
            ("o1-sys-pingfang", "/System/Library/Fonts/PingFang.ttc"),
            (
                "o1-sys-songti",
                "/System/Library/Fonts/Supplemental/Songti.ttc",
            ),
        ] {
            out.push((key, path.to_string()));
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        for (key, path) in [
            (
                "o1-sys-noto",
                "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
            ),
            (
                "o1-sys-wqy",
                "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
            ),
        ] {
            out.push((key, path.to_string()));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_fonts_unpack_to_declared_length() {
        // 压缩资源解压后长度 == raw_len，且能被解析器读成合法字体并覆盖参考字。
        let all = unpacked_fonts();
        assert_eq!(all.len(), 4, "四份内置字体都应解压成功");
        for (f, bytes) in all {
            assert_eq!(bytes.len(), f.raw_len, "{} 解压长度不符", f.name);
            let face = ttf_parser::Face::parse(bytes, 0).expect("内置字体应可解析");
            assert!(face.units_per_em() > 0, "{} units_per_em", f.name);
            for ch in "国H中文Aa0，。…".chars() {
                if f.name.starts_with("JetBrains") && !ch.is_ascii() {
                    continue; // 等宽字体只有拉丁，中文走回退
                }
                assert!(face.glyph_index(ch).is_some(), "{} 缺少字形 {ch:?}", f.name);
            }
        }
    }

    #[test]
    fn compressed_assets_stay_within_subset_budget() {
        // 子集 + 压缩后，四份资源合计应显著小于 5MB（防止误把原版字体塞回来）。
        let total: usize = [&SANS_REGULAR, &SANS_BOLD, &SERIF_REGULAR, &MONO_REGULAR]
            .iter()
            .map(|f| f.z.len())
            .sum();
        assert!(total < 4_700_000, "字体资源合计 {total} 字节，超出子集预算");
    }

    #[test]
    fn font_families_have_fixed_builtin_prefix() {
        let defs = definitions();
        for (family, first) in [
            (FontFamily::Proportional, "o1-NotoSansSC-Regular.otf"),
            (FontFamily::Monospace, "o1-JetBrainsMono-Regular.ttf"),
            (
                FontFamily::Name(FAMILY_BOLD.into()),
                "o1-NotoSansSC-Bold.otf",
            ),
            (
                FontFamily::Name(FAMILY_SERIF.into()),
                "o1-NotoSerifSC-Regular.otf",
            ),
        ] {
            let chain = defs.families.get(&family).expect("族必须有定义");
            assert_eq!(chain.first().map(String::as_str), Some(first));
            assert!(fallback_chain(&family).is_some());
        }
        assert!(!defs.font_data.contains_key("Ubuntu-Light"));
        assert!(!defs.font_data.contains_key("Hack"));
    }
}
