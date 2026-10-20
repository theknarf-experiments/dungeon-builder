use super::{Placement, Role};
use crate::pack::{Pack, StairStyleDef};
use crate::walls::WallOverrides;
use bevy::prelude::Vec3;
use std::collections::{BTreeMap, BTreeSet};

/// Width of one floor cell in world units, from the installed pack.
pub fn tile() -> f32 {
    crate::pack::get().grid.tile
}
pub const MAX_DRAG_CELLS: usize = 4096;

/// Integer floor coordinates: x, elevation in world units, z.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Cell(pub [i32; 3]);

impl Cell {
    pub fn from_point(point: Vec3, height: i32) -> Self {
        Self([
            (point.x / tile()).round() as i32,
            height,
            (point.z / tile()).round() as i32,
        ])
    }
    pub fn center(self) -> Vec3 {
        Vec3::new(
            self.0[0] as f32 * tile(),
            self.0[1] as f32,
            self.0[2] as f32 * tile(),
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
        let half = crate::pack::get().half_tile();
        vertex_position(self.vertex)
            + if self.axis == 0 {
                Vec3::X * half
            } else {
                Vec3::Z * half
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

/// A corner of a cell, by compass direction (north is -Z, east is +X). The
/// indices run clockwise seen from above: NE = 0, SE = 1, SW = 2, NW = 3.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Deserialize)]
pub enum Corner {
    NE,
    SE,
    SW,
    NW,
}
impl Corner {
    pub const ALL: [Self; 4] = [Self::NE, Self::SE, Self::SW, Self::NW];
    pub fn index(self) -> u8 {
        self as u8
    }
    /// The two cell sides (see [`Edge::side`]) meeting at this corner.
    pub fn sides(self) -> [u8; 2] {
        match self {
            Self::NE => [0, 1],
            Self::SE => [1, 2],
            Self::SW => [2, 3],
            Self::NW => [3, 0],
        }
    }
    /// Unit direction from the cell centre toward the corner, as (x, z) signs.
    pub fn sign(self) -> (f32, f32) {
        match self {
            Self::NE => (1., -1.),
            Self::SE => (1., 1.),
            Self::SW => (-1., 1.),
            Self::NW => (-1., -1.),
        }
    }
    /// Quarter turns (as placement rotations, each mapping +X to -Z) that move
    /// a piece's corner `base` onto this corner.
    pub fn turns_from(self, base: Corner) -> u8 {
        (base.index() + 4 - self.index()) % 4
    }
    /// World position of this corner of `cell`, at the cell's height.
    pub fn vertex(self, cell: Cell) -> Vec3 {
        let (sx, sz) = self.sign();
        cell.center() + Vec3::new(sx, 0., sz) * crate::pack::get().half_tile()
    }
    /// Protocol name: "ne", "se", "sw" or "nw".
    pub fn name(self) -> &'static str {
        match self {
            Self::NE => "ne",
            Self::SE => "se",
            Self::SW => "sw",
            Self::NW => "nw",
        }
    }
    /// Parses a corner name (`ne`, `north-east`, `NorthEast`, ...); `none` or an
    /// empty string is no corner. `None` means the text is not a corner.
    pub fn parse(text: &str) -> Option<Option<Corner>> {
        match crate::pack::normalize(text).as_str() {
            "" | "none" => Some(None),
            "ne" | "northeast" => Some(Some(Self::NE)),
            "se" | "southeast" => Some(Some(Self::SE)),
            "sw" | "southwest" => Some(Some(Self::SW)),
            "nw" | "northwest" => Some(Some(Self::NW)),
            _ => None,
        }
    }
    /// The two edges of `cell` meeting at this corner.
    pub fn edges(self, cell: Cell) -> [Edge; 2] {
        self.sides().map(|side| Edge::side(cell, side))
    }
    /// The cells across this corner's two edges, then the diagonal neighbour.
    pub fn neighbours(self, Cell([x, y, z]): Cell) -> [Cell; 3] {
        let (sx, sz) = self.sign();
        let (dx, dz) = (sx as i32, sz as i32);
        [
            Cell([x + dx, y, z]),
            Cell([x, y, z + dz]),
            Cell([x + dx, y, z + dz]),
        ]
    }
}

/// A stair style: an index into the pack's `stairs.styles`. Style 0 is the default.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct StairStyle(pub u16);

impl StairStyle {
    pub const DEFAULT: Self = Self(0);

    /// Number of styles in the installed pack.
    pub fn count() -> usize {
        crate::pack::get().stair_styles().len()
    }
    /// Every style in editor order, starting with [`StairStyle::DEFAULT`].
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
    pub fn def(self) -> &'static StairStyleDef {
        let styles = crate::pack::get().stair_styles();
        styles.get(self.0 as usize).unwrap_or_else(|| {
            panic!(
                "stair style {} out of range for {} pack styles",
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
}

/// The stair style named `id` in the installed pack; panics on an unknown id.
#[cfg(test)]
pub fn stair_style(id: &str) -> StairStyle {
    StairStyle::named(id).unwrap_or_else(|| panic!("unknown stair style {id}"))
}

/// A stair rising one `floor_step` from `base`, the cell at its high end, over
/// its style's `length` cells. Rotation zero ascends toward -Z.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Stair {
    pub base: Cell,
    pub rotation: u8,
    /// Kept last so stairs of one style keep their order.
    pub style: StairStyle,
}
impl Stair {
    /// A stair of the default style.
    pub fn new(base: Cell, rotation: u8) -> Self {
        Self {
            base,
            rotation,
            style: StairStyle::DEFAULT,
        }
    }
    pub fn direction(self) -> [i32; 2] {
        match self.rotation % 4 {
            0 => [0, -1],
            1 => [-1, 0],
            2 => [0, 1],
            _ => [1, 0],
        }
    }
    fn def(self) -> &'static StairStyleDef {
        self.style.def()
    }
    /// `cell` moved `steps` cells along the ascent.
    fn along(self, Cell([x, y, z]): Cell, steps: i32) -> Cell {
        let [dx, dz] = self.direction();
        Cell([x + dx * steps, y, z + dz * steps])
    }
    /// The cells the stair stands on, from the base (high end) to the low end.
    pub fn footprint(self) -> Vec<Cell> {
        (0..self.def().length as i32)
            .map(|i| self.along(self.base, -i))
            .collect()
    }
    /// The floor cell in front of the stair's low end.
    pub fn lower_landing(self) -> Cell {
        self.along(self.base, -(self.def().length as i32))
    }
    /// The floor cell one storey up, beyond the stair's high end.
    pub fn upper_landing(self) -> Cell {
        let Cell([x, y, z]) = self.along(self.base, 1);
        Cell([x, y + crate::pack::get().grid.floor_step, z])
    }
    /// The cell under the upper landing, on the stair's own storey.
    pub fn high_lower(self) -> Cell {
        self.along(self.base, 1)
    }
    /// The cell above the base, left without floor so the stair can reach up.
    pub fn opening(self) -> Cell {
        let Cell([x, y, z]) = self.base;
        Cell([x, y + crate::pack::get().grid.floor_step, z])
    }
    /// The cells beside the footprint that a style with `clear_sides` overhangs.
    pub fn sides(self) -> Vec<Cell> {
        if !self.def().clear_sides {
            return vec![];
        }
        let [dx, dz] = self.direction();
        self.footprint()
            .into_iter()
            .flat_map(|Cell([x, y, z])| [Cell([x - dz, y, z + dx]), Cell([x + dz, y, z - dx])])
            .collect()
    }
    /// The cells one storey up beside the opening. A `clear_sides` model rises
    /// through the upper floor over them as well as over the opening, so they
    /// belong to the stairwell: they get no floor and stay clear of props,
    /// spawn points, cut corners and other stairs.
    pub fn upper_sides(self) -> Vec<Cell> {
        if !self.def().clear_sides {
            return vec![];
        }
        let [dx, dz] = self.direction();
        let Cell([x, y, z]) = self.opening();
        vec![Cell([x - dz, y, z + dx]), Cell([x + dz, y, z - dx])]
    }
    /// Whether the model overhangs its cells but by no more than a wall's half
    /// depth while rising above the upper floor: the walls beside the opening
    /// then stay up to hide the overhang.
    fn walls_beside_opening(self) -> bool {
        let def = self.def();
        let pack = crate::pack::get();
        !def.clear_sides
            && def.width > tile() + 1e-3
            && 2. * def.pick_half_height > pack.grid.floor_step as f32 + 1e-3
    }
    /// Cells beyond the base and the landings: the rest of the footprint and the sides.
    pub fn extras(self) -> Vec<Cell> {
        let mut cells = self.footprint().split_off(1);
        cells.extend(self.sides());
        cells
    }
    /// Every cell the stair needs: base, lower landing, opening and upper
    /// landing, then the [`Stair::extras`].
    pub fn required_cells(self) -> Vec<Cell> {
        let mut cells = vec![
            self.base,
            self.lower_landing(),
            self.opening(),
            self.upper_landing(),
        ];
        cells.extend(self.extras());
        cells
    }
    /// Every cell the stair claims: its [`Stair::required_cells`] and the
    /// [`Stair::upper_sides`] of its stairwell.
    pub fn reserved_cells(self) -> Vec<Cell> {
        let mut cells = self.required_cells();
        cells.extend(self.upper_sides());
        cells
    }
    /// Whether `cell` gets no ordinary floor: the stair covers it or rises through it.
    pub fn replaces_floor(self, cell: Cell) -> bool {
        self.opening() == cell
            || self.footprint().contains(&cell)
            || self.upper_sides().contains(&cell)
    }
    /// Whether `cell` must stay clear of the spawn point.
    pub fn blocks(self, cell: Cell) -> bool {
        self.replaces_floor(cell) || self.sides().contains(&cell)
    }
    /// Model origin: `ascent_offset` from the base centre toward the ascent.
    fn origin(self, ascent_offset: f32) -> Vec3 {
        let [dx, dz] = self.direction();
        self.base.center() + Vec3::new(dx as f32, 0., dz as f32) * ascent_offset
    }
    /// World-space box around the stair model, for picking and prop clearance.
    pub fn world_bounds(self) -> (Vec3, Vec3) {
        let def = self.def();
        let rotation = bevy::prelude::Quat::from_rotation_y(
            self.rotation as f32 * std::f32::consts::FRAC_PI_2,
        );
        let origin = self.origin(def.ascent_offset);
        let w = def.width / 2.;
        let mut min = Vec3::INFINITY;
        let mut max = Vec3::NEG_INFINITY;
        for corner in [
            Vec3::new(-w, 0., 0.),
            Vec3::new(w, 0., 0.),
            Vec3::new(-w, 0., def.run),
            Vec3::new(w, 0., def.run),
        ] {
            let p = origin + rotation * corner;
            min = min.min(p);
            max = max.max(p);
        }
        min.y = origin.y;
        max.y = origin.y + 2. * def.pick_half_height;
        (min, max)
    }
    pub fn placement(self, pack: &Pack) -> Placement {
        let def = &pack.stair_styles()[self.style.0 as usize];
        // The model's high end is local Z=0 and its low end is Z=run.
        placement(
            &def.asset,
            self.origin(def.ascent_offset),
            self.rotation,
            Role::Stair(self.style),
        )
    }
}

/// Whether `a` and `b` belong to one room. With no regions the whole floor plan
/// is one room.
fn same_room(regions: &Regions, a: Cell, b: Cell) -> bool {
    regions.is_empty() || regions.iter().any(|r| r.contains(&a) && r.contains(&b))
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
    if StairStyle::get(stair.style.0 as usize).is_none() {
        return Err(format!("Unknown stair style {}", stair.style.0));
    }
    let required = stair.required_cells();
    if stair.rotation > 3 || required.iter().any(|c| !c.in_bounds()) {
        return Err("Stair connection is outside level bounds".into());
    }
    if stairs.iter().any(|s| s.base == stair.base) {
        return Err(
            "Stairs already exist here; select their floor cells and remove them first".into(),
        );
    }
    // Do not turn an existing stair's landing into another stairwell, and keep
    // the cells a long or wide stair covers out of other connections.
    let extras = stair.extras();
    let reserved = stair.reserved_cells();
    if stairs.iter().any(|s| {
        let theirs = s.required_cells();
        let theirs_reserved = s.reserved_cells();
        theirs.contains(&stair.opening())
            || required.contains(&s.opening())
            || extras.iter().any(|c| theirs.contains(c))
            || s.extras().iter().any(|c| required.contains(c))
            || stair
                .upper_sides()
                .iter()
                .any(|c| theirs_reserved.contains(c))
            || s.upper_sides().iter().any(|c| reserved.contains(c))
    }) {
        return Err("Stairwell overlaps another connection".into());
    }
    let footprint = stair.footprint();
    if footprint[1..]
        .iter()
        .any(|c| !cells.contains(c) || !same_room(regions, stair.base, *c))
    {
        return Err("Long stairs need room floor behind their base cell".into());
    }
    if stair
        .sides()
        .iter()
        .any(|c| !cells.contains(c) || !same_room(regions, stair.base, *c))
    {
        return Err("Wide stairs need room floor on both sides in the same room".into());
    }
    normalize_regions(cells, regions);
    let lower_region = regions
        .iter()
        .position(|r| r.contains(&stair.base))
        .ok_or("Stair base is not in a room")?;
    let lower = stair.lower_landing();
    if !cells.contains(&lower) {
        regions[lower_region].insert(lower);
    }
    let (opening, upper) = (stair.opening(), stair.upper_landing());
    let upper_region = regions
        .iter()
        .position(|r| r.contains(&opening) || r.contains(&upper));
    let upper_region = upper_region.unwrap_or_else(|| {
        regions.push(BTreeSet::new());
        regions.len() - 1
    });
    for cell in [opening, upper] {
        if !cells.contains(&cell) {
            regions[upper_region].insert(cell);
        }
    }
    cells.extend(required);
    stairs.insert(stair);
    Ok(())
}

/// Drops stairs that lost a cell they need and wall overrides on edges that no
/// longer carry a wall. `cut` lists edges opened by cut floor corners.
pub fn prune_connections(
    cells: &BTreeSet<Cell>,
    overrides: &mut WallOverrides,
    stairs: &mut BTreeSet<Stair>,
    regions: &Regions,
    cut: &BTreeSet<Edge>,
) {
    stairs.retain(|stair| {
        stair.required_cells().iter().all(|c| cells.contains(c))
            && stair
                .extras()
                .iter()
                .all(|c| same_room(regions, stair.base, *c))
    });
    let walls = wall_edges(cells, regions, stairs);
    overrides.retain(|edge, _| walls.contains(edge) && !cut.contains(edge));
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
    let half = crate::pack::get().half_tile();
    Vec3::new(x as f32 * tile() - half, y as f32, z as f32 * tile() - half)
}
fn placement(asset: &str, position: Vec3, rotation: u8, role: Role) -> Placement {
    Placement {
        asset: asset.into(),
        position: position.to_array(),
        rotation: rotation as f32,
        scale: 1.,
        role,
        floor: position.y,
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
    // A slightly wider model rises through the upper floor at the opening's
    // sides; walls there hide that overhang. Another stair's opening still wins.
    for stair in stairs.iter().filter(|s| s.walls_beside_opening()) {
        let opening = stair.opening();
        let [dx, dz] = stair.direction();
        let Cell([x, y, z]) = opening;
        for side in [Cell([x - dz, y, z + dx]), Cell([x + dz, y, z - dx])] {
            let middle = (opening.center() + side.center()) / 2.;
            edges.insert(Edge::nearest(middle, y));
        }
    }
    for stair in stairs {
        let footprint = stair.footprint();
        let low = footprint[footprint.len() - 1];
        let opening = stair.opening();
        // Open the lower wall at the high end too: its cap otherwise catches the
        // capsule before the character's feet reach the upper landing.
        let mut open = vec![
            (low, stair.lower_landing()),
            (stair.base, stair.high_lower()),
            (opening, stair.upper_landing()),
        ];
        let [dx, dz] = stair.direction();
        let Cell([x, y, z]) = opening;
        // A longer stair passes under the opening's low edge, where a wall
        // would stand in the climber's way.
        if footprint.len() > 1 {
            open.push((opening, Cell([x - dx, y, z - dz])));
        }
        // A model wider than its cell reaches over the opening's neighbours, so
        // no wall or railing may stand across its top.
        if stair.def().clear_sides {
            open.push((opening, Cell([x - dz, y, z + dx])));
            open.push((opening, Cell([x + dz, y, z - dx])));
        }

        for (a, b) in open {
            let middle = (a.center() + b.center()) / 2.;
            edges.remove(&Edge::nearest(middle, a.0[1]));
        }
    }
    edges
}

/// Each junction spans half of its incident edges, matching the pack's 2-unit arms.
/// Converted wall sections span a full edge, omitting both junction arms.
/// The editor goes through [`crate::floors::placements`]; tests use this directly.
#[cfg(test)]
pub fn placements(
    cells: &BTreeSet<Cell>,
    overrides: &WallOverrides,
    stairs: &BTreeSet<Stair>,
    regions: &Regions,
) -> Vec<Placement> {
    placements_with(
        crate::pack::get(),
        cells,
        overrides,
        stairs,
        regions,
        &BTreeSet::new(),
    )
}

/// [`placements`] with the junction and stair models of `pack`. Geometry still
/// follows the installed global pack's grid. Edges in `cut` (opened by cut
/// floor corners) carry no wall at all.
pub(crate) fn placements_with(
    pack: &Pack,
    cells: &BTreeSet<Cell>,
    overrides: &WallOverrides,
    stairs: &BTreeSet<Stair>,
    regions: &Regions,
    cut: &BTreeSet<Edge>,
) -> Vec<Placement> {
    let mut objects = Vec::new();
    let edges: BTreeSet<Edge> = wall_edges(cells, regions, stairs)
        .into_iter()
        .filter(|edge| !cut.contains(edge))
        .collect();
    match (&pack.walls.junctions, &pack.walls.sides) {
        (Some(junctions), _) => {
            let plain = edges.iter().filter(|edge| !overrides.contains_key(edge));
            junction_placements(junctions, plain, &mut objects);
            objects.extend(
                overrides
                    .iter()
                    .filter(|(edge, style)| {
                        edges.contains(edge) && !pack.walls.styles[style.0 as usize].open
                    })
                    .map(|(edge, style)| {
                        placement(
                            &pack.walls.styles[style.0 as usize].asset,
                            edge.center(),
                            if edge.axis == 0 { 0 } else { 1 },
                            Role::WallSection {
                                edge: *edge,
                                style: *style,
                            },
                        )
                    }),
            );
        }
        (None, Some(sides)) => side_placements(pack, sides, cells, &edges, overrides, &mut objects),
        (None, None) => unreachable!("pack validation requires a wall layout"),
    }
    objects.extend(stairs.iter().map(|s| s.placement(pack)));
    objects
}

/// Junction models on the vertices where plain wall edges meet.
fn junction_placements<'a>(
    j: &crate::pack::Junctions,
    plain: impl Iterator<Item = &'a Edge>,
    objects: &mut Vec<Placement>,
) {
    let mut junctions: BTreeMap<Cell, u8> = BTreeMap::new();
    for edge in plain {
        let [a, b] = edge.ends();
        let (forward, backward) = if edge.axis == 0 { (1, 4) } else { (2, 8) };
        *junctions.entry(a).or_default() |= forward;
        *junctions.entry(b).or_default() |= backward;
    }
    // Bits are +X, +Z, -X, -Z. A positive Y quarter-turn maps +X to -Z.
    for (vertex, mask) in junctions {
        let def = match mask.count_ones() {
            1 => &j.end,
            2 if mask == 5 || mask == 10 => &j.straight,
            2 => &j.corner,
            3 => &j.tee,
            _ => &j.cross,
        };
        let rotation = (0..4)
            .find(|&r| rotate_mask(def.base_mask, r) == mask)
            .expect("junction base_mask cannot reach mask");
        objects.push(placement(
            &def.asset,
            vertex_position(vertex),
            rotation,
            Role::Wall,
        ));
    }
}

/// The cell a wall edge's cell-side models stand on, and the edge's side of
/// it: the room cell beside the edge, or the one with the larger coordinate
/// when the edge parts two rooms.
pub(crate) fn edge_owner(cells: &BTreeSet<Cell>, edge: Edge) -> (Cell, u8) {
    let [low, high] = edge.adjacent();
    let (low_side, high_side) = if edge.axis == 0 { (2, 0) } else { (1, 3) };
    if cells.contains(&high) || !cells.contains(&low) {
        (high, high_side)
    } else {
        (low, low_side)
    }
}

/// Placement rotation turning a cell-side model from the north side onto `side`.
fn side_rotation(side: u8) -> u8 {
    (4 - side % 4) % 4
}

/// Cell-side models along the wall edges. Where two of a cell's sides meet
/// with one style that has an inner corner model, that corner replaces both;
/// around a cell outside the room that two room cells wall off on adjacent
/// sides with one style, an outer corner does. The rest get the style's own
/// section (or the plain straight).
fn side_placements(
    pack: &Pack,
    sides: &crate::pack::Sides,
    cells: &BTreeSet<Cell>,
    edges: &BTreeSet<Edge>,
    overrides: &WallOverrides,
    objects: &mut Vec<Placement>,
) {
    use crate::walls::WallStyle;
    let style_of = |edge: &Edge| overrides.get(edge).copied().unwrap_or(WallStyle::PLAIN);
    let corners = |style: WallStyle| {
        if style == WallStyle::PLAIN {
            (sides.inner_corner.as_ref(), sides.outer_corner.as_ref())
        } else {
            let def = &pack.walls.styles[style.0 as usize];
            (def.inner_corner.as_ref(), def.outer_corner.as_ref())
        }
    };
    let mut walled: BTreeMap<Cell, [Option<WallStyle>; 4]> = BTreeMap::new();
    for edge in edges {
        let style = style_of(edge);
        if pack.walls.styles[style.0 as usize].open {
            continue;
        }
        let (owner, side) = edge_owner(cells, *edge);
        walled.entry(owner).or_default()[side as usize] = Some(style);
    }
    // Pair a cell's walled sides at its corners, taking each side once. Two
    // sides pair when their styles name the same corner `model`, so styles of
    // one family share their corners.
    fn pair<'a>(
        walled: &mut [Option<crate::walls::WallStyle>; 4],
        model: impl Fn(crate::walls::WallStyle) -> Option<&'a String>,
    ) -> Vec<(Corner, &'a String)> {
        Corner::ALL
            .into_iter()
            .filter_map(|corner| {
                let [a, b] = corner.sides().map(usize::from);
                let asset = model(walled[a]?)?;
                if model(walled[b]?) != Some(asset) {
                    return None;
                }
                walled[a] = None;
                walled[b] = None;
                Some((corner, asset))
            })
            .collect()
    }
    let corner_rotation = |corner: Corner| corner.turns_from(Corner::NW);
    for (cell, walled) in walled.iter_mut() {
        for (corner, asset) in pair(walled, |s| corners(s).0) {
            objects.push(placement(
                asset,
                cell.center(),
                corner_rotation(corner),
                Role::Wall,
            ));
        }
    }
    let mut straights: BTreeMap<Edge, crate::walls::WallStyle> = walled
        .iter()
        .flat_map(|(cell, walled)| {
            (0..4).filter_map(|side| Some((Edge::side(*cell, side), walled[side as usize]?)))
        })
        .collect();
    let outside: BTreeSet<Cell> = straights
        .keys()
        .flat_map(|edge| edge.adjacent())
        .filter(|cell| !cells.contains(cell))
        .collect();
    for cell in outside {
        let mut walled = [0, 1, 2, 3].map(|side| straights.get(&Edge::side(cell, side)).copied());
        for (corner, asset) in pair(&mut walled, |s| corners(s).1) {
            for edge in corner.edges(cell) {
                straights.remove(&edge);
            }
            objects.push(placement(
                asset,
                cell.center(),
                corner_rotation(corner),
                Role::Wall,
            ));
        }
    }
    for (edge, style) in straights {
        let (owner, side) = edge_owner(cells, edge);
        let (asset, role) = if style == WallStyle::PLAIN {
            (&sides.straight, Role::Wall)
        } else {
            (
                &pack.walls.styles[style.0 as usize].asset,
                Role::WallSection { edge, style },
            )
        };
        objects.push(placement(asset, owner.center(), side_rotation(side), role));
    }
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
    /// Cells that receive floor models; floor output is owned by `floors::placements`.
    fn floor_cells(cells: &BTreeSet<Cell>, stairs: &BTreeSet<Stair>) -> BTreeSet<Cell> {
        let level = crate::Snapshot {
            layers: Default::default(),
            spawn: None,
            rooms: cells.clone(),
            regions: vec![],
            walls: WallOverrides::new(),
            stairs: stairs.clone(),
            floors: crate::floors::Overrides::new(),
            props: vec![],
        };
        crate::floors::placements(&level)
            .iter()
            .filter(|p| p.role == Role::Floor)
            .map(|p| Cell::from_point(Vec3::from_array(p.position), p.position[1] as i32))
            .collect()
    }
    #[test]
    fn rectangle_uses_pack_corners_and_covers_only_perimeter() {
        let cells = rectangle(Cell([0, 0, 0]), Cell([2, 0, 1]))
            .unwrap()
            .into_iter()
            .collect();
        let p = generate(&cells);
        assert_eq!(floor_cells(&cells, &BTreeSet::new()), cells);
        assert!(!p.iter().any(|p| p.role == Role::Floor));
        assert_eq!(boundary(&cells, &vec![]).len(), 10);
        assert_eq!(p.iter().filter(|p| p.asset == "wall_corner").count(), 4);
        assert_eq!(p.iter().filter(|p| p.asset == "wall").count(), 6);
        assert_eq!(
            p.iter()
                .filter(|p| p.asset == "wall_corner")
                .map(|p| p.rotation as u8)
                .collect::<BTreeSet<_>>(),
            BTreeSet::from([0, 1, 2, 3])
        );
    }
    #[test]
    fn junction_table_drives_assets() {
        let text = std::fs::read_to_string(crate::pack::test_manifest())
            .unwrap()
            .replace("asset: \"wall_half\"", "asset: \"j_end\"")
            .replace("asset: \"wall\"", "asset: \"j_straight\"")
            .replace(
                "asset: \"wall_corner\", base_mask: 0b0110",
                "asset: \"j_corner\", base_mask: 0b0011",
            )
            .replace("asset: \"wall_Tsplit\"", "asset: \"j_tee\"")
            .replace("asset: \"wall_crossing\"", "asset: \"j_cross\"");
        for name in ["j_end", "j_straight", "j_corner", "j_tee", "j_cross"] {
            assert!(text.contains(name), "{name}");
        }
        let fixture = Pack::parse(&text, std::path::PathBuf::new()).unwrap();
        let cells: BTreeSet<_> = rectangle(Cell([0, 0, 0]), Cell([2, 0, 2]))
            .unwrap()
            .into_iter()
            .collect();
        let none = (WallOverrides::new(), BTreeSet::new(), vec![]);
        let p = placements_with(
            &fixture,
            &cells,
            &none.0,
            &none.1,
            &none.2,
            &BTreeSet::new(),
        );
        let kaykit = placements(&cells, &none.0, &none.1, &none.2);
        assert_eq!(p.iter().filter(|p| p.asset == "j_corner").count(), 4);
        assert_eq!(p.iter().filter(|p| p.asset == "j_straight").count(), 8);
        assert_eq!(p.len(), kaykit.len());
        // Turning the fixture base 0b0011 by `shift` gives KayKit's base 0b0110,
        // so each fixture corner is turned `shift` more than KayKit's.
        let shift = (0..4).find(|&r| rotate_mask(0b0011, r) == 0b0110).unwrap();
        assert_eq!(shift, 3);
        for (fixture, kaykit) in p.iter().zip(&kaykit) {
            assert_eq!(fixture.role, kaykit.role);
            if kaykit.asset == "wall_corner" {
                assert_eq!(fixture.asset, "j_corner");
                assert_eq!(fixture.rotation, (kaykit.rotation + shift as f32) % 4.);
            } else {
                assert_eq!(fixture.rotation, kaykit.rotation);
            }
        }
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
            &WallOverrides::from([(door, crate::walls::style("Door"))]),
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
        for style in WallStyle::all().filter(|s| *s != WallStyle::PLAIN) {
            let mut overrides = WallOverrides::new();
            crate::walls::set_style(&mut overrides, edge, style);
            let p = placements(&cells, &overrides, &BTreeSet::new(), &vec![]);
            let sections = p
                .iter()
                .filter(|p| matches!(p.role, Role::WallSection { .. }))
                .count();
            assert_eq!(sections, if style.is_open() { 0 } else { 1 });
            if !style.is_open() {
                assert_eq!(p.iter().filter(|p| p.asset == style.asset()).count(), 1);
            }
            assert_eq!(p.iter().filter(|p| p.asset == "wall_half").count(), 2);
            assert_eq!(p.iter().filter(|p| p.asset == "wall_corner").count(), 2);
            crate::walls::set_style(&mut overrides, edge, WallStyle::PLAIN);
            assert_eq!(
                placements(&cells, &overrides, &BTreeSet::new(), &vec![]),
                original
            );
        }
    }

    #[test]
    fn open_sections_leave_a_gap_that_keeps_its_junction_arms_closed() {
        let cells: BTreeSet<_> = rectangle(Cell([0, 0, 0]), Cell([1, 0, 0]))
            .unwrap()
            .into_iter()
            .collect();
        let overrides =
            WallOverrides::from([(Edge::side(Cell([0, 0, 0]), 2), crate::walls::style("Open"))]);
        let p = placements(&cells, &overrides, &BTreeSet::new(), &vec![]);
        assert!(!p.iter().any(|p| matches!(p.role, Role::WallSection { .. })));
        assert!(p.iter().all(|p| !p.asset.is_empty()));
        // The opened edge still ends its neighbours with end pieces instead of corners.
        assert_eq!(p.iter().filter(|p| p.asset == "wall_half").count(), 2);
        assert_eq!(p.iter().filter(|p| p.asset == "wall_corner").count(), 3);
    }
    #[test]
    fn cut_edges_end_their_neighbours_with_half_walls() {
        let cells: BTreeSet<_> = rectangle(Cell([0, 0, 0]), Cell([2, 0, 1]))
            .unwrap()
            .into_iter()
            .collect();
        let cell = Cell([2, 0, 0]);
        let cut = BTreeSet::from(Corner::NE.edges(cell));
        let p = placements_with(
            crate::pack::get(),
            &cells,
            &WallOverrides::new(),
            &BTreeSet::new(),
            &vec![],
            &cut,
        );
        let vertex = vertex_position(Cell([3, 0, 0]));
        assert!(
            !p.iter()
                .any(|p| Vec3::from_array(p.position).distance(vertex) < 1e-4),
            "a junction stands at the cut vertex"
        );
        assert_eq!(p.iter().filter(|p| p.asset == "wall_corner").count(), 3);
        assert_eq!(p.iter().filter(|p| p.asset == "wall_half").count(), 2);
        // The far ends of the two opened edges.
        for end in [Cell([2, 0, 0]), Cell([3, 0, 1])] {
            let at = vertex_position(end);
            let here: Vec<_> = p
                .iter()
                .filter(|p| Vec3::from_array(p.position).distance(at) < 1e-4)
                .collect();
            assert_eq!(here.len(), 1, "{end:?}");
            assert_eq!(here[0].asset, "wall_half", "{end:?}");
        }
        // Overrides on a cut edge are pruned.
        let mut overrides =
            WallOverrides::from([(Edge::side(cell, 1), crate::walls::style("Door"))]);
        prune_connections(&cells, &mut overrides, &mut BTreeSet::new(), &vec![], &cut);
        assert!(overrides.is_empty());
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
        let mut overrides = WallOverrides::from([
            (shared, crate::walls::style("Pillar")),
            (exterior, crate::walls::style("Grate")),
        ]);
        edit_room(&mut cells, &mut regions, b, b, true).unwrap();
        prune_connections(
            &cells,
            &mut overrides,
            &mut BTreeSet::new(),
            &regions,
            &BTreeSet::new(),
        );
        assert_eq!(
            overrides,
            WallOverrides::from([(shared, crate::walls::style("Pillar"))])
        );
    }

    #[test]
    fn stairs_in_all_directions_have_landings_and_an_open_upper_floor() {
        for rotation in 0..4 {
            let base = Cell([0, 0, 0]);
            let stair = Stair::new(base, rotation);
            let mut cells = BTreeSet::from([base]);
            let mut stairs = BTreeSet::new();
            add_stair(&mut cells, &mut stairs, stair, &mut vec![]).unwrap();
            assert_eq!(cells.len(), 4);
            let p = placements(&cells, &WallOverrides::new(), &stairs, &vec![]);
            assert!(!p.iter().any(|p| p.role == Role::Floor));
            let floors = floor_cells(&cells, &stairs);
            assert_eq!(floors.len(), 3);
            assert!(!floors.contains(&stair.opening()));
            let step = stair.placement(crate::pack::get());
            let rotation =
                bevy::prelude::Quat::from_rotation_y(rotation as f32 * std::f32::consts::FRAC_PI_2);
            let top = Vec3::from_array(step.position) + rotation * Vec3::new(0., 4., 0.);
            let bottom = Vec3::from_array(step.position) + rotation * Vec3::new(0., 0., 4.);
            let required = stair.required_cells();
            assert!(top.distance((required[2].center() + required[3].center()) / 2.) < 0.001);
            assert!(bottom.distance((required[0].center() + required[1].center()) / 2.) < 0.001);
        }
    }
    /// A room covering every cell `stair` stands on or beside, plus its lower landing.
    fn room_for(stair: Stair) -> BTreeSet<Cell> {
        let mut cells: Vec<_> = stair.footprint();
        cells.extend(stair.sides());
        cells.push(stair.lower_landing());
        let (min_x, max_x) = cells.iter().fold((i32::MAX, i32::MIN), |(a, b), c| {
            (a.min(c.0[0]), b.max(c.0[0]))
        });
        let (min_z, max_z) = cells.iter().fold((i32::MAX, i32::MIN), |(a, b), c| {
            (a.min(c.0[2]), b.max(c.0[2]))
        });
        let y = stair.base.0[1];
        rectangle(Cell([min_x, y, min_z]), Cell([max_x, y, max_z]))
            .unwrap()
            .into_iter()
            .collect()
    }

    #[test]
    fn every_style_meets_its_landings_in_every_direction() {
        let tile = tile();
        for style in StairStyle::all() {
            for rotation in 0..4 {
                let stair = Stair {
                    style,
                    ..Stair::new(Cell([0, 0, 0]), rotation)
                };
                let mut cells = room_for(stair);
                let mut stairs = BTreeSet::new();
                add_stair(&mut cells, &mut stairs, stair, &mut vec![])
                    .unwrap_or_else(|e| panic!("{}: {e}", style.id()));
                let p = stair.placement(crate::pack::get());
                assert_eq!(p.role, Role::Stair(style));
                assert_eq!(p.asset, style.def().asset);
                let turn = bevy::prelude::Quat::from_rotation_y(
                    rotation as f32 * std::f32::consts::FRAC_PI_2,
                );
                let [dx, dz] = stair.direction();
                let dir = Vec3::new(dx as f32, 0., dz as f32);
                let origin = Vec3::from_array(p.position);
                // The high end meets the base's high edge one storey up; the low
                // end lies `run` behind it on the base storey.
                let edge = stair.base.center() + dir * tile / 2.;
                let top = origin + turn * Vec3::new(0., 4., 0.);
                let bottom = origin + turn * Vec3::new(0., 0., style.def().run);
                assert!(top.distance(edge + Vec3::Y * 4.) < 0.001, "{}", style.id());
                assert!(
                    bottom.distance(edge - dir * style.def().run) < 0.001,
                    "{}",
                    style.id()
                );
                let (min, max) = stair.world_bounds();
                let size = max - min;
                let (across, along) = if rotation % 2 == 0 {
                    (size.x, size.z)
                } else {
                    (size.z, size.x)
                };
                assert!((along - style.def().run).abs() < 0.001, "{}", style.id());
                assert!((across - style.def().width).abs() < 0.001, "{}", style.id());
                // The model reaches every footprint cell's centre.
                for cell in stair.footprint() {
                    let c = cell.center();
                    let inside = |v: f32, lo: f32, hi: f32| v >= lo - 0.001 && v <= hi + 0.001;
                    assert!(inside(c.x, min.x, max.x) && inside(c.z, min.z, max.z));
                }
                assert!(!floor_cells(&cells, &stairs).contains(&stair.opening()));
            }
        }
    }

    #[test]
    fn narrow_stairs_keep_their_bounds_and_cells() {
        let stair = Stair::new(Cell([2, 0, 3]), 1);
        assert_eq!(stair.footprint(), vec![stair.base]);
        assert!(stair.extras().is_empty());
        assert_eq!(
            stair.required_cells(),
            vec![
                Cell([2, 0, 3]),
                Cell([3, 0, 3]),
                Cell([2, 4, 3]),
                Cell([1, 4, 3])
            ]
        );
        let (min, max) = stair.world_bounds();
        let c = stair.base.center();
        assert!(min.distance(c + Vec3::new(-2., 0., -2.)) < 1e-5, "{min}");
        assert!(max.distance(c + Vec3::new(2., 5.1, 2.)) < 1e-5, "{max}");
    }

    #[test]
    fn long_stairs_need_their_second_cell_and_land_behind_it() {
        let long = stair_style("Long");
        let stair = Stair {
            style: long,
            ..Stair::new(Cell([0, 0, 0]), 0)
        };
        assert_eq!(stair.footprint(), vec![Cell([0, 0, 0]), Cell([0, 0, 1])]);
        assert_eq!(stair.lower_landing(), Cell([0, 0, 2]));
        let mut cells = BTreeSet::from([stair.base]);
        let mut stairs = BTreeSet::new();
        assert_eq!(
            add_stair(&mut cells, &mut stairs, stair, &mut vec![]),
            Err("Long stairs need room floor behind their base cell".into())
        );
        assert_eq!(cells.len(), 1);
        // A second cell in another room does not count.
        let mut cells = BTreeSet::new();
        let mut regions = vec![];
        edit_room(&mut cells, &mut regions, stair.base, stair.base, false).unwrap();
        let behind = Cell([0, 0, 1]);
        edit_room(&mut cells, &mut regions, behind, behind, false).unwrap();
        assert!(add_stair(&mut cells, &mut stairs, stair, &mut regions).is_err());
        let mut cells = BTreeSet::from([stair.base, behind]);
        add_stair(&mut cells, &mut stairs, stair, &mut vec![]).unwrap();
        assert!(cells.contains(&Cell([0, 0, 2])));
        assert_eq!(cells.len(), 5);
        // The low end opens onto the landing behind the second cell, not the first.
        let edges = wall_edges(&cells, &vec![], &stairs);
        assert!(!edges.contains(&Edge::side(Cell([0, 0, 1]), 2)));
        assert!(!edges.contains(&Edge::side(Cell([0, 0, 0]), 0)));
        assert!(!edges.contains(&Edge::side(stair.opening(), 0)));
        // The stair passes under the opening's low edge, so no wall stands there.
        assert!(!edges.contains(&Edge::side(stair.opening(), 2)));
        assert!(edges.contains(&Edge::side(stair.opening(), 1)));
        let floors = floor_cells(&cells, &stairs);
        assert!(!floors.contains(&stair.opening()));
        // Erasing the second cell prunes the stair.
        cells.remove(&behind);
        prune_connections(
            &cells,
            &mut WallOverrides::new(),
            &mut stairs,
            &vec![],
            &BTreeSet::new(),
        );
        assert!(stairs.is_empty());
    }

    #[test]
    fn wide_stairs_need_both_sides_in_their_room_and_open_the_upper_sides() {
        let wide = stair_style("Wide");
        let stair = Stair {
            style: wide,
            ..Stair::new(Cell([1, 0, 1]), 0)
        };
        assert_eq!(
            BTreeSet::from_iter(stair.sides()),
            BTreeSet::from([Cell([0, 0, 1]), Cell([2, 0, 1])])
        );
        let wide_error = Err("Wide stairs need room floor on both sides in the same room".into());
        // Missing a side cell.
        let mut cells: BTreeSet<_> = rectangle(Cell([1, 0, 1]), Cell([2, 0, 2]))
            .unwrap()
            .into_iter()
            .collect();
        let mut stairs = BTreeSet::new();
        assert_eq!(
            add_stair(&mut cells, &mut stairs, stair, &mut vec![]),
            wide_error
        );
        // A side cell across a room boundary.
        let mut cells = BTreeSet::new();
        let mut regions = vec![];
        edit_room(
            &mut cells,
            &mut regions,
            Cell([1, 0, 0]),
            Cell([2, 0, 2]),
            false,
        )
        .unwrap();
        edit_room(
            &mut cells,
            &mut regions,
            Cell([0, 0, 0]),
            Cell([0, 0, 2]),
            false,
        )
        .unwrap();
        assert_eq!(
            add_stair(&mut cells, &mut stairs, stair, &mut regions),
            wide_error
        );
        // Inside one room it fits, and no wall stands across its top.
        let mut cells: BTreeSet<_> = rectangle(Cell([0, 0, 0]), Cell([2, 0, 2]))
            .unwrap()
            .into_iter()
            .collect();
        add_stair(&mut cells, &mut stairs, stair, &mut vec![]).unwrap();
        let edges = wall_edges(&cells, &vec![], &stairs);
        assert!(!edges.contains(&Edge::side(stair.opening(), 1)));
        assert!(!edges.contains(&Edge::side(stair.opening(), 3)));
        // A narrow stair keeps those edges.
        let narrow: BTreeSet<_> = [Stair::new(stair.base, 0)].into();
        let edges = wall_edges(&cells, &vec![], &narrow);
        assert!(edges.contains(&Edge::side(stair.opening(), 1)));
        // Erasing a side cell prunes the stair.
        cells.remove(&Cell([2, 0, 1]));
        prune_connections(
            &cells,
            &mut WallOverrides::new(),
            &mut stairs,
            &vec![],
            &BTreeSet::new(),
        );
        assert!(stairs.is_empty());
    }

    #[test]
    fn wider_stairs_keep_the_upper_floor_beside_their_opening_clear() {
        // Ground and upper rooms 3 wide, with the stair in the middle column.
        let level = |stair: Stair| {
            let mut cells: BTreeSet<_> = rectangle(Cell([0, 0, 0]), Cell([2, 0, 2]))
                .unwrap()
                .into_iter()
                .chain(rectangle(Cell([0, 4, 0]), Cell([2, 4, 1])).unwrap())
                .collect();
            let mut regions = vec![];
            normalize_regions(&cells, &mut regions);
            let mut stairs = BTreeSet::new();
            add_stair(&mut cells, &mut stairs, stair, &mut regions).unwrap();
            (cells, regions, stairs)
        };
        let base = Cell([1, 0, 1]);
        let beside = [Cell([0, 4, 1]), Cell([2, 4, 1])];
        let side_edges = [
            Edge::side(Cell([1, 4, 1]), 1),
            Edge::side(Cell([1, 4, 1]), 3),
        ];

        // Wide: the upper cells beside the opening join the stairwell.
        let wide = Stair {
            style: stair_style("Wide"),
            ..Stair::new(base, 0)
        };
        assert_eq!(
            BTreeSet::from_iter(wide.upper_sides()),
            BTreeSet::from(beside)
        );
        for cell in beside {
            assert!(wide.replaces_floor(cell) && wide.blocks(cell), "{cell:?}");
            assert!(wide.reserved_cells().contains(&cell));
            assert!(!wide.required_cells().contains(&cell));
        }
        let (cells, regions, stairs) = level(wide);
        let edges = wall_edges(&cells, &regions, &stairs);
        assert!(side_edges.iter().all(|e| !edges.contains(e)));

        // Stone and Long overhang by half a unit: walls beside the opening hide it.
        for id in ["Stone", "Long"] {
            let stair = Stair {
                style: stair_style(id),
                ..Stair::new(base, 0)
            };
            assert!(stair.upper_sides().is_empty(), "{id}");
            assert!(beside.iter().all(|c| !stair.replaces_floor(*c)), "{id}");
            let (cells, regions, stairs) = level(stair);
            let edges = wall_edges(&cells, &regions, &stairs);
            assert!(side_edges.iter().all(|e| edges.contains(e)), "{id}");
        }
        // Narrow, Wood and Walled stay below the upper floor or inside their cell.
        for id in ["Narrow", "Wood", "Walled"] {
            let stair = Stair {
                style: stair_style(id),
                ..Stair::new(base, 0)
            };
            let (cells, regions, stairs) = level(stair);
            let edges = wall_edges(&cells, &regions, &stairs);
            assert!(side_edges.iter().all(|e| !edges.contains(e)), "{id}");
        }

        // Another stair may not stand in the wide stairwell or use it as a landing.
        let (mut cells, mut regions, mut stairs) = level(wide);
        let error = Err("Stairwell overlaps another connection".into());
        let upstairs = Stair::new(Cell([0, 4, 1]), 0);
        assert_eq!(
            add_stair(&mut cells, &mut stairs, upstairs, &mut regions),
            error
        );
        let landing_beside = Stair::new(Cell([2, 4, 0]), 0);
        assert_eq!(landing_beside.lower_landing(), Cell([2, 4, 1]));
        assert_eq!(
            add_stair(&mut cells, &mut stairs, landing_beside, &mut regions),
            error
        );
        assert_eq!(stairs.len(), 1);
    }

    #[test]
    fn extra_stair_cells_conflict_with_other_stairs() {
        let mut cells: BTreeSet<_> = rectangle(Cell([0, 0, 0]), Cell([3, 0, 3]))
            .unwrap()
            .into_iter()
            .collect();
        let mut stairs = BTreeSet::new();
        let long = Stair {
            style: stair_style("Long"),
            ..Stair::new(Cell([1, 0, 1]), 0)
        };
        add_stair(&mut cells, &mut stairs, long, &mut vec![]).unwrap();
        // A narrow stair whose landing is the long stair's second cell.
        let error = Err("Stairwell overlaps another connection".into());
        let landing_on_second = Stair::new(Cell([0, 0, 2]), 1);
        assert_eq!(landing_on_second.lower_landing(), Cell([1, 0, 2]));
        assert_eq!(
            add_stair(&mut cells, &mut stairs, landing_on_second, &mut vec![]),
            error
        );
        // A wide stair whose side is the long stair's base.
        let wide = Stair {
            style: stair_style("Wide"),
            ..Stair::new(Cell([2, 0, 1]), 0)
        };
        assert_eq!(add_stair(&mut cells, &mut stairs, wide, &mut vec![]), error);
        assert_eq!(stairs.len(), 1);
    }

    #[test]
    fn erased_landings_prune_stairs_and_restore_the_upper_floor() {
        let stair = Stair::new(Cell([0, 0, 0]), 0);
        let mut cells = BTreeSet::from([stair.base]);
        let mut stairs = BTreeSet::new();
        add_stair(&mut cells, &mut stairs, stair, &mut vec![]).unwrap();
        cells.remove(&stair.required_cells()[1]);
        prune_connections(
            &cells,
            &mut WallOverrides::new(),
            &mut stairs,
            &vec![],
            &BTreeSet::new(),
        );
        assert!(stairs.is_empty());
        assert!(floor_cells(&cells, &stairs).contains(&stair.opening()));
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
        let doors = WallOverrides::from([(shared, crate::walls::style("Door"))]);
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
    fn corners_name_their_edges_neighbours_and_turns() {
        let c = Cell([2, 0, 5]);
        assert_eq!(Corner::NE.edges(c), [Edge::side(c, 0), Edge::side(c, 1)]);
        assert_eq!(Corner::SW.edges(c), [Edge::side(c, 2), Edge::side(c, 3)]);
        for corner in Corner::ALL {
            let (sx, sz) = corner.sign();
            let vertex = corner.vertex(c);
            assert_eq!(vertex, c.center() + Vec3::new(sx, 0., sz) * tile() / 2.);
            // Both edges touch the corner's vertex.
            for edge in corner.edges(c) {
                let half = if edge.axis == 0 { Vec3::X } else { Vec3::Z } * tile() / 2.;
                let ends = [edge.center() - half, edge.center() + half];
                assert!(ends.iter().any(|e| e.distance(vertex) < 1e-5), "{corner:?}");
            }
            // Each neighbour lies on the corner's side of the cell.
            for n in corner.neighbours(c) {
                let d = n.center() - c.center();
                assert!(d.x * sx >= 0. && d.z * sz >= 0. && d != Vec3::ZERO);
            }
            assert_eq!(Corner::parse(corner.name()), Some(Some(corner)));
        }
        assert_eq!(Corner::parse("North-East"), Some(Some(Corner::NE)));
        assert_eq!(Corner::parse("none"), Some(None));
        assert_eq!(Corner::parse("up"), None);
        for base in Corner::ALL {
            for target in Corner::ALL {
                let turns = target.turns_from(base);
                let rotation = bevy::prelude::Quat::from_rotation_y(
                    turns as f32 * std::f32::consts::FRAC_PI_2,
                );
                let (bx, bz) = base.sign();
                let (tx, tz) = target.sign();
                let moved = rotation * Vec3::new(bx, 0., bz);
                assert!(
                    moved.distance(Vec3::new(tx, 0., tz)) < 1e-5,
                    "{base:?} -> {target:?} by {turns}"
                );
            }
        }
    }

    #[test]
    fn drag_is_direction_independent_and_bounded() {
        let a = Cell([-2, 3, -1]);
        let b = Cell([1, 3, 2]);
        assert_eq!(rectangle(a, b), rectangle(b, a));
        assert!(rectangle(a, Cell([1000, 3, 1000])).is_none());
        assert!(rectangle(a, Cell([1, 4, 2])).is_none());
    }

    fn scifi() -> crate::pack::Pack {
        crate::pack::Pack::load(&crate::project_root().join("packs/scifi_pack.ron")).unwrap()
    }

    /// Cell-side wall placements as (asset, cell, rotation), sorted.
    fn sides(
        pack: &crate::pack::Pack,
        cells: &BTreeSet<Cell>,
        overrides: &WallOverrides,
    ) -> Vec<(String, Cell, u8)> {
        let mut out: Vec<_> = placements_with(
            pack,
            cells,
            overrides,
            &BTreeSet::new(),
            &vec![],
            &BTreeSet::new(),
        )
        .into_iter()
        .map(|p| {
            (
                p.asset,
                Cell::from_point(Vec3::from_array(p.position), p.position[1] as i32),
                p.rotation as u8,
            )
        })
        .collect();
        out.sort();
        out
    }

    fn cells(rects: &[(Cell, Cell)]) -> BTreeSet<Cell> {
        rects
            .iter()
            .flat_map(|(a, b)| rectangle(*a, *b).unwrap())
            .collect()
    }

    #[test]
    fn side_walls_put_inner_corners_on_a_rectangle_and_straights_between() {
        let pack = scifi();
        let rooms = cells(&[(Cell([0, 0, 0]), Cell([2, 0, 1]))]);
        let walls = sides(&pack, &rooms, &WallOverrides::new());
        let corners: Vec<_> = walls
            .iter()
            .filter(|(a, ..)| a == "wall_inner_corner")
            .map(|(_, c, r)| (*c, *r))
            .collect();
        // Each corner cell turns the north-west piece onto its own corner.
        assert_eq!(
            corners,
            [
                (Cell([0, 0, 0]), 0),
                (Cell([0, 0, 1]), 1),
                (Cell([2, 0, 0]), 3),
                (Cell([2, 0, 1]), 2),
            ]
        );
        let straights: Vec<_> = walls
            .iter()
            .filter(|(a, ..)| a == "wall")
            .map(|(_, c, r)| (*c, *r))
            .collect();
        // The middle column's north and south sides.
        assert_eq!(straights, [(Cell([1, 0, 0]), 0), (Cell([1, 0, 1]), 2)]);
        assert!(!walls.iter().any(|(a, ..)| a == "wall_outer_corner"));
    }

    #[test]
    fn side_walls_wrap_a_protruding_corner_from_the_cell_outside() {
        let pack = scifi();
        // A two-cell-wide L: the cell at (2, 2) is outside the room, walled
        // on its north side by (2, 1) and on its west side by (1, 2).
        let rooms = cells(&[
            (Cell([0, 0, 0]), Cell([3, 0, 1])),
            (Cell([0, 0, 2]), Cell([1, 0, 3])),
        ]);
        let walls = sides(&pack, &rooms, &WallOverrides::new());
        let outer: Vec<_> = walls
            .iter()
            .filter(|(a, ..)| a == "wall_outer_corner")
            .map(|(_, c, r)| (*c, *r))
            .collect();
        assert_eq!(outer, [(Cell([2, 0, 2]), 0)]);
        let straights: Vec<_> = walls
            .iter()
            .filter(|(a, ..)| a == "wall")
            .map(|(_, c, _)| *c)
            .collect();
        assert!(!straights.contains(&Cell([2, 0, 1])), "{walls:?}");
        assert!(!straights.contains(&Cell([1, 0, 2])), "{walls:?}");
        let inner = walls
            .iter()
            .filter(|(a, ..)| a == "wall_inner_corner")
            .count();
        assert_eq!(inner, 5);
    }

    #[test]
    fn a_one_cell_arm_keeps_its_convex_corner_over_an_outer_corner() {
        let pack = scifi();
        // A one-cell-wide L: (0, 1)'s east side ends at the room's convex
        // corner and at its protruding one; the convex corner takes it.
        let rooms = cells(&[
            (Cell([0, 0, 0]), Cell([1, 0, 0])),
            (Cell([0, 0, 1]), Cell([0, 0, 1])),
        ]);
        let walls = sides(&pack, &rooms, &WallOverrides::new());
        assert!(!walls.iter().any(|(a, ..)| a == "wall_outer_corner"));
        assert!(walls.contains(&("wall_inner_corner".into(), Cell([0, 0, 1]), 2)));
        assert!(walls.contains(&("wall".into(), Cell([1, 0, 0]), 2)));
    }

    #[test]
    fn side_wall_styles_stand_on_the_room_cell_facing_in() {
        let pack = scifi();
        let rooms = cells(&[(Cell([0, 0, 0]), Cell([2, 0, 0]))]);
        let door = crate::walls::WallStyle(
            pack.walls
                .styles
                .iter()
                .position(|s| s.id == "Door")
                .unwrap() as u16,
        );
        // The south side of the middle cell, and the east end.
        let south = Edge::side(Cell([1, 0, 0]), 2);
        let east = Edge::side(Cell([2, 0, 0]), 1);
        let overrides = WallOverrides::from([(south, door), (east, door)]);
        let walls = sides(&pack, &rooms, &overrides);
        let doors: Vec<_> = walls
            .iter()
            .filter(|(a, ..)| a == "door")
            .map(|(_, c, r)| (*c, *r))
            .collect();
        assert_eq!(doors, [(Cell([1, 0, 0]), 2), (Cell([2, 0, 0]), 3)]);
        // Without its east side the east cell's north and south sides cannot
        // pair into corners, so they are straights.
        assert!(walls.contains(&("wall".into(), Cell([2, 0, 0]), 0)));
        assert!(walls.contains(&("wall".into(), Cell([2, 0, 0]), 2)));
        assert!(!walls.contains(&("wall_inner_corner".into(), Cell([2, 0, 0]), 3)));
    }

    #[test]
    fn an_edge_between_two_rooms_belongs_to_the_higher_cell() {
        let rooms = cells(&[(Cell([0, 0, 0]), Cell([1, 0, 0]))]);
        let edge = Edge::side(Cell([0, 0, 0]), 1);
        assert_eq!(edge_owner(&rooms, edge), (Cell([1, 0, 0]), 3));
        let only_low = cells(&[(Cell([0, 0, 0]), Cell([0, 0, 0]))]);
        assert_eq!(edge_owner(&only_low, edge), (Cell([0, 0, 0]), 1));
        let north = Edge::side(Cell([0, 0, 0]), 0);
        assert_eq!(edge_owner(&only_low, north), (Cell([0, 0, 0]), 0));
        assert_eq!(
            edge_owner(&only_low, Edge::side(Cell([0, 0, 0]), 2)),
            (Cell([0, 0, 0]), 2)
        );
    }

    #[test]
    fn side_wall_styles_pair_into_their_own_corners() {
        let pack = scifi();
        let style = |id: &str| {
            crate::walls::WallStyle(
                pack.walls.styles.iter().position(|s| s.id == id).unwrap() as u16
            )
        };
        let rooms = cells(&[(Cell([0, 0, 0]), Cell([0, 0, 0]))]);
        let [n, e, s, w] = [0, 1, 2, 3].map(|side| Edge::side(Cell([0, 0, 0]), side));
        // Panel and PanelWindow share a corner model; the plain wall does not.
        let overrides = WallOverrides::from([
            (n, style("Panel")),
            (e, style("PanelWindow")),
            (s, style("Panel")),
        ]);
        let walls = sides(&pack, &rooms, &overrides);
        assert!(
            walls.contains(&("panel_inner_corner".into(), Cell([0, 0, 0]), 3)),
            "{walls:?}"
        );
        assert!(
            walls.contains(&("wall_astra".into(), Cell([0, 0, 0]), 2)),
            "{walls:?}"
        );
        assert!(
            walls.contains(&("wall".into(), Cell([0, 0, 0]), 1)),
            "{walls:?}"
        );
        assert!(!walls.iter().any(|(a, ..)| a == "wall_inner_corner"));
        // Every side of one family: two corners and nothing else.
        let all = WallOverrides::from([n, e, s, w].map(|edge| (edge, style("PaddedPanel"))));
        let walls = sides(&pack, &rooms, &all);
        assert_eq!(walls.len(), 2, "{walls:?}");
        assert!(walls.iter().all(|(a, ..)| a == "padded_panel_inner_corner"));
    }
}
