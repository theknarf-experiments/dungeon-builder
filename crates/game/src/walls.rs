use crate::rooms::Edge;
use bevy::prelude::Vec3;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WallStyle {
    Plain,
    Door,
    DoorScaffold,
    WindowOpen,
    WindowClosed,
    WindowOpenScaffold,
    WindowClosedScaffold,
    ArchedWindowOpen,
    ArchedWindowGated,
    ArchedWindowGatedScaffold,
    Grate,
    Pillar,
    Arch,
    Broken,
    Cracked,
    Scaffold,
    OpenScaffold,
    Shelves,
    Sloped,
}

impl WallStyle {
    pub const ALL: [Self; 19] = [
        Self::Plain,
        Self::Door,
        Self::DoorScaffold,
        Self::WindowOpen,
        Self::WindowClosed,
        Self::WindowOpenScaffold,
        Self::WindowClosedScaffold,
        Self::ArchedWindowOpen,
        Self::ArchedWindowGated,
        Self::ArchedWindowGatedScaffold,
        Self::Grate,
        Self::Pillar,
        Self::Arch,
        Self::Broken,
        Self::Cracked,
        Self::Scaffold,
        Self::OpenScaffold,
        Self::Shelves,
        Self::Sloped,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Plain => "Plain wall",
            Self::Door => "Door",
            Self::DoorScaffold => "Door / scaffold",
            Self::WindowOpen => "Open window",
            Self::WindowClosed => "Closed window",
            Self::WindowOpenScaffold => "Open window / scaffold",
            Self::WindowClosedScaffold => "Closed window / scaffold",
            Self::ArchedWindowOpen => "Open arched window",
            Self::ArchedWindowGated => "Grated arched window",
            Self::ArchedWindowGatedScaffold => "Grated arch / scaffold",
            Self::Grate => "Grate",
            Self::Pillar => "Wall with pillar",
            Self::Arch => "Arch",
            Self::Broken => "Broken wall",
            Self::Cracked => "Cracked wall",
            Self::Scaffold => "Scaffold wall",
            Self::OpenScaffold => "Open scaffold",
            Self::Shelves => "Wall with shelves",
            Self::Sloped => "Sloped wall",
        }
    }
    pub fn asset(self) -> &'static str {
        match self {
            Self::Plain => "wall",
            Self::Door => "wall_doorway",
            Self::DoorScaffold => "wall_doorway_scaffold",
            Self::WindowOpen => "wall_window_open",
            Self::WindowClosed => "wall_window_closed",
            Self::WindowOpenScaffold => "wall_window_open_scaffold",
            Self::WindowClosedScaffold => "wall_window_closed_scaffold",
            Self::ArchedWindowOpen => "wall_archedwindow_open",
            Self::ArchedWindowGated => "wall_archedwindow_gated",
            Self::ArchedWindowGatedScaffold => "wall_archedwindow_gated_scaffold",
            Self::Grate => "wall_gated",
            Self::Pillar => "wall_pillar",
            Self::Arch => "wall_arched",
            Self::Broken => "wall_broken",
            Self::Cracked => "wall_cracked",
            Self::Scaffold => "wall_scaffold",
            Self::OpenScaffold => "wall_open_scaffold",
            Self::Shelves => "wall_shelves",
            Self::Sloped => "wall_sloped",
        }
    }
}

pub type WallOverrides = BTreeMap<Edge, WallStyle>;

pub fn set_style(overrides: &mut WallOverrides, edge: Edge, style: WallStyle) -> bool {
    if style == WallStyle::Plain {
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
    let half = if edge.axis == 0 {
        Vec3::new(2., 2., 0.55)
    } else {
        Vec3::new(0.55, 2., 2.)
    };
    let center = edge.center() + Vec3::Y * 2.;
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
