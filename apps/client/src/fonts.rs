//! 内置字体：界面与正文的字体全部随可执行文件打包，不再运行时扫描系统字体。
//!
//! 之前 `setup_fonts` 会在每台机器上依次找 微软雅黑 / 黑体 / 苹方 / 文泉驿：
//!   * 不同机器落到不同字体 → 字宽、行高、墨迹重心都不同，排版对不齐；
//!   * 拉丁字母来自 egui 默认的 Ubuntu-Light，中文又落到雅黑，两套字体混排；
//!   * 精简版系统 / 非中文系统缺少中文字体时直接出现方块。
//!
//! 现在四份开源字体（SIL OFL 1.1，许可证见 `assets/fonts/OFL-*.txt`）通过
//! `include_bytes!` 编进程序：
//!   * Noto Sans SC Regular  —— 界面正文（中英文同一套字体，字重、基线统一）
//!   * Noto Sans SC Bold     —— 标题 / 强调（`theme::bold` → 族 `o1bold`）
//!   * Noto Serif SC Regular —— AI 正文 / Markdown（`theme::serif` → 族 `o1serif`）
//!   * JetBrains Mono        —— 等宽（代码、端点、路径；中文回退到 Noto Sans SC）
//!
//! emoji 仍用 egui 自带的 NotoEmoji / emoji-icon-font 作最后兜底（随 egui 编译，
//! 同样是固定文件，不读系统字体）。

use eframe::egui::{FontData, FontDefinitions, FontFamily};

/// 粗体族名，`theme::bold` 与绘制度量共用。
pub const FAMILY_BOLD: &str = "o1bold";
/// 衬线（正文）族名，`theme::serif` 与绘制度量共用。
pub const FAMILY_SERIF: &str = "o1serif";

pub const SANS_REGULAR: &[u8] = include_bytes!("../assets/fonts/NotoSansSC-Regular.otf");
pub const SANS_BOLD: &[u8] = include_bytes!("../assets/fonts/NotoSansSC-Bold.otf");
pub const SERIF_REGULAR: &[u8] = include_bytes!("../assets/fonts/NotoSerifSC-Regular.otf");
pub const MONO_REGULAR: &[u8] = include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf");

const PROPORTIONAL_CHAIN: &[&[u8]] = &[SANS_REGULAR];
const MONOSPACE_CHAIN: &[&[u8]] = &[MONO_REGULAR, SANS_REGULAR];
const BOLD_CHAIN: &[&[u8]] = &[SANS_BOLD, SANS_REGULAR];
const SERIF_CHAIN: &[&[u8]] = &[SERIF_REGULAR, SANS_REGULAR];

/// 某个字体族在程序里的实际回退链（按顺序取第一个含该字形的字体）。
/// 返回 `None` 表示未知族，由调用方回落到位图量测。
pub fn fallback_chain(family: &FontFamily) -> Option<&'static [&'static [u8]]> {
    match family {
        FontFamily::Proportional => Some(PROPORTIONAL_CHAIN),
        FontFamily::Monospace => Some(MONOSPACE_CHAIN),
        FontFamily::Name(name) if name.as_ref() == FAMILY_BOLD => Some(BOLD_CHAIN),
        FontFamily::Name(name) if name.as_ref() == FAMILY_SERIF => Some(SERIF_CHAIN),
        _ => None,
    }
}

/// 构造 egui 的字体表：只使用内置字体，族与其回退链一一对应。
pub fn definitions() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    // 默认的 Ubuntu-Light / Hack 不再参与排版：拉丁字母统一用 Noto Sans SC /
    // JetBrains Mono，避免同一行里西文和中文来自两套度量不同的字体。
    fonts.font_data.remove("Ubuntu-Light");
    fonts.font_data.remove("Hack");
    fonts
        .font_data
        .insert("o1-sans".to_owned(), FontData::from_static(SANS_REGULAR));
    fonts
        .font_data
        .insert("o1-bold".to_owned(), FontData::from_static(SANS_BOLD));
    fonts
        .font_data
        .insert("o1-serif".to_owned(), FontData::from_static(SERIF_REGULAR));
    fonts
        .font_data
        .insert("o1-mono".to_owned(), FontData::from_static(MONO_REGULAR));

    let chain = |primary: &str, rest: &[&str]| -> Vec<String> {
        let mut v = Vec::with_capacity(rest.len() + 3);
        v.push(primary.to_owned());
        v.extend(rest.iter().map(|s| (*s).to_owned()));
        // emoji 兜底（egui 内置位图字体，只有符号没有文字）
        v.push("NotoEmoji-Regular".to_owned());
        v.push("emoji-icon-font".to_owned());
        v
    };
    fonts
        .families
        .insert(FontFamily::Proportional, chain("o1-sans", &[]));
    fonts
        .families
        .insert(FontFamily::Monospace, chain("o1-mono", &["o1-sans"]));
    fonts.families.insert(
        FontFamily::Name(FAMILY_BOLD.into()),
        chain("o1-bold", &["o1-sans"]),
    );
    fonts.families.insert(
        FontFamily::Name(FAMILY_SERIF.into()),
        chain("o1-serif", &["o1-sans"]),
    );
    fonts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_fonts_are_valid_and_cover_reference_glyphs() {
        // 四份内置字体都能被同一解析器读出、且覆盖中文 / 拉丁 / 符号 / 等宽字符。
        for (name, bytes, chars) in [
            ("sans", SANS_REGULAR, "国H中文Aa0，。…"),
            ("bold", SANS_BOLD, "国H中文Aa0，。…"),
            ("serif", SERIF_REGULAR, "国H中文Aa0，。…"),
            ("mono", MONO_REGULAR, "H0{}[]()=>;/+-*_"),
        ] {
            let face = ttf_parser::Face::parse(bytes, 0).expect("内置字体应可解析");
            assert!(face.units_per_em() > 0, "{name}: units_per_em");
            for ch in chars.chars() {
                assert!(face.glyph_index(ch).is_some(), "{name}: 缺少字形 {ch:?}");
            }
        }
        // 等宽字体必须真的是等宽：三组宽度不同的数字字符 advance 相同。
        let mono = ttf_parser::Face::parse(MONO_REGULAR, 0).unwrap();
        let adv = |ch: char| {
            mono.glyph_index(ch)
                .and_then(|g| mono.glyph_hor_advance(g))
                .unwrap_or(0)
        };
        assert!(adv('0') > 0);
        assert_eq!(adv('0'), adv('8'));
        assert_eq!(adv('0'), adv('W'));
    }

    #[test]
    fn font_families_have_fixed_fallbacks() {
        // 每个族都有固定的回退链：换机器、换系统语言都不会改变实际字体。
        let defs = definitions();
        for (family, first) in [
            (FontFamily::Proportional, "o1-sans"),
            (FontFamily::Monospace, "o1-mono"),
            (FontFamily::Name(FAMILY_BOLD.into()), "o1-bold"),
            (FontFamily::Name(FAMILY_SERIF.into()), "o1-serif"),
        ] {
            let chain = defs.families.get(&family).expect("族必须有定义");
            assert_eq!(chain.first().map(String::as_str), Some(first));
            assert!(fallback_chain(&family).is_some());
        }
        // 默认的 Ubuntu-Light / Hack 不再参与任何族的排版
        assert!(!defs.font_data.contains_key("Ubuntu-Light"));
        assert!(!defs.font_data.contains_key("Hack"));
    }
}
