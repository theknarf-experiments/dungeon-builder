use super::Placement;
use crate::walls::WallOverrides;
use bevy::prelude::Vec3;
use std::collections::{BTreeMap, BTreeSet};

pub const TILE: f32 = 4.0;
pub const MAX_DRAG_CELLS: usize = 4096;

/// Integer floor coordinates: x, elevation in world units, z.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Cell(pub [i32; 3]);

impl Cell {
    pub fn from_point(point: Vec3, height: i32) -> Self {
        Self([
            (point.x / TILE).round() as i32,
            height,
            (point.z / TILE).round() as i32,
        ])
    }
    pub fn center(self) -> Vec3 {
        Vec3::new(
            self.0[0] as f32 * TILE,
            self.0[1] as f32,
            self.0[2] as f32 * TILE,
        )
    }
    pub fn in_bounds(self) -> bool {
        self.0.iter().all(|v| v.abs_diff(0) <= 2000)
    }
}

/// A wall edge, anchored at its minimum grid vertex. Axis 0 runs along X, 1 along Z.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Edge {
    pub vertex: Cell,
    pub axis: u8,
}
impl Edge {
    pub fn side(Cell([x, y, z]): Cell, side: u8) -> Self {
        match side % 4 {
            0 => Self {
                vertex: Cell([x, y, z]),
                axis: 0,
            },
            1 => Self {
                vertex: Cell([x + 1, y, z]),
                axis: 1,
            },
            2 => Self {
                vertex: Cell([x, y, z + 1]),
                axis: 0,
            },
            _ => Self {
                vertex: Cell([x, y, z]),
                axis: 1,
            },
        }
    }
    pub fn nearest(point: Vec3, height: i32) -> Self {
        let cell = Cell::from_point(point, height);
        let delta = point - cell.center();
        let side = if delta.x.abs() > delta.z.abs() {
            if delta.x > 0. { 1 } else { 3 }
        } else if delta.z > 0. {
            2
        } else {
            0
        };
        Self::side(cell, side)
    }
    pub fn adjacent(self) -> [Cell; 2] {
        let Cell([x, y, z]) = self.vertex;
        if self.axis == 0 {
            [Cell([x, y, z - 1]), Cell([x, y, z])]
        } else {
            [Cell([x - 1, y, z]), Cell([x, y, z])]
        }
    }
    pub fn center(self) -> Vec3 {
        vertex_position(self.vertex)
            + if self.axis == 0 {
                Vec3::X * 2.
            } else {
                Vec3::Z * 2.
            }
    }
    fn ends(self) -> [Cell; 2] {
        let Cell([x, y, z]) = self.vertex;
        [
            self.vertex,
            if self.axis == 0 {
                Cell([x + 1, y, z])
            } else {
                Cell([x, y, z + 1])
            },
        ]
    }
}

/// A one-cell ramp rising four units. Rotation zero ascends toward -Z.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Stair {
    pub base: Cell,
    pub rotation: u8,
}
impl Stair {
    pub fn direction(self) -> [i32; 2] {
        match self.rotation % 4 {
            0 => [0, -1],
            1 => [-1, 0],
            2 => [0, 1],
            _ => [1, 0],
        }
    }
    pub fn required_cells(self) -> [Cell; 4] {
        let Cell([x, y, z]) = self.base;
        let [dx, dz] = self.direction();
        [
            self.base,
            Cell([x - dx, y, z - dz]),
            self.opening(),
            Cell([x + dx, y + 4, z + dz]),
        ]
    }
    pub fn opening(self) -> Cell {
        let Cell([x, y, z]) = self.base;
        Cell([x, y + 4, z])
    }
    pub fn placement(self) -> Placement {
        let [dx, dz] = self.direction();
        // The model's high end is local Z=0 and its low end is Z=4.
        placement(
            "stairs_narrow",
            self.base.center() + Vec3::new(dx as f32 * 2., 0., dz as f32 * 2.),
            self.rotation,
        )
    }
}

pub type Regions = Vec<BTreeSet<Cell>>;

fn normalize_regions(cells: &BTreeSet<Cell>, regions: &mut Regions) {
    if regions.is_empty() && !cells.is_empty() {
        regions.push(cells.clone());
    }
}

/// A touching drag creates a separate room. Only actual overlap extends a room.
pub fn edit_room(
    cells: &mut BTreeSet<Cell>,
    regions: &mut Regions,
    start: Cell,
    end: Cell,
    erase: bool,
) -> Result<bool, String> {
    let rectangle: BTreeSet<_> = rectangle(start, end)
        .ok_or("Room too large or outside level bounds (maximum 4096 cells per drag)")?
        .into_iter()
        .collect();
    normalize_regions(cells, regions);
    if erase {
        for region in regions.iter_mut() {
            region.retain(|c| !rectangle.contains(c));
        }
        regions.retain(|r| !r.is_empty());
    } else {
        let overlaps: Vec<_> = regions
            .iter()
            .enumerate()
            .filter(|(_, r)| !r.is_disjoint(&rectangle))
            .map(|(i, _)| i)
            .collect();
        match overlaps.as_slice() {
            [] => regions.push(rectangle),
            [index] => regions[*index].extend(rectangle),
            _ => {
                return Err(
                    "Drag overlaps multiple rooms; draw within one room or erase first".into(),
                );
            }
        }
    }
    let updated = regions.iter().flat_map(|r| r.iter().copied()).collect();
    let changed = *cells != updated;
    *cells = updated;
    Ok(changed)
}

#[cfg(test)]
fn valid_regions(cells: &BTreeSet<Cell>, regions: &Regions) -> bool {
    if regions.is_empty() {
        return true;
    } // An ungrouped floor plan is treated as one room.
    let mut seen = BTreeSet::new();
    regions
        .iter()
        .all(|r| !r.is_empty() && r.iter().all(|c| seen.insert(*c)))
        && seen == *cells
}

pub fn add_stair(
    cells: &mut BTreeSet<Cell>,
    stairs: &mut BTreeSet<Stair>,
    stair: Stair,
    regions: &mut Regions,
) -> Result<(), String> {
    if !cells.contains(&stair.base) {
        return Err("Place stairs on an existing room cell".into());
    }
    if stair.rotation > 3 || stair.required_cells().iter().any(|c| !c.in_bounds()) {
        return Err("Stair connection is outside level bounds".into());
    }
    if stairs.iter().any(|s| s.base == stair.base) {
        return Err(
            "Stairs already exist here; select their floor cells and remove them first".into(),
        );
    }
    // Do not turn an existing stair's landing into another stairwell.
    if stairs.iter().any(|s| {
        s.required_cells().iter().any(|c| *c == stair.opening())
            || stair.required_cells().iter().any(|c| *c == s.opening())
    }) {
        return Err("Stairwell overlaps another connection".into());
    }
    normalize_regions(cells, regions);
    let required = stair.required_cells();
    let lower_region = regions
        .iter()
        .position(|r| r.contains(&stair.base))
        .unwrap();
    if !cells.contains(&required[1]) {
        regions[lower_region].insert(required[1]);
    }
    let upper_region = regions
        .iter()
        .position(|r| r.contains(&required[2]) || r.contains(&required[3]));
    let upper_region = upper_region.unwrap_or_else(|| {
        regions.push(BTreeSet::new());
        regions.len() - 1
    });
    for cell in [required[2], required[3]] {
        if !cells.contains(&cell) {
            regions[upper_region].insert(cell);
        }
    }
    cells.extend(stair.required_cells());
    stairs.insert(stair);
    Ok(())
}

pub fn prune_connections(
    cells: &BTreeSet<Cell>,
    overrides: &mut WallOverrides,
    stairs: &mut BTreeSet<Stair>,
    regions: &Regions,
) {
    stairs.retain(|stair| stair.required_cells().iter().all(|c| cells.contains(c)));
    let walls = wall_edges(cells, regions, stairs);
    overrides.retain(|edge, _| walls.contains(edge));
}

pub fn rectangle(a: Cell, b: Cell) -> Option<Vec<Cell>> {
    if a.0[1] != b.0[1] || !a.in_bounds() || !b.in_bounds() {
        return None;
    }
    let width = (i64::from(a.0[0]) - i64::from(b.0[0])).unsigned_abs() + 1;
    let depth = (i64::from(a.0[2]) - i64::from(b.0[2])).unsigned_abs() + 1;
    if width.saturating_mul(depth) > MAX_DRAG_CELLS as u64 {
        return None;
    }
    Some(
        (a.0[0].min(b.0[0])..=a.0[0].max(b.0[0]))
            .flat_map(|x| {
                (a.0[2].min(b.0[2])..=a.0[2].max(b.0[2])).map(move |z| Cell([x, a.0[1], z]))
            })
            .collect(),
    )
}

fn vertex_position(Cell([x, y, z]): Cell) -> Vec3 {
    Vec3::new(x as f32 * TILE - 2., y as f32, z as f32 * TILE - 2.)
}
fn placement(asset: &str, position: Vec3, rotation: u8) -> Placement {
    Placement {
        asset: asset.into(),
        position: position.to_array(),
        rotation,
    }
}

pub fn boundary(cells: &BTreeSet<Cell>, regions: &Regions) -> BTreeSet<Edge> {
    let owners: BTreeMap<_, _> = regions
        .iter()
        .enumerate()
        .flat_map(|(index, region)| region.iter().map(move |cell| (*cell, index + 1)))
        .collect();
    let mut edges = BTreeSet::new();
    for &cell in cells {
        for side in 0..4 {
            let edge = Edge::side(cell, side);
            let adjacent = edge.adjacent();
            if !adjacent.iter().all(|c| cells.contains(c))
                || owners.get(&adjacent[0]) != owners.get(&adjacent[1])
            {
                edges.insert(edge);
            }
        }
    }
    edges
}

pub fn wall_edges(
    cells: &BTreeSet<Cell>,
    regions: &Regions,
    stairs: &BTreeSet<Stair>,
) -> BTreeSet<Edge> {
    let mut edges = boundary(cells, regions);
    for stair in stairs {
        let required = stair.required_cells();
        // Open the lower wall at the high end too: its cap otherwise catches the
        // capsule before the character's feet reach the upper landing.
        let high_lower = Cell([required[3].0[0], required[0].0[1], required[3].0[2]]);
        for (a, b) in [
            (required[0], required[1]),
            (required[0], high_lower),
            (required[2], required[3]),
        ] {
            let middle = (a.center() + b.center()) / 2.;
            edges.remove(&Edge::nearest(middle, a.0[1]));
        }
    }
    edges
}

/// Each junction spans half of its incident edges, matching the pack's 2-unit arms.
/// Converted wall sections span a full edge, omitting both junction arms.
pub fn placements(
    cells: &BTreeSet<Cell>,
    overrides: &WallOverrides,
    stairs: &BTreeSet<Stair>,
    regions: &Regions,
) -> Vec<Placement> {
    let openings: BTreeSet<_> = stairs.iter().map(|s| s.opening()).collect();
    let mut objects: Vec<_> = cells
        .iter()
        .filter(|cell| !openings.contains(cell))
        .map(|cell| placement("floor_tile_large", cell.center(), 0))
        .collect();
    let mut junctions: BTreeMap<Cell, u8> = BTreeMap::new();
    for edge in wall_edges(cells, regions, stairs)
        .iter()
        .filter(|edge| !overrides.contains_key(edge))
    {
        let [a, b] = edge.ends();
        let (forward, backward) = if edge.axis == 0 { (1, 4) } else { (2, 8) };
        *junctions.entry(a).or_default() |= forward;
        *junctions.entry(b).or_default() |= backward;
    }
    // Bits are +X, +Z, -X, -Z. A positive Y quarter-turn maps +X to -Z.
    for (vertex, mask) in junctions {
        let count = mask.count_ones();
        let (asset, base_mask) = match count {
            1 => ("wall_half", 1),
            2 if mask == 5 || mask == 10 => ("wall", 5),
            2 => ("wall_corner", 6), // local -X and +Z
            3 => ("wall_Tsplit", 7),
            _ => ("wall_crossing", 15),
        };
        let rotation = (0..4).find(|&r| rotate_mask(base_mask, r) == mask).unwrap();
        objects.push(placement(asset, vertex_position(vertex), rotation));
    }
    let edges = wall_edges(cells, regions, stairs);
    objects.extend(
        overrides
            .iter()
            .filter(|(edge, _)| edges.contains(edge))
            .map(|(edge, style)| {
                placement(
                    style.asset(),
                    edge.center(),
                    if edge.axis == 0 { 0 } else { 1 },
                )
            }),
    );
    objects.extend(stairs.iter().map(|s| s.placement()));
    objects
}

fn rotate_mask(mask: u8, rotation: u8) -> u8 {
    if rotation == 0 {
        mask
    } else {
        ((mask >> rotation) | (mask << (4 - rotation))) & 15
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::walls::WallStyle;
    fn generate(cells: &BTreeSet<Cell>) -> Vec<Placement> {
        placements(cells, &WallOverrides::new(), &BTreeSet::new(), &vec![])
    }
    #[test]
    fn rectangle_uses_pack_corners_and_covers_only_perimeter() {
        let cells = rectangle(Cell([0, 0, 0]), Cell([2, 0, 1]))
            .unwrap()
            .into_iter()
            .collect();
        let p = generate(&cells);
        assert_eq!(
            p.iter().filter(|p| p.asset == "floor_tile_large").count(),
            6
        );
        assert_eq!(boundary(&cells, &vec![]).len(), 10);
        assert_eq!(p.iter().filter(|p| p.asset == "wall_corner").count(), 4);
        assert_eq!(p.iter().filter(|p| p.asset == "wall").count(), 6);
        assert_eq!(
            p.iter()
                .filter(|p| p.asset == "wall_corner")
                .map(|p| p.rotation)
                .collect::<BTreeSet<_>>(),
            BTreeSet::from([0, 1, 2, 3])
        );
    }
    #[test]
    fn overlaps_merge_and_erasure_restores_boundary() {
        let mut cells: BTreeSet<_> = rectangle(Cell([0, 0, 0]), Cell([1, 0, 1]))
            .unwrap()
            .into_iter()
            .collect();
        cells.extend(rectangle(Cell([1, 0, 0]), Cell([2, 0, 0])).unwrap());
        assert_eq!((cells.len(), boundary(&cells, &vec![]).len()), (5, 10));
        assert_eq!(
            generate(&cells)
                .iter()
                .filter(|p| p.asset == "wall_corner")
                .count(),
            6
        );
        cells.remove(&Cell([1, 0, 0]));
        assert_eq!((cells.len(), boundary(&cells, &vec![]).len()), (4, 12));
    }
    #[test]
    fn diagonal_contacts_use_a_crossing_instead_of_overlapping_corners() {
        let p = generate(&BTreeSet::from([Cell([0, 0, 0]), Cell([1, 0, 1])]));
        assert_eq!(p.iter().filter(|p| p.asset == "wall_crossing").count(), 1);
    }
    #[test]
    fn door_replaces_wall_arms_and_shared_edge_is_canonical() {
        let cells = BTreeSet::from([Cell([0, 0, 0])]);
        let door = Edge::side(Cell([0, 0, 0]), 0);
        let p = placements(
            &cells,
            &WallOverrides::from([(door, WallStyle::Door)]),
            &BTreeSet::new(),
            &vec![],
        );
        assert_eq!(p.iter().filter(|p| p.asset == "wall_doorway").count(), 1);
        assert_eq!(p.iter().filter(|p| p.asset == "wall_half").count(), 2);
        assert_eq!(p.iter().filter(|p| p.asset == "wall_corner").count(), 2);
        assert_eq!(door, Edge::side(Cell([0, 0, -1]), 2));
    }
    #[test]
    fn all_wall_variants_replace_one_section_and_plain_restores_original_junctions() {
        let cells = BTreeSet::from([Cell([0, 0, 0])]);
        let original = generate(&cells);
        let edge = Edge::side(Cell([0, 0, 0]), 0);
        for style in WallStyle::ALL
            .into_iter()
            .filter(|s| *s != WallStyle::Plain)
        {
            let mut overrides = WallOverrides::new();
            crate::walls::set_style(&mut overrides, edge, style);
            let p = placements(&cells, &overrides, &BTreeSet::new(), &vec![]);
            assert_eq!(p.iter().filter(|p| p.asset == style.asset()).count(), 1);
            assert_eq!(p.iter().filter(|p| p.asset == "wall_half").count(), 2);
            assert_eq!(p.iter().filter(|p| p.asset == "wall_corner").count(), 2);
            crate::walls::set_style(&mut overrides, edge, WallStyle::Plain);
            assert_eq!(
                placements(&cells, &overrides, &BTreeSet::new(), &vec![]),
                original
            );
        }
    }

    #[test]
    fn room_edits_remove_only_overrides_without_a_surviving_wall() {
        let mut cells = BTreeSet::new();
        let mut regions = vec![];
        let a = Cell([0, 0, 0]);
        let b = Cell([1, 0, 0]);
        edit_room(&mut cells, &mut regions, a, a, false).unwrap();
        edit_room(&mut cells, &mut regions, b, b, false).unwrap();
        let shared = Edge::side(a, 1);
        let exterior = Edge::side(b, 1);
        let mut overrides =
            WallOverrides::from([(shared, WallStyle::Pillar), (exterior, WallStyle::Grate)]);
        edit_room(&mut cells, &mut regions, b, b, true).unwrap();
        prune_connections(&cells, &mut overrides, &mut BTreeSet::new(), &regions);
        assert_eq!(
            overrides,
            WallOverrides::from([(shared, WallStyle::Pillar)])
        );
    }

    #[test]
    fn stairs_in_all_directions_have_landings_and_an_open_upper_floor() {
        for rotation in 0..4 {
            let base = Cell([0, 0, 0]);
            let stair = Stair { base, rotation };
            let mut cells = BTreeSet::from([base]);
            let mut stairs = BTreeSet::new();
            add_stair(&mut cells, &mut stairs, stair, &mut vec![]).unwrap();
            assert_eq!(cells.len(), 4);
            let p = placements(&cells, &WallOverrides::new(), &stairs, &vec![]);
            assert_eq!(
                p.iter().filter(|p| p.asset == "floor_tile_large").count(),
                3
            );
            assert!(!p.iter().any(|p| p.asset == "floor_tile_large"
                && p.position == stair.opening().center().to_array()));
            let step = stair.placement();
            let rotation =
                bevy::prelude::Quat::from_rotation_y(rotation as f32 * std::f32::consts::FRAC_PI_2);
            let top = Vec3::from_array(step.position) + rotation * Vec3::new(0., 4., 0.);
            let bottom = Vec3::from_array(step.position) + rotation * Vec3::new(0., 0., 4.);
            let required = stair.required_cells();
            assert!(top.distance((required[2].center() + required[3].center()) / 2.) < 0.001);
            assert!(bottom.distance((required[0].center() + required[1].center()) / 2.) < 0.001);
        }
    }
    #[test]
    fn erased_landings_prune_stairs_and_restore_the_upper_floor() {
        let stair = Stair {
            base: Cell([0, 0, 0]),
            rotation: 0,
        };
        let mut cells = BTreeSet::from([stair.base]);
        let mut stairs = BTreeSet::new();
        add_stair(&mut cells, &mut stairs, stair, &mut vec![]).unwrap();
        cells.remove(&stair.required_cells()[1]);
        prune_connections(&cells, &mut WallOverrides::new(), &mut stairs, &vec![]);
        assert!(stairs.is_empty());
        assert!(
            generate(&cells)
                .iter()
                .any(|p| p.asset == "floor_tile_large"
                    && p.position == stair.opening().center().to_array())
        );
    }
    #[test]
    fn adjacent_rooms_keep_one_shared_wall_and_accept_a_connecting_door() {
        let a = Cell([0, 0, 0]);
        let b = Cell([1, 0, 0]);
        let mut cells = BTreeSet::new();
        let mut regions = vec![];
        edit_room(&mut cells, &mut regions, a, a, false).unwrap();
        edit_room(&mut cells, &mut regions, b, b, false).unwrap();
        assert_eq!(regions.len(), 2);
        let shared = Edge::side(a, 1);
        assert_eq!(shared, Edge::side(b, 3));
        assert_eq!(boundary(&cells, &regions).len(), 7);
        assert!(boundary(&cells, &regions).contains(&shared));
        let p = placements(&cells, &WallOverrides::new(), &BTreeSet::new(), &regions);
        assert_eq!(p.iter().filter(|p| p.asset == "wall_Tsplit").count(), 2);
        let doors = WallOverrides::from([(shared, WallStyle::Door)]);
        let p = placements(&cells, &doors, &BTreeSet::new(), &regions);
        assert_eq!(p.iter().filter(|p| p.asset == "wall_doorway").count(), 1);
        assert_eq!(p.iter().filter(|p| p.asset == "wall_Tsplit").count(), 0);
        assert_eq!(p.iter().filter(|p| p.asset == "wall").count(), 2);
        assert!(valid_regions(&cells, &regions));
    }

    #[test]
    fn overlap_extends_one_room_without_merging_other_rooms() {
        let mut cells = BTreeSet::new();
        let mut regions = vec![];
        edit_room(
            &mut cells,
            &mut regions,
            Cell([0, 0, 0]),
            Cell([1, 0, 0]),
            false,
        )
        .unwrap();
        edit_room(
            &mut cells,
            &mut regions,
            Cell([2, 0, 0]),
            Cell([2, 0, 0]),
            false,
        )
        .unwrap();
        edit_room(
            &mut cells,
            &mut regions,
            Cell([0, 0, 0]),
            Cell([0, 0, 1]),
            false,
        )
        .unwrap();
        assert_eq!(regions.len(), 2);
        assert!(boundary(&cells, &regions).contains(&Edge::side(Cell([1, 0, 0]), 1)));
        let before = cells.clone();
        assert!(
            edit_room(
                &mut cells,
                &mut regions,
                Cell([0, 0, 0]),
                Cell([2, 0, 0]),
                false
            )
            .is_err()
        );
        assert_eq!(cells, before);
        edit_room(
            &mut cells,
            &mut regions,
            Cell([2, 0, 0]),
            Cell([2, 0, 0]),
            true,
        )
        .unwrap();
        assert_eq!(regions.len(), 1);
        assert!(valid_regions(&cells, &regions));
    }

    #[test]
    fn drag_is_direction_independent_and_bounded() {
        let a = Cell([-2, 3, -1]);
        let b = Cell([1, 3, 2]);
        assert_eq!(rectangle(a, b), rectangle(b, a));
        assert!(rectangle(a, Cell([1000, 3, 1000])).is_none());
        assert!(rectangle(a, Cell([1, 4, 2])).is_none());
    }
}
