//! Geometry rules of the Mutter display-config protocol.
//!
//! The predicates here are ports of the compositor's own checks so that what the
//! canvas shows is what `ApplyMonitorsConfig` will accept:
//!
//! * `is_adjacent_to` is `mtk_rectangle_is_adjacent_to()`: two logical monitors
//!   touch when they share a vertical or horizontal edge over a positive length.
//!   Touching in a corner is not adjacency, and a gap or an overlap is invalid.
//! * `group_rect` mirrors `LogicalMonitor.calculate_size()` of `gdctl`: the mode
//!   resolution, rotated, divided by the scale and rounded, except in physical
//!   layout mode where the panel resolution is used as-is.

use crate::model::state::{LayoutMode, ModeInfo, Transform};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect { x, y, w, h }
    }

    pub fn x1(&self) -> i32 {
        self.x
    }

    pub fn x2(&self) -> i32 {
        self.x + self.w
    }

    pub fn y1(&self) -> i32 {
        self.y
    }

    pub fn y2(&self) -> i32 {
        self.y + self.h
    }

    /// Areas overlap. Sharing an edge or a corner is not an overlap.
    pub fn overlaps_with(&self, other: &Rect) -> bool {
        self.x1() < other.x2()
            && other.x1() < self.x2()
            && self.y1() < other.y2()
            && other.y1() < self.y2()
    }

    /// `mtk_rectangle_is_adjacent_to()`.
    pub fn is_adjacent_to(&self, other: &Rect) -> bool {
        let vertical = (self.x1() == other.x2() || self.x2() == other.x1())
            && !(self.y2() <= other.y1() || self.y1() >= other.y2());
        let horizontal = (self.y1() == other.y2() || self.y2() == other.y1())
            && !(self.x2() <= other.x1() || self.x1() >= other.x2());
        vertical || horizontal
    }

    pub fn contains(&self, px: i32, py: i32) -> bool {
        px >= self.x && px < self.x2() && py >= self.y && py < self.y2()
    }
}

/// Size of a mode under a transform, as mutter computes it.
pub fn transformed_size(width: i32, height: i32, transform: Transform) -> (i32, i32) {
    if transform.swaps_axes() {
        (height, width)
    } else {
        (width, height)
    }
}

/// Logical size of a scaled mode: `gdctl`'s `scale_size()`.
pub fn scaled_size(width: i32, height: i32, scale: f64) -> (i32, i32) {
    if scale <= 0.0 {
        return (width, height);
    }
    (
        (width as f64 / scale).round() as i32,
        (height as f64 / scale).round() as i32,
    )
}

/// Layout size of one logical monitor: what its rect on the canvas must be.
pub fn group_rect(
    x: i32,
    y: i32,
    mode: &ModeInfo,
    transform: Transform,
    scale: f64,
    layout_mode: LayoutMode,
) -> Rect {
    let (w, h) = transformed_size(mode.width, mode.height, transform);
    let (w, h) = match layout_mode {
        LayoutMode::Logical => scaled_size(w, h, scale),
        LayoutMode::Physical => (w, h),
    };
    Rect::new(x, y, w.max(1), h.max(1))
}

/// Bounding box of a set of rects, as `(x, y, width, height)`.
pub fn bounding_box(rects: &[Rect]) -> (i32, i32, i32, i32) {
    let min_x = rects.iter().map(|r| r.x).min().unwrap_or(0);
    let min_y = rects.iter().map(|r| r.y).min().unwrap_or(0);
    let max_x = rects.iter().map(|r| r.x2()).max().unwrap_or(0);
    let max_y = rects.iter().map(|r| r.y2()).max().unwrap_or(0);
    (min_x, min_y, (max_x - min_x).max(1), (max_y - min_y).max(1))
}

/// Shift every rect so the layout starts at the origin, which the compositor
/// requires ("Logical monitors positions are offset" is what it reports
/// otherwise).
pub fn normalize(rects: &mut [Rect]) {
    let (min_x, min_y, _, _) = bounding_box(rects);
    for rect in rects {
        rect.x -= min_x;
        rect.y -= min_y;
    }
}

/// Indices of the rects reachable from `start` through shared edges. Mutter
/// rejects a layout whose logical monitors do not form one adjacent group.
pub fn connected_from(rects: &[Rect], start: usize) -> Vec<usize> {
    let mut seen = vec![start];
    let mut queue = vec![start];
    while let Some(index) = queue.pop() {
        for (other, rect) in rects.iter().enumerate() {
            if seen.contains(&other) || !rects[index].is_adjacent_to(rect) {
                continue;
            }
            seen.push(other);
            queue.push(other);
        }
    }
    seen.sort_unstable();
    seen
}

pub fn connected(rects: &[Rect]) -> bool {
    rects.is_empty() || connected_from(rects, 0).len() == rects.len()
}

/// Axis along which a snap moves the dragged rect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    Vertical,
    Horizontal,
}

/// Alignment line to draw while dragging.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Guide {
    Vertical(i32),
    Horizontal(i32),
}

#[derive(Clone, Debug)]
pub struct Snap<T: Clone> {
    pub rect: Rect,
    /// Neighbour the dragged rect snapped to.
    pub anchor: T,
    pub guide: Guide,
    pub axis: Axis,
    /// Distance from the raw drop position to the snapped position.
    pub distance: i32,
}

/// How far a drag may be from a neighbour edge to snap to it, in layout units.
pub const SNAP_DIST: i32 = 16;

/// Edge snaps for a rect of `size` dropped at `proposed`, given the other rects.
///
/// The axis perpendicular to the shared edge keeps the user's position, so a
/// screen can still be slid along the edge it hangs on; only the axis that closes
/// the gap is snapped. Candidates are ordered by how little they move the rect.
pub fn snap_candidates<T: Clone>(
    size: (i32, i32),
    others: &[(T, Rect)],
    proposed: (i32, i32),
) -> Vec<Snap<T>> {
    let (w, h) = size;
    let mut out: Vec<Snap<T>> = Vec::new();

    for (anchor, other) in others {
        let candidates = [
            // Hang on the neighbour's right edge: move right, keep y.
            (
                Rect::new(other.x2(), proposed.1, w, h),
                Guide::Vertical(other.x2()),
                Axis::Vertical,
                (proposed.0 - other.x2()).abs(),
            ),
            // Hang on the neighbour's left edge: move left, keep y.
            (
                Rect::new(other.x1() - w, proposed.1, w, h),
                Guide::Vertical(other.x1()),
                Axis::Vertical,
                (proposed.0 - (other.x1() - w)).abs(),
            ),
            // Hang below the neighbour: move down, keep x.
            (
                Rect::new(proposed.0, other.y2(), w, h),
                Guide::Horizontal(other.y2()),
                Axis::Horizontal,
                (proposed.1 - other.y2()).abs(),
            ),
            // Hang above the neighbour: move up, keep x.
            (
                Rect::new(proposed.0, other.y1() - h, w, h),
                Guide::Horizontal(other.y1()),
                Axis::Horizontal,
                (proposed.1 - (other.y1() - h)).abs(),
            ),
        ];

        for (rect, guide, axis, distance) in candidates {
            if distance > SNAP_DIST {
                continue;
            }
            if others.iter().any(|(_, other)| rect.overlaps_with(other)) {
                continue;
            }
            out.push(Snap {
                rect,
                anchor: anchor.clone(),
                guide,
                axis,
                distance,
            });
        }
    }

    out.sort_by(|a, b| {
        a.distance
            .cmp(&b.distance)
            .then_with(|| match (a.axis, b.axis) {
                (Axis::Vertical, Axis::Horizontal) => std::cmp::Ordering::Less,
                (Axis::Horizontal, Axis::Vertical) => std::cmp::Ordering::Greater,
                _ => std::cmp::Ordering::Equal,
            })
    });
    out
}

/// Best snap for a drag dominated by `dominant`, ignoring candidates that would
/// overlap a neighbour.
pub fn pick_snap<T: Clone>(
    size: (i32, i32),
    others: &[(T, Rect)],
    proposed: (i32, i32),
    dominant: Axis,
) -> Option<Snap<T>> {
    let mut candidates = snap_candidates(size, others, proposed);
    if candidates.is_empty() {
        return None;
    }
    candidates.sort_by(|a, b| {
        let a_pref = if a.axis == dominant { 0 } else { 1 };
        let b_pref = if b.axis == dominant { 0 } else { 1 };
        a_pref
            .cmp(&b_pref)
            .then_with(|| a.distance.cmp(&b.distance))
    });
    candidates.into_iter().next()
}

/// A valid layout for the given sizes: rows packed left to right, wrapping at the
/// widest screen, every row starting at the origin column.
///
/// Rows are adjacent to the row above (they share the left columns) and items
/// inside a row share a vertical edge, so the result always passes
/// [`connected`] and never overlaps.
pub fn auto_arrange(sizes: &[(i32, i32)]) -> Vec<Rect> {
    let widest = sizes.iter().map(|(w, _)| *w).max().unwrap_or(1).max(1);
    let mut out = Vec::with_capacity(sizes.len());
    let (mut x, mut y, mut row_height) = (0, 0, 0);
    for (w, h) in sizes {
        if x > 0 && x + *w > widest {
            x = 0;
            y += row_height;
            row_height = 0;
        }
        out.push(Rect::new(x, y, *w, *h));
        x += w;
        row_height = row_height.max(*h);
    }
    out
}
