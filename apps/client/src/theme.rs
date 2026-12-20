//! 品牌设计 tokens(亮色基底)— 对应设计方案 §3.2 / §4.1
#![allow(dead_code)]

use eframe::egui::Color32;

/// 页面底色（主区白，页面兜底色给暖白，避免切换瞬间闪冷灰）
pub const BG_PAGE: Color32 = Color32::from_rgb(0xFB, 0xF9, 0xF6);
/// 侧栏 / 右栏面板：暖米色，与纯白主区形成柔和分区
pub const PANEL: Color32 = Color32::from_rgb(0xF7, 0xF4, 0xEE);
/// 白面板
pub const WHITE: Color32 = Color32::WHITE;
/// 描边（暖灰，贴合侧栏米色）
pub const BORDER: Color32 = Color32::from_rgb(0xE6, 0xE1, 0xD7);
/// 输入卡描边：比普通描边再深一档，白底上才立得住
pub const BORDER_CARD: Color32 = Color32::from_rgb(0xDF, 0xD9, 0xCD);

pub const TEXT: Color32 = Color32::from_rgb(0x1A, 0x18, 0x15);
pub const TEXT2: Color32 = Color32::from_rgb(0x3D, 0x39, 0x33);
pub const MUTED: Color32 = Color32::from_rgb(0x6B, 0x65, 0x5B);
pub const FAINT: Color32 = Color32::from_rgb(0xA3, 0x9D, 0x92);

/// 主题色 = 琥珀（与参考形态一致，选中的行、发送按钮、加号高亮共用）
pub const ACCENT: Color32 = Color32::from_rgb(0xB7, 0x7D, 0x1E);
pub const ACCENT_DEEP: Color32 = Color32::from_rgb(0x9A, 0x66, 0x12);
pub const ACCENT_SOFT: Color32 = Color32::from_rgb(0xF4, 0xE7, 0xC9);
pub const ACCENT_INK: Color32 = Color32::from_rgb(0x7A, 0x52, 0x0B);

/// 天蓝 = 信息 / 进行中（沿用原主色，仅作辅助）
pub const SKY: Color32 = Color32::from_rgb(0x31, 0x5F, 0xE9);
pub const SKY_DEEP: Color32 = Color32::from_rgb(0x24, 0x4C, 0xD0);
pub const SKY_CHIP_BG: Color32 = Color32::from_rgb(0xFF, 0xF6, 0xE3);
pub const SKY_CHIP_BR: Color32 = Color32::from_rgb(0xF0, 0xD8, 0xA6);
pub const SKY_CHIP_TX: Color32 = Color32::from_rgb(0x8A, 0x5C, 0x0A);
pub const SKY_BUBBLE_TX: Color32 = Color32::from_rgb(0x1E, 0x3A, 0x8A);

/// 金黄 = 限免 / 活动权益
pub const GOLD_CHIP_BG: Color32 = Color32::from_rgb(0xFF, 0xF7, 0xE0);
pub const GOLD_CHIP_BR: Color32 = Color32::from_rgb(0xF3, 0xD3, 0x8A);
pub const GOLD_CHIP_TX: Color32 = Color32::from_rgb(0x9A, 0x6A, 0x00);

/// 浅绿 = 强调 / 成功 / 产物
pub const GRN: Color32 = Color32::from_rgb(0x10, 0xB9, 0x81);
pub const GRN_CHIP_BG: Color32 = Color32::from_rgb(0xEC, 0xFD, 0xF5);
pub const GRN_CHIP_BR: Color32 = Color32::from_rgb(0xA7, 0xF3, 0xD0);
pub const GRN_CHIP_TX: Color32 = Color32::from_rgb(0x04, 0x78, 0x57);

/// 浅红 = 额度耗尽 / 不可用（与 GOLD / GRN chip 同一组 tokens）
pub const RED_CHIP_BG: Color32 = Color32::from_rgb(0xFE, 0xF2, 0xF2);
pub const RED_CHIP_BR: Color32 = Color32::from_rgb(0xF6, 0xCF, 0xCF);
pub const RED_CHIP_TX: Color32 = Color32::from_rgb(0xB9, 0x1C, 0x1C);

/// diff / 代码
pub const DEL_TX: Color32 = Color32::from_rgb(0xB9, 0x1C, 0x1C);
pub const DEL_BG: Color32 = Color32::from_rgb(0xFE, 0xF2, 0xF2);
pub const CODE_BG: Color32 = Color32::from_rgb(0xF4, 0xF1, 0xEB);

/// 交互表面(会话选中/悬停,暖灰对齐参考形态)
pub const HOVER: Color32 = Color32::from_rgb(0xF1, 0xED, 0xE4);
pub const SELECTED: Color32 = Color32::from_rgb(0xF2, 0xE4, 0xC4);

/// 用户输入卡（浅暖底，浮在白主区上）
pub const BUBBLE_BG: Color32 = Color32::from_rgb(0xFA, 0xF6, 0xEC);
/// 危险/受限操作提示文字（红棕，与暖色底协调）
pub const WARN_INK: Color32 = Color32::from_rgb(0xC0, 0x45, 0x2B);
/// 助手/步骤标签底色（几乎和中背景同色，靠文字压住）
pub const STEP_TX: Color32 = Color32::from_rgb(0x8C, 0x86, 0x7A);
/// 工具/运行行悬浮：整行底色微微加深（不画方块），文字同步压深一档
pub const ROW_HOVER: Color32 = Color32::from_rgb(0xF6, 0xF2, 0xEA);
/// 报错卡片（琥珀色系，与工具行同一折叠形态）
pub const WARN_BG: Color32 = Color32::from_rgb(0xFD, 0xF6, 0xE3);
pub const WARN_BG_HOT: Color32 = Color32::from_rgb(0xFA, 0xEE, 0xD1);
pub const WARN_BR: Color32 = Color32::from_rgb(0xEE, 0xD2, 0x9A);
pub const WARN_TX: Color32 = Color32::from_rgb(0x96, 0x62, 0x0E);
pub const STEP_TX_HOT: Color32 = Color32::from_rgb(0x6B, 0x64, 0x58);

/// 文本选中背景(系统的经典蓝,egui 会以 50% 叠在文字上)
pub const SELECTION_BG: Color32 = Color32::from_rgb(0x2B, 0x6A, 0xEE);
/// 输入框文本选中：同色系的经典蓝高亮
pub const TEXT_SELECTION_BG: Color32 = Color32::from_rgb(0x2B, 0x6A, 0xEE);

/// 对话正文字体（宋体/衬线，适合长文阅读）
pub fn serif(size: f32) -> eframe::egui::FontId {
    eframe::egui::FontId::new(size, eframe::egui::FontFamily::Name("o1serif".into()))
}

/// 粗体(无衬线)字体
pub fn bold(size: f32) -> eframe::egui::FontId {
    eframe::egui::FontId::new(size, eframe::egui::FontFamily::Name("o1bold".into()))
}
