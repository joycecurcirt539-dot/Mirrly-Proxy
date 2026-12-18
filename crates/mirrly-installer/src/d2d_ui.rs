//! Hardware-antialiased Direct2D + DirectWrite MirrlyUI canvas for MirrlyProxy-Setup.

use std::ptr;

use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED,
    D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN, D2D1_GRADIENT_STOP,
    D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_CAP_STYLE_ROUND,
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE, D2D1_EXTEND_MODE_CLAMP,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_FEATURE_LEVEL_DEFAULT, D2D1_GAMMA_2_2,
    D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_LINE_JOIN_ROUND,
    D2D1_QUADRATIC_BEZIER_SEGMENT, D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT,
    D2D1_RENDER_TARGET_USAGE_NONE, D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES,
    D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, ID2D1Brush, ID2D1DCRenderTarget, ID2D1Factory,
    ID2D1SolidColorBrush, ID2D1StrokeStyle,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL,
    DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING,
    DWRITE_TEXT_METRICS, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER, IDWriteFactory,
    IDWriteTextFormat, IDWriteTextLayout,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::HDC;
use windows::core::{BOOL, HSTRING, PCWSTR};
use windows_numerics::Vector2;

pub const ARGB_ACCENT: u32 = 0xFF00F5D4;
pub const ARGB_ACCENT_2: u32 = 0xFF00FF87;
pub const ARGB_TEXT: u32 = 0xFFF4F6FA;
pub const ARGB_MUTED: u32 = 0xFF98A1B3;
pub const ARGB_DANGER: u32 = 0xFFFF5C6C;
pub const ARGB_BORDER: u32 = 0x22FFFFFF;
pub const ARGB_DIVIDER: u32 = 0x12FFFFFF;
pub const ARGB_CARD: u32 = 0x18000000;
pub const ARGB_FIELD: u32 = 0x2A07090E;

#[derive(Clone, Copy)]
pub struct RectF {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

pub fn rect_i(x: i32, y: i32, w: i32, h: i32) -> (windows_sys::Win32::Foundation::RECT, RectF) {
    (
        windows_sys::Win32::Foundation::RECT {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        },
        RectF {
            x: x as f32,
            y: y as f32,
            w: w as f32,
            h: h as f32,
        },
    )
}

pub struct D2dCanvas {
    factory: ID2D1Factory,
    dwrite: IDWriteFactory,
    rt: ID2D1DCRenderTarget,
    round_stroke: ID2D1StrokeStyle,
    font_family: HSTRING,
    w: f32,
    h: f32,
}

fn color_f(argb: u32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: ((argb >> 16) & 0xFF) as f32 / 255.0,
        g: ((argb >> 8) & 0xFF) as f32 / 255.0,
        b: (argb & 0xFF) as f32 / 255.0,
        a: ((argb >> 24) & 0xFF) as f32 / 255.0,
    }
}

fn d2_rect(x: f32, y: f32, w: f32, h: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}

fn pt(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}

fn vec2(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}

impl D2dCanvas {
    pub fn from_hdc(hdc: windows_sys::Win32::Graphics::Gdi::HDC, w: f32, h: f32) -> Option<Self> {
        unsafe {
            let factory: ID2D1Factory =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).ok()?;
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;

            let rt_props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
            };
            let rt = factory.CreateDCRenderTarget(&rt_props).ok()?;
            let sub_rect = RECT {
                left: 0,
                top: 0,
                right: w.round().max(1.0) as i32,
                bottom: h.round().max(1.0) as i32,
            };
            let win_hdc = HDC(hdc as _);
            rt.BindDC(win_hdc, &sub_rect).ok()?;

            let stroke_props = D2D1_STROKE_STYLE_PROPERTIES {
                startCap: D2D1_CAP_STYLE_ROUND,
                endCap: D2D1_CAP_STYLE_ROUND,
                dashCap: D2D1_CAP_STYLE_ROUND,
                lineJoin: D2D1_LINE_JOIN_ROUND,
                miterLimit: 4.0,
                ..Default::default()
            };
            let round_stroke = factory.CreateStrokeStyle(&stroke_props, None).ok()?;

            let mut use_var = false;
            let mut coll = None;
            if dwrite.GetSystemFontCollection(&mut coll, false).is_ok() {
                if let Some(c) = coll {
                    let var_name = HSTRING::from("Segoe UI Variable Text");
                    let mut idx = 0_u32;
                    let mut exists = BOOL(0);
                    if c.FindFamilyName(PCWSTR(var_name.as_ptr()), &mut idx, &mut exists).is_ok() {
                        use_var = exists.as_bool();
                    }
                }
            }
            let font_family = if use_var {
                HSTRING::from("Segoe UI Variable Text")
            } else {
                HSTRING::from("Segoe UI")
            };

            rt.BeginDraw();
            rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            rt.Clear(Some(&color_f(0xFF000000)));

            let canvas = Self {
                factory,
                dwrite,
                rt,
                round_stroke,
                font_family,
                w,
                h,
            };
            canvas.draw_ambient_glows();
            Some(canvas)
        }
    }

    fn brush(&self, argb: u32) -> Option<ID2D1SolidColorBrush> {
        unsafe { self.rt.CreateSolidColorBrush(&color_f(argb), None).ok() }
    }

    fn draw_ambient_glows(&self) {
        self.draw_radial_orb(58.0, 52.0, 215.0, 0x2200F5D4, 0x0B00F5D4);
        self.draw_radial_orb(self.w - 60.0, self.h - 46.0, 225.0, 0x1600FF87, 0x0600FF87);
        self.draw_radial_orb(self.w * 0.56, self.h * 0.45, 190.0, 0x0A00BBF9, 0x0300BBF9);

        // Crisp subtle 1px outer frame separating black window from dark desktop
        self.draw_round_box(0.5, 0.5, self.w - 1.0, self.h - 1.0, 13.0, None, Some((0x20FFFFFF, 1.0)));
    }

    fn draw_radial_orb(&self, cx: f32, cy: f32, radius: f32, center_argb: u32, mid_argb: u32) {
        unsafe {
            let stops = [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: color_f(center_argb),
                },
                D2D1_GRADIENT_STOP {
                    position: 0.45,
                    color: color_f(mid_argb),
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: color_f(0x00000000),
                },
            ];
            let Ok(stop_coll) =
                self.rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
            else {
                return;
            };
            let props = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                center: pt(cx, cy),
                gradientOriginOffset: pt(0.0, 0.0),
                radiusX: radius,
                radiusY: radius,
            };
            if let Ok(rb) = self.rt.CreateRadialGradientBrush(&props, None, &stop_coll) {
                let ell = D2D1_ELLIPSE {
                    point: pt(cx, cy),
                    radiusX: radius,
                    radiusY: radius,
                };
                self.rt.FillEllipse(&ell, &rb);
            }
        }
    }

    pub fn draw_round_box(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        fill_argb: Option<u32>,
        stroke: Option<(u32, f32)>,
    ) {
        let rr = D2D1_ROUNDED_RECT {
            rect: d2_rect(x, y, w, h),
            radiusX: radius,
            radiusY: radius,
        };
        unsafe {
            if let Some(col) = fill_argb {
                if let Some(br) = self.brush(col) {
                    self.rt.FillRoundedRectangle(&rr, &br);
                }
            }
            if let Some((col, width)) = stroke {
                if let Some(br) = self.brush(col) {
                    self.rt.DrawRoundedRectangle(&rr, &br, width, Some(&self.round_stroke));
                }
            }
        }
    }

    pub fn draw_line(&self, x1: f32, y1: f32, x2: f32, y2: f32, argb: u32, width: f32) {
        unsafe {
            if let Some(br) = self.brush(argb) {
                self.rt.DrawLine(vec2(x1, y1), vec2(x2, y2), &br, width, Some(&self.round_stroke));
            }
        }
    }

    pub fn measure_text_width(&self, text: &str, px_size: f32, bold: bool) -> f32 {
        let Some(fmt) = self.make_text_format(px_size, bold, 0) else {
            return text.chars().count() as f32 * px_size * 0.54;
        };
        let utf16: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            let Ok(layout): windows::core::Result<IDWriteTextLayout> =
                self.dwrite.CreateTextLayout(&utf16, &fmt, 1200.0, 120.0)
            else {
                return text.chars().count() as f32 * px_size * 0.54;
            };
            let mut m = DWRITE_TEXT_METRICS::default();
            if layout.GetMetrics(&mut m).is_ok() {
                m.width
            } else {
                text.chars().count() as f32 * px_size * 0.54
            }
        }
    }

    fn make_text_format(&self, px_size: f32, bold: bool, align: i32) -> Option<IDWriteTextFormat> {
        let locale = HSTRING::from("ru-RU");
        let weight = if bold {
            DWRITE_FONT_WEIGHT_SEMI_BOLD
        } else {
            DWRITE_FONT_WEIGHT_NORMAL
        };
        unsafe {
            let fmt = self
                .dwrite
                .CreateTextFormat(
                    PCWSTR(self.font_family.as_ptr()),
                    None,
                    weight,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    px_size,
                    PCWSTR(locale.as_ptr()),
                )
                .ok()?;
            let _ = fmt.SetTextAlignment(match align {
                1 => DWRITE_TEXT_ALIGNMENT_CENTER,
                2 => DWRITE_TEXT_ALIGNMENT_TRAILING,
                _ => DWRITE_TEXT_ALIGNMENT_LEADING,
            });
            let _ = fmt.SetParagraphAlignment(if align == 1 {
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER
            } else {
                DWRITE_PARAGRAPH_ALIGNMENT_NEAR
            });
            Some(fmt)
        }
    }

    pub fn draw_text(
        &self,
        text: &str,
        rc: RectF,
        px_size: f32,
        bold: bool,
        argb: u32,
        align: i32,
        ellipsis: bool,
    ) {
        let Some(fmt) = self.make_text_format(px_size, bold, align) else {
            return;
        };
        let Some(br) = self.brush(argb) else {
            return;
        };
        let utf16: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            let Ok(layout) = self.dwrite.CreateTextLayout(&utf16, &fmt, rc.w.max(1.0), rc.h.max(1.0)) else {
                return;
            };
            if ellipsis {
                if let Ok(sign) = self.dwrite.CreateEllipsisTrimmingSign(&fmt) {
                    let trim = DWRITE_TRIMMING {
                        granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                        delimiter: 0,
                        delimiterCount: 0,
                    };
                    let _ = layout.SetTrimming(&trim, Some(&sign));
                }
            }
            if align != 1 {
                // Vertically center single-line layouts neatly inside target box
                let mut m = DWRITE_TEXT_METRICS::default();
                let dy = if layout.GetMetrics(&mut m).is_ok() && m.lineCount <= 1 && rc.h > m.height {
                    (rc.h - m.height) * 0.5
                } else {
                    0.0
                };
                self.rt.DrawTextLayout(
                    vec2(rc.x, rc.y + dy),
                    &layout,
                    &br,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                );
            } else {
                self.rt.DrawTextLayout(
                    vec2(rc.x, rc.y),
                    &layout,
                    &br,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                );
            }
        }
    }

    pub fn draw_check_mark(&self, x: f32, y: f32, size: f32, argb: u32) {
        self.draw_line(
            x + size * 0.25,
            y + size * 0.52,
            x + size * 0.44,
            y + size * 0.71,
            argb,
            1.9,
        );
        self.draw_line(
            x + size * 0.44,
            y + size * 0.71,
            x + size * 0.77,
            y + size * 0.30,
            argb,
            1.9,
        );
    }

    pub fn draw_gradient_bar(&self, x: f32, y: f32, w: f32, h: f32, pct: u32) {
        self.draw_progress_bar(x, y, w, h, pct as f32);
    }

    pub fn draw_progress_bar(&self, x: f32, y: f32, w: f32, h: f32, pct: f32) {
        if pct <= 0.01 {
            // Hide empty 0% trough when idle; leave clean breathing space
            return;
        }
        self.draw_round_box(x, y, w, h, h * 0.5, Some(0x18FFFFFF), Some((0x20FFFFFF, 0.8)));
        let frac = (pct / 100.0).clamp(0.0, 1.0);
        if frac <= 0.005 {
            return;
        }
        let fill_w = (w * frac).max(h);
        unsafe {
            let stops = [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: color_f(ARGB_ACCENT),
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: color_f(ARGB_ACCENT_2),
                },
            ];
            let Ok(coll) = self.rt.CreateGradientStopCollection(
                &stops,
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            ) else {
                return;
            };
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: pt(x, y),
                endPoint: pt(x + fill_w, y),
            };
            let rr = D2D1_ROUNDED_RECT {
                rect: d2_rect(x, y, fill_w, h),
                radiusX: h * 0.5,
                radiusY: h * 0.5,
            };
            if let Ok(lgb) = self.rt.CreateLinearGradientBrush(&props, None, &coll) {
                self.rt.FillRoundedRectangle(&rr, &lgb);
            }
        }
    }

    pub fn draw_mirrly_hero(&self, cx: f32, cy: f32, phase: f32, active: bool) {
        let r = 24.5_f32;
        unsafe {
            // Subtle outer orbit track
            if let Some(track_br) = self.brush(0x24FFFFFF) {
                let ell = D2D1_ELLIPSE {
                    point: pt(cx, cy),
                    radiusX: r,
                    radiusY: r,
                };
                self.rt.DrawEllipse(&ell, &track_br, 1.4, Some(&self.round_stroke));
            }

            // Sweeping neon arc built via PathGeometry
            if let Ok(arc_geo) = self.factory.CreatePathGeometry() {
                if let Ok(sink) = arc_geo.Open() {
                    let start_rad = -1.15 + phase * 0.65;
                    let sweep_rad = if active { 4.8 } else { 4.2 };
                    let steps = 40;
                    for i in 0..=steps {
                        let a = start_rad + sweep_rad * (i as f32 / steps as f32);
                        let px = cx + r * a.cos();
                        let py = cy + r * a.sin();
                        if i == 0 {
                            sink.BeginFigure(pt(px, py), D2D1_FIGURE_BEGIN_HOLLOW);
                        } else {
                            sink.AddLine(vec2(px, py));
                        }
                    }
                    sink.EndFigure(D2D1_FIGURE_END_OPEN);
                    let _ = sink.Close();
                    if let Some(acc_br) = self.brush(ARGB_ACCENT) {
                        self.rt.DrawGeometry(&arc_geo, &acc_br, 2.2, Some(&self.round_stroke));
                    }
                    let end_a = start_rad + sweep_rad;
                    let hx = cx + r * end_a.cos();
                    let hy = cy + r * end_a.sin();
                    if let Some(tip_br) = self.brush(ARGB_ACCENT_2) {
                        self.rt.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: pt(hx, hy),
                                radiusX: 2.8,
                                radiusY: 2.8,
                            },
                            &tip_br,
                        );
                    }
                    if let Some(core_br) = self.brush(0xFFFFFFFF) {
                        self.rt.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: pt(hx, hy),
                                radiusX: 1.3,
                                radiusY: 1.3,
                            },
                            &core_br,
                        );
                    }
                }
            }

            // Sculpted Paper Plane + Cat Mascot inside orbital ring
            let sc = 0.044_f32;
            let ox = cx - 320.0 * sc;
            let oy = cy - 306.0 * sc;
            let tx = |x: f32| ox + x * sc;
            let ty = |y: f32| oy + y * sc;

            if let Ok(plane_geo) = self.factory.CreatePathGeometry() {
                if let Ok(sink) = plane_geo.Open() {
                    sink.BeginFigure(pt(tx(604.5), ty(87.0)), D2D1_FIGURE_BEGIN_FILLED);
                    sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                        point1: pt(tx(628.0), ty(88.0)),
                        point2: pt(tx(636.0), ty(112.0)),
                    });
                    sink.AddLine(vec2(tx(542.0), ty(588.0)));
                    sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                        point1: pt(tx(524.0), ty(620.0)),
                        point2: pt(tx(492.0), ty(614.0)),
                    });
                    sink.AddLine(vec2(tx(346.0), ty(507.0)));
                    sink.AddLine(vec2(tx(250.0), ty(583.0)));
                    sink.AddLine(vec2(tx(246.0), ty(444.0)));
                    sink.AddLine(vec2(tx(516.0), ty(188.0)));
                    sink.AddLine(vec2(tx(168.0), ty(396.0)));
                    sink.AddLine(vec2(tx(14.0), ty(346.0)));
                    sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                        point1: pt(tx(2.0), ty(330.0)),
                        point2: pt(tx(18.0), ty(312.0)),
                    });
                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                    let _ = sink.Close();
                    if let Some(pl_br) = self.brush(ARGB_ACCENT) {
                        self.rt.FillGeometry(&plane_geo, &pl_br, None::<&ID2D1Brush>);
                    }
                    if let Some(edge_br) = self.brush(0xAAFFFFFF) {
                        self.rt.DrawGeometry(&plane_geo, &edge_br, 0.85, Some(&self.round_stroke));
                    }
                }
            }

            // Inner folded wing shadow crease
            if let Ok(wing_geo) = self.factory.CreatePathGeometry() {
                if let Ok(sink) = wing_geo.Open() {
                    sink.BeginFigure(pt(tx(582.0), ty(108.0)), D2D1_FIGURE_BEGIN_FILLED);
                    sink.AddLine(vec2(tx(248.0), ty(500.0)));
                    sink.AddLine(vec2(tx(252.0), ty(576.0)));
                    sink.AddLine(vec2(tx(346.0), ty(507.0)));
                    sink.AddLine(vec2(tx(274.0), ty(460.0)));
                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                    let _ = sink.Close();
                    if let Some(sh_br) = self.brush(0x46000000) {
                        self.rt.FillGeometry(&wing_geo, &sh_br, None::<&ID2D1Brush>);
                    }
                }
            }

            // Cat silhouette peeking behind wing
            if let Ok(cat_geo) = self.factory.CreatePathGeometry() {
                if let Ok(sink) = cat_geo.Open() {
                    sink.BeginFigure(pt(tx(198.0), ty(238.0)), D2D1_FIGURE_BEGIN_FILLED);
                    sink.AddLine(vec2(tx(206.0), ty(140.0)));
                    sink.AddLine(vec2(tx(207.0), ty(44.0)));
                    sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                        point1: pt(tx(222.0), ty(16.0)),
                        point2: pt(tx(268.0), ty(46.0)),
                    });
                    sink.AddLine(vec2(tx(338.0), ty(38.0)));
                    sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                        point1: pt(tx(388.0), ty(-2.0)),
                        point2: pt(tx(412.0), ty(24.0)),
                    });
                    sink.AddLine(vec2(tx(434.0), ty(118.0)));
                    sink.AddLine(vec2(tx(474.0), ty(134.0)));
                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                    let _ = sink.Close();
                    if let Some(cat_br) = self.brush(0xFF0A0D14) {
                        self.rt.FillGeometry(&cat_geo, &cat_br, None::<&ID2D1Brush>);
                    }
                    if let Some(rim_br) = self.brush(0xCC00F5D4) {
                        self.rt.DrawGeometry(&cat_geo, &rim_br, 0.85, Some(&self.round_stroke));
                    }
                }
            }

            // Two glowing eyes
            if let Some(eye_br) = self.brush(0xFFFFFFFF) {
                self.rt.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: pt(tx(272.0), ty(136.0)),
                        radiusX: 23.0 * sc,
                        radiusY: 23.0 * sc,
                    },
                    &eye_br,
                );
                self.rt.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: pt(tx(372.0), ty(124.0)),
                        radiusX: 23.0 * sc,
                        radiusY: 23.0 * sc,
                    },
                    &eye_br,
                );
            }
        }
    }

    pub fn finish(&self) {
        unsafe {
            let _ = self.rt.EndDraw(None, None);
        }
    }
}

impl Drop for D2dCanvas {
    fn drop(&mut self) {
        self.finish();
    }
}

// Keep unused `ptr` import check clean across conditional targets.
#[allow(dead_code)]
fn _unused_guard() {
    let _ = ptr::null::<u8>();
}
