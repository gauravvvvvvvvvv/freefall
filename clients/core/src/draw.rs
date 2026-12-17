//! Guide drawings resolved to global screen coordinates: the render list an
//! OS overlay paints. Pure geometry, tested on any OS; the Windows overlay
//! (`freefall-windows` `win::overlay`) only creates windows and paints these.
//!
//! Coordinates are global points (physical pixels on Windows, per-monitor
//! DPI aware). Frame pixels map through the [`Mapping`] of the frame the
//! line was written for; `#N` lines carry the element's global rect,
//! resolved by the session from the element table.
//!
//! Rules kept here, from protocol `x-draw`:
//! - a drawing never overlaps a secure (password) field rect: the whole
//!   scene is refused with `draw_secure_field` before anything is shown;
//! - a drawing without `keep` fades after about 6 s ([`FADE_AFTER_S`]);
//! - at most 24 drawings, enforced by the session when storing.

use crate::lines::{DrawLine, DrawShape, DrawTarget};
use crate::plan::Mapping;

/// Seconds a drawing without `keep` stays up.
pub const FADE_AFTER_S: f64 = 6.0;
/// Most drawings on screen at once (x-draw client limit).
pub const MAX_DRAWINGS: usize = 24;
/// Most kept drawings (x-draw client limit).
pub const MAX_KEPT: usize = 8;

/// One stored drawing with everything needed to place it.
#[derive(Debug, Clone, PartialEq)]
pub struct SceneDrawing {
    pub line: DrawLine,
    /// The frame the line was written for; None before any frame.
    pub mapping: Option<Mapping>,
    /// Global `[x, y, w, h]` of the `#N` element, when the line names one.
    pub element: Option<[f64; 4]>,
    /// Session time the drawing was stored (for the fade).
    pub created: f64,
}

/// Everything the overlay needs for one repaint.
#[derive(Debug, Clone, PartialEq)]
pub struct DrawScene {
    pub drawings: Vec<SceneDrawing>,
    /// Global rects of secure fields known right now. A drawing that would
    /// overlap one is refused, never clipped over it.
    pub secure: Vec<[f64; 4]>,
    /// Session time now.
    pub now: f64,
}

/// RGBA, 0-255 each.
pub type Rgba = [u8; 4];

/// The default ink: Freefall blue, opaque.
pub const DEFAULT_COLOR: Rgba = [37, 99, 235, 255];

/// A named or `#RRGGBB[AA]` draw colour. Unknown names cannot arrive (the
/// parser checks), but stay total: they fall back to the default.
pub fn color_of(name: Option<&str>) -> Rgba {
    let Some(name) = name else { return DEFAULT_COLOR };
    if let Some(hex) = name.strip_prefix('#') {
        let byte = |i: usize| u8::from_str_radix(hex.get(i..i + 2).unwrap_or(""), 16).unwrap_or(0);
        return match hex.len() {
            6 => [byte(0), byte(2), byte(4), 255],
            8 => [byte(0), byte(2), byte(4), byte(6).max(0x40)],
            _ => DEFAULT_COLOR,
        };
    }
    match name {
        "red" => [220, 38, 38, 255],
        "orange" => [234, 88, 12, 255],
        "yellow" => [202, 138, 4, 255],
        "green" => [22, 163, 74, 255],
        "mint" => [16, 185, 129, 255],
        "teal" => [13, 148, 136, 255],
        "cyan" => [8, 145, 178, 255],
        "blue" => DEFAULT_COLOR,
        "indigo" => [79, 70, 229, 255],
        "purple" => [147, 51, 234, 255],
        "pink" => [219, 39, 119, 255],
        "brown" => [146, 64, 14, 255],
        "gray" | "grey" => [107, 114, 128, 255],
        "white" => [255, 255, 255, 255],
        "black" => [17, 24, 39, 255],
        _ => DEFAULT_COLOR,
    }
}

/// One shape to paint, in global coordinates.
#[derive(Debug, Clone, PartialEq)]
pub enum RenderShape {
    /// Companion pointer at a point, with an optional label tag.
    Point { at: [f64; 2], label: Option<String>, color: Rgba },
    Circle { rect: [f64; 4], label: Option<String>, color: Rgba, width: f64 },
    /// Highlight/box: a translucent fill plus outline.
    Highlight { rect: [f64; 4], label: Option<String>, color: Rgba, width: f64 },
    Ellipse { rect: [f64; 4], label: Option<String>, color: Rgba, width: f64 },
    Arrow { from: [f64; 2], to: [f64; 2], label: Option<String>, color: Rgba, width: f64 },
    Segment { from: [f64; 2], to: [f64; 2], color: Rgba, width: f64 },
    Label { at: [f64; 2], text: String, color: Rgba },
    Step { k: u32, at: [f64; 2], label: Option<String>, color: Rgba },
}

impl RenderShape {
    /// Bounds the shape paints inside, labels included approximately (a tag
    /// under the shape). Used for the secure-field refusal and for picking
    /// which display overlay paints it.
    pub fn bounds(&self) -> [f64; 4] {
        match self {
            RenderShape::Point { at, label, .. } => {
                let tag = if label.is_some() { 28.0 } else { 0.0 };
                [at[0] - 14.0, at[1] - 14.0, 28.0 + tag * 4.0, 28.0 + tag]
            }
            RenderShape::Circle { rect, .. }
            | RenderShape::Highlight { rect, .. }
            | RenderShape::Ellipse { rect, .. } => pad(*rect, 6.0, 30.0),
            RenderShape::Arrow { from, to, .. } | RenderShape::Segment { from, to, .. } => {
                let x = from[0].min(to[0]);
                let y = from[1].min(to[1]);
                pad([x, y, (from[0] - to[0]).abs(), (from[1] - to[1]).abs()], 16.0, 30.0)
            }
            RenderShape::Label { at, text, .. } => {
                [at[0], at[1], 24.0 + text.chars().count() as f64 * 8.0, 30.0]
            }
            RenderShape::Step { at, label, .. } => {
                let tag = if label.is_some() { 120.0 } else { 0.0 };
                [at[0] - 14.0, at[1] - 14.0, 28.0 + tag, 42.0]
            }
        }
    }
}

fn pad(r: [f64; 4], side: f64, below: f64) -> [f64; 4] {
    [r[0] - side, r[1] - side, r[2] + 2.0 * side, r[3] + side + below]
}

/// Do two `[x, y, w, h]` rects overlap with area?
pub fn overlaps(a: [f64; 4], b: [f64; 4]) -> bool {
    a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3]
}

fn global(m: &Mapping, x: i64, y: i64) -> [f64; 2] {
    let sx = m.region[2] / m.frame[0].max(1) as f64;
    let sy = m.region[3] / m.frame[1].max(1) as f64;
    [m.region[0] + (x as f64 + 0.5) * sx, m.region[1] + (y as f64 + 0.5) * sy]
}

fn scale(m: &Mapping) -> [f64; 2] {
    [
        m.region[2] / m.frame[0].max(1) as f64,
        m.region[3] / m.frame[1].max(1) as f64,
    ]
}

/// Where a target sits: the element rect for `#N`, else the frame point as
/// a zero-size rect. None when it cannot be placed (no frame yet, or an
/// element the session could not resolve): such a drawing is skipped, not
/// guessed at.
fn target_rect(d: &SceneDrawing, target: DrawTarget) -> Option<[f64; 4]> {
    match target {
        DrawTarget::Element { .. } => d.element,
        DrawTarget::Point { x, y } => {
            let p = global(d.mapping.as_ref()?, x, y);
            Some([p[0], p[1], 0.0, 0.0])
        }
    }
}

fn center(r: [f64; 4]) -> [f64; 2] {
    [r[0] + r[2] / 2.0, r[1] + r[3] / 2.0]
}

/// An arrow into an element: starts outside its up-left corner (the first
/// corner that stays plausible) and stops just short of the edge, as the
/// macOS client places it.
pub fn arrow_to_element(el: [f64; 4]) -> ([f64; 2], [f64; 2]) {
    let reach = 90.0;
    let from = [el[0] - reach, el[1] - reach * 0.6];
    let c = center(el);
    let inset = [el[0] - 6.0, el[1] - 6.0, el[2] + 12.0, el[3] + 12.0];
    (from, edge_point(inset, from, c))
}

/// Where the segment from `p` to the centre enters `r`.
pub fn edge_point(r: [f64; 4], p: [f64; 2], c: [f64; 2]) -> [f64; 2] {
    let dx = p[0] - c[0];
    let dy = p[1] - c[1];
    if dx == 0.0 && dy == 0.0 {
        return c;
    }
    let tx = if dx == 0.0 { f64::INFINITY } else { (r[2] / 2.0) / dx.abs() };
    let ty = if dy == 0.0 { f64::INFINITY } else { (r[3] / 2.0) / dy.abs() };
    let t = tx.min(ty).min(1.0);
    [c[0] + dx * t, c[1] + dy * t]
}

/// The two back corners of an arrow head at `tip`, pointing along `from->tip`.
pub fn arrow_head(from: [f64; 2], tip: [f64; 2], size: f64) -> [[f64; 2]; 2] {
    let angle = (tip[1] - from[1]).atan2(tip[0] - from[0]);
    let spread = std::f64::consts::PI / 7.0;
    [
        [tip[0] - (angle - spread).cos() * size, tip[1] - (angle - spread).sin() * size],
        [tip[0] - (angle + spread).cos() * size, tip[1] - (angle + spread).sin() * size],
    ]
}

/// Resolve one stored drawing. None: cannot be placed, or not a shape that
/// paints (clear/erase are handled by the session before storing).
pub fn render_one(d: &SceneDrawing) -> Option<RenderShape> {
    let color = color_of(d.line.color.as_deref());
    let width = d.line.width.map_or(3.0, f64::from);
    let m = d.mapping.as_ref();
    Some(match &d.line.shape {
        DrawShape::Point { target, label } => RenderShape::Point {
            at: center(target_rect(d, *target)?),
            label: label.clone(),
            color,
        },
        DrawShape::Circle { target, r, label } => {
            let rect = match (target, r) {
                (DrawTarget::Point { x, y }, Some(r)) => {
                    let c = global(m?, *x, *y);
                    let rad = *r as f64 * scale(m?)[0];
                    [c[0] - rad, c[1] - rad, 2.0 * rad, 2.0 * rad]
                }
                _ => {
                    let el = target_rect(d, *target)?;
                    let rad = (el[2].hypot(el[3])) / 2.0 + 4.0;
                    let c = center(el);
                    [c[0] - rad, c[1] - rad, 2.0 * rad, 2.0 * rad]
                }
            };
            RenderShape::Circle { rect, label: label.clone(), color, width }
        }
        DrawShape::Highlight { target, size, label } => RenderShape::Highlight {
            rect: sized_rect(d, *target, *size, 4.0)?,
            label: label.clone(),
            color,
            width,
        },
        DrawShape::Ellipse { target, size, label } => RenderShape::Ellipse {
            rect: sized_rect(d, *target, *size, 8.0)?,
            label: label.clone(),
            color,
            width,
        },
        DrawShape::Arrow { x1, y1, x2, y2, label } => RenderShape::Arrow {
            from: global(m?, *x1, *y1),
            to: global(m?, *x2, *y2),
            label: label.clone(),
            color,
            width,
        },
        DrawShape::ArrowTo { target, label } => {
            let (from, to) = arrow_to_element(target_rect(d, *target)?);
            RenderShape::Arrow { from, to, label: label.clone(), color, width }
        }
        DrawShape::Segment { x1, y1, x2, y2 } => RenderShape::Segment {
            from: global(m?, *x1, *y1),
            to: global(m?, *x2, *y2),
            color,
            width,
        },
        DrawShape::Label { target, text } => {
            let r = target_rect(d, *target)?;
            let at = if r[2] > 0.0 { [r[0] + r[2] / 2.0, r[1] + r[3] + 6.0] } else { [r[0], r[1]] };
            RenderShape::Label { at, text: text.clone(), color }
        }
        DrawShape::Step { k, target, label } => {
            let r = target_rect(d, *target)?;
            let at = if r[2] > 0.0 { [r[0] - 4.0, r[1] + r[3] / 2.0] } else { [r[0], r[1]] };
            RenderShape::Step { k: *k, at, label: label.clone(), color }
        }
        DrawShape::Erase { .. } | DrawShape::Clear => return None,
    })
}

/// A highlight/ellipse rect: frame size when given, else the element rect
/// grown by `grow` on each side.
fn sized_rect(
    d: &SceneDrawing,
    target: DrawTarget,
    size: Option<(i64, i64)>,
    grow: f64,
) -> Option<[f64; 4]> {
    match (target, size) {
        (DrawTarget::Point { x, y }, Some((w, h))) => {
            let m = d.mapping.as_ref()?;
            let corner = global(m, x, y);
            let s = scale(m);
            // global() maps to the pixel centre; the rect starts at its corner.
            Some([
                corner[0] - s[0] / 2.0,
                corner[1] - s[1] / 2.0,
                w as f64 * s[0],
                h as f64 * s[1],
            ])
        }
        _ => {
            let el = target_rect(d, target)?;
            Some([el[0] - grow, el[1] - grow, el[2] + 2.0 * grow, el[3] + 2.0 * grow])
        }
    }
}

/// The whole scene as a render list, oldest first. Expired non-keep
/// drawings drop out. Err(`draw_secure_field`) when any shape would paint
/// over a secure rect: nothing from the scene is shown then.
pub fn render_list(scene: &DrawScene) -> Result<Vec<RenderShape>, String> {
    let mut out = Vec::new();
    for d in &scene.drawings {
        if !d.line.keep && scene.now - d.created > FADE_AFTER_S {
            continue;
        }
        let Some(shape) = render_one(d) else { continue };
        if scene.secure.iter().any(|s| overlaps(shape.bounds(), *s)) {
            return Err("draw_secure_field".into());
        }
        out.push(shape);
    }
    Ok(out)
}

/// Would this one drawing paint over a secure rect? The session checks the
/// new line before storing it, so a refusal leaves the old scene up.
pub fn hits_secure(d: &SceneDrawing, secure: &[[f64; 4]]) -> bool {
    render_one(d).is_some_and(|shape| secure.iter().any(|s| overlaps(shape.bounds(), *s)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lines::parse;
    use crate::lines::Line;

    fn scene(lines: &[&str], secure: Vec<[f64; 4]>, now: f64) -> DrawScene {
        let mapping = Mapping { region: [100.0, 50.0, 1280.0, 800.0], frame: [1280, 800] };
        DrawScene {
            drawings: lines
                .iter()
                .map(|l| match parse(l).unwrap() {
                    Line::Draw(line) => SceneDrawing {
                        line,
                        mapping: Some(mapping),
                        element: Some([300.0, 200.0, 80.0, 24.0]),
                        created: 0.0,
                    },
                    other => panic!("{l}: {other:?}"),
                })
                .collect(),
            secure,
            now,
        }
    }

    #[test]
    fn frame_pixels_map_to_global_with_the_region_origin() {
        let list = render_list(&scene(&[r#"point 640 400 "Search""#], vec![], 0.0)).unwrap();
        assert_eq!(
            list,
            [RenderShape::Point {
                at: [740.5, 450.5],
                label: Some("Search".into()),
                color: DEFAULT_COLOR,
            }]
        );
        let list = render_list(&scene(&["highlight 10 20 300 40"], vec![], 0.0)).unwrap();
        match &list[0] {
            RenderShape::Highlight { rect, .. } => {
                assert_eq!(*rect, [110.0, 70.0, 300.0, 40.0])
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn element_shapes_use_the_element_rect() {
        let list = render_list(&scene(&["box #2", "arrow #2", "step 1 #2"], vec![], 0.0)).unwrap();
        match &list[0] {
            RenderShape::Highlight { rect, .. } => {
                assert_eq!(*rect, [296.0, 196.0, 88.0, 32.0], "grown by 4")
            }
            other => panic!("{other:?}"),
        }
        match &list[1] {
            RenderShape::Arrow { from, to, .. } => {
                assert!(from[0] < 300.0 && from[1] < 200.0, "starts outside: {from:?}");
                assert!(to[0] <= 340.0 && to[1] <= 212.0, "stops at the edge: {to:?}");
            }
            other => panic!("{other:?}"),
        }
        match &list[2] {
            RenderShape::Step { k: 1, at, .. } => assert_eq!(*at, [296.0, 212.0]),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_drawing_over_a_password_field_is_refused_whole() {
        // The secure field sits where the highlight would paint.
        let secure = vec![[150.0, 80.0, 200.0, 24.0]];
        assert_eq!(
            render_list(&scene(&["highlight 10 20 300 40"], secure.clone(), 0.0)),
            Err("draw_secure_field".into())
        );
        // Clear of it: fine.
        assert!(render_list(&scene(&["circle 900 600 30"], secure, 0.0)).is_ok());
    }

    #[test]
    fn non_keep_drawings_fade_and_keep_stays() {
        let s = scene(&["circle 10 10 5", "circle 20 20 5 keep"], vec![], FADE_AFTER_S + 1.0);
        assert_eq!(render_list(&s).unwrap().len(), 1, "only the kept one");
        let s = scene(&["circle 10 10 5"], vec![], FADE_AFTER_S - 1.0);
        assert_eq!(render_list(&s).unwrap().len(), 1);
    }

    #[test]
    fn colours_named_and_hex_with_alpha_floor() {
        assert_eq!(color_of(Some("red")), [220, 38, 38, 255]);
        assert_eq!(color_of(Some("#00ff00")), [0, 255, 0, 255]);
        assert_eq!(color_of(Some("#00ff0001"))[3], 0x40, "no near-invisible ink");
        assert_eq!(color_of(None), DEFAULT_COLOR);
    }

    #[test]
    fn arrow_head_points_back_from_the_tip() {
        let [a, b] = arrow_head([0.0, 0.0], [100.0, 0.0], 14.0);
        assert!(a[0] < 100.0 && b[0] < 100.0);
        assert!(a[1] * b[1] < 0.0, "one corner each side: {a:?} {b:?}");
    }
}
