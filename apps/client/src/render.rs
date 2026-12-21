//! 渲染后端选择：一套二进制同时覆盖「有显卡的普通电脑」与「无显卡的云电脑 / 远程桌面」。
//!
//! 背景：01Code 用 eframe 0.27 绘制界面，默认后端是 glow（OpenGL）。
//! Windows 的 OpenGL 依赖显卡驱动的实现；在没有独立/集成显卡的云电脑上，
//! 系统只剩 Microsoft Basic Render Driver（只支持 OpenGL 1.1），egui 需要的
//! GL 3.3 上下文创建失败——表现就是启动即黑窗或直接崩溃。
//!
//! wgpu 后端走 DX12，Windows 10/11 一定带 WARP 软件光栅器，即使没有任何显卡
//! 也能创建设备。有显卡时 wgpu 自动选硬件适配器，无显卡时自动落到 WARP，
//! 所以用 wgpu 作默认能一套包通吃两种场景，不需要运行时探测 GPU。
//!
//! 覆盖方式（按优先级）：
//!   1. 环境变量 `C01_RENDERER=glow|wgpu`（临时排查用，不改配置）
//!   2. 配置 `render.backend = "glow" | "wgpu"`（持久，手写 config.json）
//!   3. 默认 wgpu

use eframe::{HardwareAcceleration, Renderer};

/// 用户可选的渲染后端。`Auto` 表示「跟随默认」，当前默认即 wgpu。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    Auto,
    Glow,
    Wgpu,
}

fn parse(s: &str) -> Backend {
    match s.trim().to_ascii_lowercase().as_str() {
        "glow" | "gl" | "opengl" => Backend::Glow,
        "wgpu" | "software" | "soft" | "warp" => Backend::Wgpu,
        _ => Backend::Auto,
    }
}

/// 生效的后端：环境变量 > 配置 > 自动。
pub fn backend() -> Backend {
    if let Ok(v) = std::env::var("C01_RENDERER") {
        let b = parse(&v);
        if b != Backend::Auto {
            return b;
        }
    }
    let configured = parse(
        crate::config::read()["render"]["backend"]
            .as_str()
            .unwrap_or(""),
    );
    if configured != Backend::Auto {
        return configured;
    }
    // Windows 7 及更早没有 DX12，wgpu 必然起不来；直接落到 glow（OpenGL），
    // 免得用户看到「没有可用适配器」还得自己去设环境变量。
    if legacy_windows() {
        return Backend::Glow;
    }
    Backend::Auto
}

/// 是否是 Windows 8 之前的系统。
///
/// `bcryptprimitives.dll` 从 Windows 8 才有，用它做能力探测比读版本号更省事，
/// 也不会被兼容性清单（manifest）伪造的版本号骗到。非 Windows 恒为 false。
fn legacy_windows() -> bool {
    #[cfg(target_os = "windows")]
    {
        let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_string());
        !std::path::Path::new(&root)
            .join("System32")
            .join("bcryptprimitives.dll")
            .exists()
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

/// 传给 `eframe::NativeOptions.renderer` 的值。
///
/// `Auto` 与 `Wgpu` 都落到 wgpu：它在有显卡时用硬件、无显卡时用 WARP 软件
/// 适配器，是唯一能覆盖「无显卡云电脑」的后端。
pub fn renderer() -> Renderer {
    match backend() {
        Backend::Glow => Renderer::Glow,
        Backend::Wgpu | Backend::Auto => Renderer::Wgpu,
    }
}

/// 硬件加速策略。保持 `Preferred`：
/// wgpu 会在此基础上自行用硬件适配器，找不到时回退软件适配器；
/// glow 用户若真在无显卡机上，也会尽量让驱动给软件上下文。
pub fn hardware_acceleration() -> HardwareAcceleration {
    HardwareAcceleration::Preferred
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_backend_names() {
        assert_eq!(parse("glow"), Backend::Glow);
        assert_eq!(parse("OpenGL"), Backend::Glow);
        assert_eq!(parse("warp"), Backend::Wgpu);
        assert_eq!(parse("software"), Backend::Wgpu);
        assert_eq!(parse(""), Backend::Auto);
        assert_eq!(parse("nope"), Backend::Auto);
    }

    /// 老系统必须落到 glow：wgpu 在 Windows 7 上没有 DX12 适配器。
    #[test]
    fn legacy_windows_prefers_glow() {
        if legacy_windows() {
            assert_eq!(renderer(), Renderer::Glow);
        } else {
            // 现代 Windows / 非 Windows：默认仍是 wgpu
            assert_eq!(renderer(), Renderer::Wgpu);
        }
    }
}
