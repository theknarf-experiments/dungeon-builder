use crate::{pack::WallStyleDef, rooms::Edge};
use bevy::prelude::Vec3;
use std::collections::{BTreeMap, BTreeSet};

/// A wall section style: an index into the pack's `walls.styles`.
/// Index 0 is the plain wall, which is never stored as an override.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WallStyle(pub u16);

impl WallStyle {
    pub const PLAIN: Self = Self(0);

    /// Number of styles in the installed pack.
    pub fn count() -> usize {
        crate::pack::get().walls.styles.len()
    }
    /// Every style in editor order, starting with [`WallStyle::PLAIN`].
    pub fn all() -> impl ExactSizeIterator<Item = Self> {
        // Validation caps the count at u16::MAX.
        (0..Self::count()).map(|i| Self(i as u16))
    }
    pub fn get(i: usize) -> Option<Self> {
        (i < Self::count()).then_some(Self(i as u16))
    }
    /// The style whose pack `id` is `id`.
    #[cfg(test)]
    pub fn named(id: &str) -> Option<Self> {
        Self::all().find(|s| s.id() == id)
    }
    pub fn def(self) -> &'static WallStyleDef {
        let styles = &crate::pack::get().walls.styles;
        styles.get(self.0 as usize).unwrap_or_else(|| {
            panic!(
                "wall style {} out of range for {} pack styles",
                self.0,
                styles.len()
            )
        })
    }
    pub fn id(self) -> &'static str {
        &self.def().id
    }
    pub fn label(self) -> &'static str {
        &self.def().label
    }
    pub fn asset(self) -> &'static str {
        &self.def().asset
    }
    pub fn is_door(self) -> bool {
        self.def().door
    }
    /// The edge is left without a wall model or collision.
    pub fn is_open(self) -> bool {
        self.def().open
    }
}

/// The style named `id` in the installed pack; panics on an unknown id.
#[cfg(test)]
pub fn style(id: &str) -> WallStyle {
    WallStyle::named(id).unwrap_or_else(|| panic!("unknown wall style {id}"))
}

pub type WallOverrides = BTreeMap<Edge, WallStyle>;

pub fn set_style(overrides: &mut WallOverrides, edge: Edge, style: WallStyle) -> bool {
    if style == WallStyle::PLAIN {
        overrides.remove(&edge).is_some()
    } else if overrides.get(&edge) == Some(&style) {
        false
    } else {
        overrides.insert(edge, style);
        true
    }
}

/// Pick the closest wall section on the active floor using its full wall-sized box.
/// Openings retain that selectable box so windows and grates are easy to reselect.
pub fn pick_edge(
    origin: Vec3,
    direction: Vec3,
    edges: &BTreeSet<Edge>,
    height: i32,
) -> Option<Edge> {
    edges
        .iter()
        .filter(|e| e.vertex.0[1] == height)
        .filter_map(|edge| {
            edge_distance(origin, direction, *edge).map(|distance| (*edge, distance))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(edge, _)| edge)
}

pub fn edge_distance(origin: Vec3, direction: Vec3, edge: Edge) -> Option<f32> {
    let pack = crate::pack::get();
    let (along, up, depth) = (
        pack.half_tile(),
        pack.walls.height / 2.,
        pack.walls.pick_half_depth,
    );
    let half = if edge.axis == 0 {
        Vec3::new(along, up, depth)
    } else {
        Vec3::new(depth, up, along)
    };
    let center = edge.center() + Vec3::Y * up;
    ray_box(origin, direction, center - half, center + half)
}

pub(crate) fn ray_box(origin: Vec3, direction: Vec3, min: Vec3, max: Vec3) -> Option<f32> {
    let mut near = 0.0_f32;
    let mut far = f32::INFINITY;
    for axis in 0..3 {
        if direction[axis].abs() < 1e-6 {
            if origin[axis] < min[axis] || origin[axis] > max[axis] {
                return None;
            }
        } else {
            let a = (min[axis] - origin[axis]) / direction[axis];
            let b = (max[axis] - origin[axis]) / direction[axis];
            near = near.max(a.min(b));
            far = far.min(a.max(b));
            if near > far {
                return None;
            }
        }
    }
    Some(near)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rooms::Cell;
    #[test]
    fn picks_visible_wall_face_instead_of_floor_projection_and_filters_elevation() {
        let near = Edge::side(Cell([0, 0, 0]), 2);
        let far = Edge::side(Cell([0, 0, -1]), 0);
        let upstairs = Edge::side(Cell([0, 4, 0]), 2);
        let edges = BTreeSet::from([near, far, upstairs]);
        assert_eq!(
            pick_edge(Vec3::new(0., 2., 12.), -Vec3::Z, &edges, 0),
            Some(near)
        );
        assert_eq!(
            pick_edge(Vec3::new(0., 6., 12.), -Vec3::Z, &edges, 4),
            Some(upstairs)
        );
        assert_eq!(
            pick_edge(Vec3::new(20., 2., 12.), -Vec3::Z, &edges, 0),
            None
        );
        assert_eq!(pick_edge(Vec3::new(0., 2., 12.), Vec3::Z, &edges, 0), None);
    }
}
