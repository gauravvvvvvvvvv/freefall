//! Guide overlay decisions, OS-neutral and tested on any OS. The Win32
//! windows and painting live in `win::overlay`; the geometry and rules
//! (which display paints a shape, companion state, fade) live here and in
//! core `draw`.
//!
//! One transparent, click-through, always-on-top window per display paints
//! the shapes whose bounds touch that display, in display-local
//! coordinates. The overlay is excluded from capture
//! (`WDA_EXCLUDEFROMCAPTURE`), so drawings never appear in frames sent to
//! the brain: the client advertises `draw`, never `draw.visible`.

use freefall_client_core::draw::{RenderShape, overlaps};

/// A display in global physical pixels: `[left, top, width, height]`.
pub type DisplayRect = [f64; 4];

/// Which displays paint a shape: every display its bounds overlap, so a
/// shape crossing a bezel is painted by both windows and clipped by each.
pub fn displays_for(shape: &RenderShape, displays: &[DisplayRect]) -> Vec<usize> {
    let bounds = shape.bounds();
    displays
        .iter()
        .enumerate()
        .filter(|(_, d)| overlaps(bounds, **d))
        .map(|(i, _)| i)
        .collect()
}

/// Global to display-local coordinates.
pub fn local(point: [f64; 2], display: DisplayRect) -> [f64; 2] {
    [point[0] - display[0], point[1] - display[1]]
}

pub fn local_rect(rect: [f64; 4], display: DisplayRect) -> [f64; 4] {
    [rect[0] - display[0], rect[1] - display[1], rect[2], rect[3]]
}

/// The companion pointer's state, from the newest point drawing. The
/// overlay glides it to the point and shows the label tag; with no point
/// drawing it rests hidden. (Flight animation is the paint loop's job;
/// this is the target it flies to.)
#[derive(Debug, Clone, PartialEq)]
pub enum Companion {
    Hidden,
    Pointing { at: [f64; 2], label: Option<String> },
}

pub fn companion(shapes: &[RenderShape]) -> Companion {
    match shapes.iter().rev().find_map(|s| match s {
        RenderShape::Point { at, label, .. } => Some((*at, label.clone())),
        _ => None,
    }) {
        Some((at, label)) => Companion::Pointing { at, label },
        None => Companion::Hidden,
    }
}

/// Tag size for a label: one line, capped width, text measured roughly
/// (the painter uses the real font metrics and ellipsizes).
pub fn tag_size(text: &str) -> [f64; 2] {
    let w = 20.0 + text.chars().count() as f64 * 7.5;
    [w.min(360.0), 26.0]
}

/// Where a label tag goes for a shape: centred under its bounds, kept
/// inside the display when one is given.
pub fn tag_rect(bounds: [f64; 4], text: &str, display: Option<DisplayRect>) -> [f64; 4] {
    let [w, h] = tag_size(text);
    let mut x = bounds[0] + bounds[2] / 2.0 - w / 2.0;
    let mut y = bounds[1] + bounds[3] + 6.0;
    if let Some(d) = display {
        x = x.clamp(d[0] + 4.0, (d[0] + d[2] - w - 4.0).max(d[0] + 4.0));
        if y + h > d[1] + d[3] - 4.0 {
            y = bounds[1] - h - 6.0; // no room below: tag above the shape
        }
        y = y.clamp(d[1] + 4.0, (d[1] + d[3] - h - 4.0).max(d[1] + 4.0));
    }
    [x, y, w, h]
}

/// Fade alpha for a non-keep drawing of `age_s`: full until the last
/// second, then to zero at `FADE_AFTER_S`. Keep drawings stay full.
pub fn fade_alpha(age_s: f64, keep: bool) -> u8 {
    if keep || age_s <= freefall_client_core::draw::FADE_AFTER_S - 1.0 {
        return 255;
    }
    let left = freefall_client_core::draw::FADE_AFTER_S - age_s;
    (left.clamp(0.0, 1.0) * 255.0) as u8
}

#[cfg(test)]
mod tests {
    use super::*;
    use freefall_client_core::draw::DEFAULT_COLOR;

    fn highlight(x: f64, y: f64) -> RenderShape {
        RenderShape::Highlight {
            rect: [x, y, 100.0, 40.0],
            label: None,
            color: DEFAULT_COLOR,
            width: 3.0,
        }
    }

    #[test]
    fn a_shape_crossing_a_bezel_paints_on_both_displays() {
        let displays = [[0.0, 0.0, 1920.0, 1080.0], [1920.0, 0.0, 1920.0, 1080.0]];
        assert_eq!(displays_for(&highlight(100.0, 100.0), &displays), [0]);
        assert_eq!(displays_for(&highlight(1900.0, 100.0), &displays), [0, 1]);
        assert_eq!(displays_for(&highlight(2500.0, 100.0), &displays), [1]);
        assert!(displays_for(&highlight(5000.0, 100.0), &displays).is_empty());
        assert_eq!(local([2500.0, 100.0], displays[1]), [580.0, 100.0]);
    }

    #[test]
    fn the_companion_follows_the_newest_point() {
        assert_eq!(companion(&[highlight(0.0, 0.0)]), Companion::Hidden);
        let shapes = [
            RenderShape::Point { at: [10.0, 10.0], label: None, color: DEFAULT_COLOR },
            RenderShape::Point { at: [50.0, 60.0], label: Some("Save".into()), color: DEFAULT_COLOR },
        ];
        assert_eq!(
            companion(&shapes),
            Companion::Pointing { at: [50.0, 60.0], label: Some("Save".into()) }
        );
    }

    #[test]
    fn tags_stay_on_the_display() {
        let d = [0.0, 0.0, 800.0, 600.0];
        let r = tag_rect([760.0, 560.0, 40.0, 30.0], "a long label here", Some(d));
        assert!(r[0] + r[2] <= 800.0 && r[1] + r[3] <= 600.0, "{r:?}");
        assert!(r[1] < 560.0, "no room below, tag goes above: {r:?}");
    }

    #[test]
    fn fade_only_in_the_last_second_and_never_for_keep() {
        assert_eq!(fade_alpha(0.0, false), 255);
        assert_eq!(fade_alpha(5.5, false), 127);
        assert_eq!(fade_alpha(6.0, false), 0);
        assert_eq!(fade_alpha(60.0, true), 255);
    }
}
