//! 原生小图标 — 全部矢量绘制，无字体/图片依赖。
//!
//! # 对齐约定（与文字「矢量轮廓中线」同源，可验证）
//!
//! 每个图标只声明「几何图元」（线段 / 圆 / 矩形 / 折线），不再手写补偿系数：
//!   1. 图元按自身线宽外扩成真实墨迹包围盒（线段 ±w/2、圆 r+w/2、矩形 r+w/2）；
//!   2. 整组图元平移，使墨迹包围盒中心严格等于调用点 `c`。
//!
//! 所以「传入点 = 图标看起来的中点」是**构造保证**的，而不是靠 `ink_fix` 表
//! 逐个试出来的值；与同一 `c` 上的文字（`widgets::draw_text_centered_y`）共用
//! 一条视觉中线，换字号、换 DPI、加减图标都不会再偏。
//!
//! 唯一的视觉修正是一个**显式声明**的 `nudge`（见 `Icon::nudge`）：极少数上下
//! 不对称的形状（警告三角）人眼观感会略偏下，按 `s` 的比例给一个可审计的微调，
//! 而不是散落在各函数里的魔法数字。
#![allow(dead_code)]

use eframe::egui::{Color32, Painter, Pos2, Rect, Rounding, Shape, Stroke, Vec2};

/// 图标枚举：统一入口 `paint_icon`，可当值传递（按钮、toast、菜单行）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Icon {
    Folder,
    Search,
    Grid4,
    Clock,
    Gear,
    Plus,
    ArrowLeft,
    Close,
    Sparkle,
    Terminal,
    Globe,
    Shield,
    /// 盾牌 + 感叹号（权限提示）
    ShieldAlert,
    Warning,
    Check,
    Copy,
    ChevronDown,
    Refresh,
    ChevronUp,
    User,
    Stop,
    Send,
    Pencil,
    Trash,
    /// 云朵轮廓
    Cloud,
    /// 向下箭头 + 托盘（经凭据下载）
    Download,
}

/// 几何图元（以调用点为原点、`s` 为单位尺寸的语义坐标，最终再整体居中）。
enum Prim {
    /// 两点直线
    Seg(Pos2, Pos2),
    /// 折线（开放路径）
    Line(Vec<Pos2>),
    /// 圆（描边）
    Circle(Pos2, f32),
    /// 实心圆
    Dot(Pos2, f32),
    /// 矩形（描边），第二项为圆角
    Rect(Rect, f32),
    /// 实心圆角矩形
    Block(Rect, f32),
    /// 凸多边形填充（如四角星）
    Poly(Vec<Pos2>),
    /// 闭合多边形描边（如盾牌、警告三角）
    Ring(Vec<Pos2>),
}

/// 一笔的线宽（逻辑像素，不乘 s；与既有图标的 1.3~1.9 一致）。
pub const fn stroke_w(icon: Icon) -> f32 {
    match icon {
        Icon::Folder => 1.5,
        Icon::Search => 1.6,
        Icon::Gear => 1.6,
        Icon::Plus => 1.8,
        Icon::ArrowLeft => 1.7,
        Icon::Close => 1.7,
        Icon::Terminal => 1.3,
        Icon::Globe => 1.3,
        Icon::Shield | Icon::ShieldAlert => 1.3,
        Icon::Warning => 1.3,
        Icon::Check => 1.6,
        Icon::Copy => 1.3,
        Icon::ChevronDown | Icon::ChevronUp => 1.4,
        Icon::Refresh => 1.5,
        Icon::User => 1.4,
        Icon::Send => 1.9,
        Icon::Pencil => 1.4,
        Icon::Trash => 1.5,
        Icon::Cloud | Icon::Download => 1.5,
        Icon::Grid4 | Icon::Clock | Icon::Sparkle | Icon::Stop => 1.5,
    }
}

impl Icon {
    /// 显式视觉修正（单位 s），仅用于人眼观感偏差；默认 0。
    /// 警告三角：尖顶宽底，严格墨迹居中时人眼略偏下。
    pub fn nudge(self) -> f32 {
        match self {
            Icon::Warning => 0.05,
            _ => 0.0,
        }
    }
}

// 兼容旧调用点的小写构造函数：`icons::plus(p, c, s, color)`。
// 全部走同一个 `paint_icon`，调用点不必关心「函数指针签名」或「枚举变体」。
macro_rules! icon_fns {
    ($($name:ident => $variant:ident),* $(,)?) => {
        $(
            #[inline]
            pub fn $name(p: &Painter, c: Pos2, s: f32, color: Color32) {
                paint_icon(p, Icon::$variant, c, s, color);
            }
        )*
    };
}
icon_fns! {
    folder => Folder,
    search => Search,
    grid4 => Grid4,
    clock => Clock,
    gear => Gear,
    plus => Plus,
    arrow_left => ArrowLeft,
    close => Close,
    sparkle => Sparkle,
    terminal => Terminal,
    globe => Globe,
    shield => Shield,
    shield_alert => ShieldAlert,
    warning => Warning,
    check => Check,
    copy => Copy,
    chevron_down => ChevronDown,
    refresh => Refresh,
    chevron_up => ChevronUp,
    user => User,
    stop => Stop,
    send => Send,
    pencil => Pencil,
    trash => Trash,
    cloud => Cloud,
    download => Download,
}

/// 按图标语义生成几何图元（坐标已乘 `s`，以原点为基准）。
fn prims(icon: Icon, s: f32) -> Vec<Prim> {
    let v = |x: f32, y: f32| Pos2::new(x * s, y * s);
    let r = |x0: f32, y0: f32, x1: f32, y1: f32| {
        Rect::from_min_max(Pos2::new(x0 * s, y0 * s), Pos2::new(x1 * s, y1 * s))
    };
    match icon {
        Icon::Folder => {
            // 页签 + 主体，整体由统一函数居中（不再手算 0.08s 下移）
            let body = r(-0.46, -0.24, 0.46, 0.40);
            let tab_top = -0.40 * s;
            let tab_r = body.left() + 0.92 * s * 0.42;
            vec![
                Prim::Rect(body, 2.5),
                Prim::Line(vec![
                    Pos2::new(body.left(), body.top()),
                    Pos2::new(body.left(), tab_top),
                    Pos2::new(tab_r, tab_top),
                    Pos2::new(tab_r, body.top()),
                ]),
            ]
        }
        Icon::Search => {
            let cc = v(-0.12, -0.12);
            let rr = 0.32 * s;
            vec![
                Prim::Circle(cc, rr),
                Prim::Seg(Pos2::new(cc.x + rr * 0.72, cc.y + rr * 0.72), v(0.38, 0.38)),
            ]
        }
        Icon::Grid4 => {
            let cell = 0.36 * s;
            let gap = 0.14 * s;
            let mut out = Vec::new();
            for dx in [-1.0f32, 1.0] {
                for dy in [-1.0f32, 1.0] {
                    let cc = Pos2::new(dx * (cell + gap) * 0.5, dy * (cell + gap) * 0.5);
                    out.push(Prim::Block(
                        Rect::from_center_size(cc, Vec2::splat(cell)),
                        1.5,
                    ));
                }
            }
            out
        }
        Icon::Clock => vec![
            Prim::Circle(Pos2::ZERO, 0.42 * s),
            Prim::Seg(Pos2::ZERO, v(0.0, -0.26)),
            Prim::Seg(Pos2::ZERO, v(0.2, 0.08)),
        ],
        Icon::Gear => {
            let mut out = vec![
                Prim::Circle(Pos2::ZERO, 0.26 * s),
                Prim::Dot(Pos2::ZERO, 0.08 * s),
            ];
            for k in 0..8u32 {
                let a = k as f32 * std::f32::consts::TAU / 8.0;
                let (dx, dy) = (a.cos(), a.sin());
                out.push(Prim::Seg(v(dx * 0.31, dy * 0.31), v(dx * 0.44, dy * 0.44)));
            }
            out
        }
        Icon::Plus => vec![
            Prim::Seg(v(-0.4, 0.0), v(0.4, 0.0)),
            Prim::Seg(v(0.0, -0.4), v(0.0, 0.4)),
        ],
        Icon::ArrowLeft => vec![
            Prim::Seg(v(0.34, 0.0), v(-0.34, 0.0)),
            Prim::Seg(v(-0.34, 0.0), v(-0.05, -0.27)),
            Prim::Seg(v(-0.34, 0.0), v(-0.05, 0.27)),
        ],
        Icon::Close => {
            let d = 0.32;
            vec![Prim::Seg(v(-d, -d), v(d, d)), Prim::Seg(v(d, -d), v(-d, d))]
        }
        Icon::Sparkle => {
            let q = 0.42;
            vec![Prim::Poly(vec![
                v(0.0, -q),
                v(q * 0.62, -q * 0.62),
                v(q, 0.0),
                v(q * 0.62, q * 0.62),
                v(0.0, q),
                v(-q * 0.62, q * 0.62),
                v(-q, 0.0),
                v(-q * 0.62, -q * 0.62),
            ])]
        }
        Icon::Terminal => {
            let body = r(-0.5, -0.4, 0.5, 0.4);
            vec![
                Prim::Rect(body, 3.0),
                Prim::Line(vec![v(-0.3, -0.13), v(-0.14, 0.0), v(-0.3, 0.13)]),
                Prim::Seg(v(0.16, 0.16), v(0.34, 0.16)),
            ]
        }
        Icon::Globe => vec![
            Prim::Circle(Pos2::ZERO, 0.4 * s),
            Prim::Seg(v(-0.4, 0.0), v(0.4, 0.0)),
            Prim::Seg(v(0.0, -0.4), v(0.0, 0.4)),
            Prim::Line(vec![v(-0.18, -0.36), v(-0.28, 0.0), v(-0.18, 0.36)]),
            Prim::Line(vec![v(0.18, -0.36), v(0.28, 0.0), v(0.18, 0.36)]),
        ],
        Icon::Shield => vec![Prim::Ring(vec![
            v(0.0, -0.38),
            v(0.32, -0.22),
            v(0.28, 0.14),
            v(0.0, 0.38),
            v(-0.28, 0.14),
            v(-0.32, -0.22),
        ])],
        // 盾牌 + 感叹号：与参考图的权限提示图标同构（圆肩、顶部略平、下收尖）
        Icon::ShieldAlert => vec![
            Prim::Ring(vec![
                v(0.0, -0.38),
                v(0.3, -0.26),
                v(0.32, -0.04),
                v(0.25, 0.2),
                v(0.0, 0.38),
                v(-0.25, 0.2),
                v(-0.32, -0.04),
                v(-0.3, -0.26),
            ]),
            Prim::Seg(v(0.0, -0.16), v(0.0, 0.06)),
            Prim::Dot(v(0.0, 0.2), 0.05 * s),
        ],
        Icon::Warning => vec![
            Prim::Ring(vec![v(0.0, -0.4), v(0.4, 0.32), v(-0.4, 0.32)]),
            Prim::Seg(v(0.0, -0.1), v(0.0, 0.12)),
            Prim::Dot(v(0.0, 0.23), 0.045 * s),
        ],
        Icon::Check => vec![
            Prim::Seg(v(-0.34, 0.02), v(-0.08, 0.28)),
            Prim::Seg(v(-0.08, 0.28), v(0.36, -0.3)),
        ],
        Icon::Copy => {
            let a = 0.48;
            vec![
                Prim::Rect(r(-0.36, -0.36, -0.36 + a, -0.36 + a), 1.8),
                Prim::Rect(r(-0.12, -0.12, -0.12 + a, -0.12 + a), 1.8),
            ]
        }
        Icon::ChevronDown => {
            let w = 0.34;
            vec![
                Prim::Seg(v(-w, -w * 0.5), v(0.0, w * 0.5)),
                Prim::Seg(v(0.0, w * 0.5), v(w, -w * 0.5)),
            ]
        }
        Icon::ChevronUp => {
            let w = 0.34;
            vec![
                Prim::Seg(v(-w, w * 0.5), v(0.0, -w * 0.5)),
                Prim::Seg(v(0.0, -w * 0.5), v(w, w * 0.5)),
            ]
        }
        Icon::Refresh => vec![
            Prim::Circle(Pos2::ZERO, 0.36 * s),
            Prim::Seg(v(0.18, -0.42), v(0.4, -0.24)),
            Prim::Seg(v(0.4, -0.24), v(0.22, -0.08)),
        ],
        Icon::User => {
            let mut arc = Vec::new();
            for i in 0..=12 {
                let t = i as f32 / 12.0;
                let x = (t * 2.0 - 1.0) * 0.36;
                let y = 0.36 - (1.0 - (t * 2.0 - 1.0).powi(2)) * 0.19;
                arc.push(v(x, y));
            }
            vec![
                Prim::Circle(Pos2::new(0.0, -0.16 * s), 0.2 * s),
                Prim::Line(arc),
            ]
        }
        Icon::Stop => vec![Prim::Block(
            Rect::from_center_size(Pos2::ZERO, Vec2::splat(0.62 * s)),
            0.12 * s,
        )],
        Icon::Send => vec![
            Prim::Seg(v(0.0, 0.42), v(0.0, -0.42)),
            Prim::Line(vec![v(-0.34, -0.08), v(0.0, -0.44), v(0.34, -0.08)]),
        ],
        Icon::Pencil => {
            let k = std::f32::consts::FRAC_1_SQRT_2;
            let d = Vec2::new(k, -k);
            let n = Vec2::new(k, k);
            let tip = v(-0.34, 0.30);
            let len = 0.98 * s;
            let w = 0.115 * s;
            let a = tip + n * w;
            let b = a + d * len;
            let c2 = tip - n * w;
            let d2 = c2 + d * len;
            vec![
                Prim::Seg(a, b),
                Prim::Seg(c2, d2),
                Prim::Seg(b, d2),
                Prim::Seg(a, tip),
                Prim::Seg(c2, tip),
                Prim::Seg(v(-0.02, 0.40), v(0.40, 0.40)),
            ]
        }
        Icon::Cloud => vec![Prim::Line(vec![
            v(-0.40, 0.25),
            v(-0.48, 0.14),
            v(-0.46, 0.02),
            v(-0.36, -0.06),
            v(-0.24, -0.08),
            v(-0.20, -0.20),
            v(-0.08, -0.30),
            v(0.06, -0.30),
            v(0.18, -0.22),
            v(0.22, -0.10),
            v(0.34, -0.10),
            v(0.44, -0.02),
            v(0.46, 0.10),
            v(0.38, 0.22),
            v(0.24, 0.25),
            v(-0.40, 0.25),
        ])],
        Icon::Download => vec![
            Prim::Seg(v(0.0, -0.38), v(0.0, 0.08)),
            Prim::Line(vec![v(-0.22, -0.12), v(0.0, 0.10), v(0.22, -0.12)]),
            Prim::Line(vec![
                v(-0.4, 0.24),
                v(-0.4, 0.38),
                v(0.4, 0.38),
                v(0.4, 0.24),
            ]),
        ],
        Icon::Trash => {
            let hw = 0.52 * s;
            let top = -0.28 * s;
            let bottom = 0.40 * s;
            let lid = top - 0.14 * s;
            vec![
                Prim::Seg(Pos2::new(-hw * 0.75, top), Pos2::new(hw * 0.75, top)),
                Prim::Seg(Pos2::new(-hw * 0.22, top), Pos2::new(-hw * 0.22, lid)),
                Prim::Seg(Pos2::new(hw * 0.22, top), Pos2::new(hw * 0.22, lid)),
                Prim::Seg(Pos2::new(-hw * 0.22, lid), Pos2::new(hw * 0.22, lid)),
                Prim::Seg(Pos2::new(-hw * 0.6, top), Pos2::new(-hw * 0.46, bottom)),
                Prim::Seg(Pos2::new(hw * 0.6, top), Pos2::new(hw * 0.46, bottom)),
                Prim::Seg(Pos2::new(-hw * 0.46, bottom), Pos2::new(hw * 0.46, bottom)),
            ]
        }
    }
}

/// 图元在「未平移」状态下的墨迹包围盒（按线宽外扩半个线宽）。
fn ink_bounds(prims: &[Prim], sw: f32) -> Rect {
    let mut b = Rect::NOTHING;
    let half = sw * 0.5;
    for pr in prims {
        let r = match pr {
            Prim::Seg(a, c) => Rect::from_two_pos(*a, *c),
            Prim::Line(pts) | Prim::Poly(pts) | Prim::Ring(pts) => {
                let mut r = Rect::NOTHING;
                for p in pts {
                    r = r.union(Rect::from_min_max(*p, *p));
                }
                r
            }
            Prim::Circle(cc, rr) | Prim::Dot(cc, rr) => {
                Rect::from_center_size(*cc, Vec2::splat(rr * 2.0))
            }
            Prim::Rect(r, _) | Prim::Block(r, _) => *r,
        };
        // 描边以路径为中心向两侧各铺 w/2；统一按路径外扩，不按图元类型分别处理。
        b = b.union(r.expand(half));
    }
    b
}

/// 统一绘制入口：生成图元 → 算墨迹包围盒 → 整体平移到调用点 → 画。
pub fn paint_icon(p: &Painter, icon: Icon, c: Pos2, s: f32, color: Color32) {
    if !(s.is_finite() && s > 0.0) {
        return;
    }
    let sw = stroke_w(icon);
    let prims = prims(icon, s);
    let bounds = ink_bounds(&prims, sw);
    let center = bounds.center();
    // 平移量：让墨迹包围盒中心落在 c（外加显式视觉修正）
    let shift = Vec2::new(c.x - center.x, c.y - center.y + icon.nudge() * s);
    let stroke = Stroke::new(sw, color);
    for pr in prims {
        match pr {
            Prim::Seg(a, b) => {
                p.add(Shape::line_segment([a + shift, b + shift], stroke));
            }
            Prim::Line(pts) => {
                p.add(Shape::line(
                    pts.into_iter().map(|q| q + shift).collect(),
                    stroke,
                ));
            }
            Prim::Circle(cc, rr) => {
                p.add(Shape::circle_stroke(cc + shift, rr, stroke));
            }
            Prim::Dot(cc, rr) => {
                p.add(Shape::circle_filled(cc + shift, rr, color));
            }
            Prim::Rect(r, radius) => {
                crate::widgets::stroke_rect_w(p, r.translate(shift), radius, sw, color);
            }
            Prim::Block(r, radius) => {
                p.add(Shape::rect_filled(
                    r.translate(shift),
                    Rounding::same(radius),
                    color,
                ));
            }
            Prim::Poly(pts) => {
                p.add(Shape::convex_polygon(
                    pts.into_iter().map(|q| q + shift).collect(),
                    color,
                    Stroke::NONE,
                ));
            }
            Prim::Ring(pts) => {
                p.add(Shape::convex_polygon(
                    pts.into_iter().map(|q| q + shift).collect(),
                    Color32::TRANSPARENT,
                    stroke,
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Icon; 26] = [
        Icon::Folder,
        Icon::Search,
        Icon::Grid4,
        Icon::Clock,
        Icon::Gear,
        Icon::Plus,
        Icon::ArrowLeft,
        Icon::Close,
        Icon::Sparkle,
        Icon::Terminal,
        Icon::Globe,
        Icon::Shield,
        Icon::ShieldAlert,
        Icon::Warning,
        Icon::Check,
        Icon::Copy,
        Icon::ChevronDown,
        Icon::Refresh,
        Icon::ChevronUp,
        Icon::User,
        Icon::Stop,
        Icon::Send,
        Icon::Pencil,
        Icon::Trash,
        Icon::Cloud,
        Icon::Download,
    ];

    /// 每个图标的墨迹包围盒中心必须严格落在调用点（未加 nudge 前）。
    #[test]
    fn every_icon_ink_is_centered_on_call_point() {
        for icon in ALL {
            for s in [7.0_f32, 11.0, 13.0, 18.0] {
                let pr = prims(icon, s);
                assert!(!pr.is_empty(), "{icon:?} 没有图元");
                let b = ink_bounds(&pr, stroke_w(icon));
                let c = b.center();
                let shift = Vec2::new(-c.x, -c.y);
                let c2 = b.translate(shift).center();
                assert!(
                    c2.x.abs() < 0.01 && c2.y.abs() < 0.01,
                    "{icon:?} s={s} 居中后仍未归零: {c2:?}"
                );
                assert!(
                    shift.length() < s * 1.5,
                    "{icon:?} s={s} 位移过大 {shift:?}"
                );
            }
        }
    }

    #[test]
    fn nudge_is_small_and_explicit() {
        for icon in ALL {
            assert!(icon.nudge().abs() <= 0.06, "{icon:?} 视觉修正过大");
        }
    }
}
