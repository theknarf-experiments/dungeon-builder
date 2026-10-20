//! Store floor intent per cell; generate native-sized models from room topology.
use crate::{
    FloorSelection, Placement, Role, Snapshot,
    pack::{self, CeilingStyleDef, FloorCorner, FloorRecipe, FloorStyleDef, Pack},
    rooms::{self, Cell, Corner, Edge, Regions, Stair},
};
use bevy::prelude::*;
use std::collections::{BTreeMap, BTreeSet};

/// Floor styles of the installed pack, in editor order. Index 0 is the default.
pub fn styles() -> &'static [FloorStyleDef] {
    &pack::get().floors.styles
}
/// Ceiling styles of the installed pack, in editor order.
pub fn ceiling_styles() -> &'static [CeilingStyleDef] {
    &pack::get().ceilings.styles
}
/// What a cell's floor differs in from the default: its style, optionally one
/// diagonally cut corner, and optionally a ceiling.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Patch {
    pub style: usize,
    pub corner: Option<Corner>,
    /// Index into the pack's ceiling styles.
    pub ceiling: Option<usize>,
}
impl Patch {
    /// The default floor style without a corner or ceiling: nothing to store.
    pub fn is_default(&self) -> bool {
        self.style == 0 && self.corner.is_none() && self.ceiling.is_none()
    }
}
/// Cells whose floor is not the default style without a corner.
pub type Overrides = BTreeMap<Cell, Patch>;
pub fn eligible(level: &Snapshot, selection: FloorSelection) -> bool {
    selection.cells().is_some_and(|cells| {
        cells
            .iter()
            .all(|c| level.rooms.contains(c) && !level.stairs.iter().any(|s| s.replaces_floor(*c)))
    })
}
pub fn paint(
    level: &Snapshot,
    selection: FloorSelection,
    style: usize,
) -> Result<Overrides, &'static str> {
    if style >= styles().len() || !eligible(level, selection) {
        return Err("Select room floor cells without stairs");
    }
    let mut next = level.floors.clone();
    for cell in selection.cells().unwrap() {
        let patch = Patch {
            style,
            ..next.get(&cell).copied().unwrap_or(DEFAULT)
        };
        set(&mut next, cell, patch);
    }
    // A corner the new style cannot have (an open cut needs a corner piece
    // that the style may lack) is dropped.
    prune(&mut next, &level.rooms, &level.stairs);
    Ok(next)
}
/// The patch of an unpainted cell.
pub const DEFAULT: Patch = Patch {
    style: 0,
    corner: None,
    ceiling: None,
};
/// Stores `patch` for `cell`, or forgets the cell when the patch is the default.
pub fn set(floors: &mut Overrides, cell: Cell, patch: Patch) {
    if patch.is_default() {
        floors.remove(&cell);
    } else {
        floors.insert(cell, patch);
    }
}
/// Gives the room cells in the selection (stairs included) the ceiling style
/// `ceiling`, or none.
pub fn paint_ceiling(
    level: &Snapshot,
    selection: FloorSelection,
    ceiling: Option<usize>,
) -> Result<Overrides, &'static str> {
    if ceiling_styles().is_empty() {
        return Err("This asset pack has no ceilings");
    }
    let cells: Vec<_> = selection
        .cells()
        .unwrap_or_default()
        .into_iter()
        .filter(|c| level.rooms.contains(c))
        .collect();
    if ceiling.is_some_and(|c| c >= ceiling_styles().len()) || cells.is_empty() {
        return Err("Select room cells");
    }
    let mut next = level.floors.clone();
    for cell in cells {
        let patch = Patch {
            ceiling,
            ..next.get(&cell).copied().unwrap_or(DEFAULT)
        };
        set(&mut next, cell, patch);
    }
    Ok(next)
}
/// Drops patches off room floor, floor styles and corners under stairs (their
/// ceilings stay), corners that are no longer allowed, ceilings the pack
/// lacks, and patches left with nothing to say.
pub fn prune(floors: &mut Overrides, cells: &BTreeSet<Cell>, stairs: &BTreeSet<Stair>) {
    floors.retain(|c, _| cells.contains(c));
    for (cell, patch) in floors.iter_mut() {
        // A stair replaces the floor but may still have a ceiling over it.
        if stairs.iter().any(|s| s.replaces_floor(*cell)) {
            patch.style = 0;
            patch.corner = None;
        }
        if let Some(corner) = patch.corner
            && corner_allowed_in(cells, stairs, *cell, corner, patch.style).is_err()
        {
            patch.corner = None;
        }
        if patch.ceiling.is_some_and(|c| c >= ceiling_styles().len()) {
            patch.ceiling = None;
        }
    }
    floors.retain(|_, p| !p.is_default());
}
/// The corner piece of floor style `style` in the installed pack, if it has one.
pub fn corner_def(style: usize) -> Option<&'static FloorCorner> {
    styles().get(style).and_then(|s| s.corner.as_ref())
}
pub fn corner_of(floors: &Overrides, cell: Cell) -> Option<Corner> {
    floors.get(&cell).and_then(|p| p.corner)
}
/// Whether `cell`, painted `style`, may have `corner` cut. Open cuts need an
/// outer room corner: no room cell across either edge or diagonally beyond.
pub fn corner_allowed_in(
    rooms: &BTreeSet<Cell>,
    stairs: &BTreeSet<Stair>,
    cell: Cell,
    corner: Corner,
    style: usize,
) -> Result<(), &'static str> {
    if !rooms.contains(&cell) {
        return Err("Select a room cell");
    }
    if stairs.iter().any(|s| s.reserved_cells().contains(&cell)) {
        return Err("Keep stairs and landings uncut");
    }
    let def = corner_def(style).ok_or("This floor style has no corner piece")?;
    if def.open && corner.neighbours(cell).iter().any(|c| rooms.contains(c)) {
        return Err("Cut corners need an outer room corner");
    }
    Ok(())
}
/// [`corner_allowed_in`] for a whole level.
pub fn corner_allowed(
    level: &Snapshot,
    cell: Cell,
    corner: Corner,
    style: usize,
) -> Result<(), &'static str> {
    corner_allowed_in(&level.rooms, &level.stairs, cell, corner, style)
}
/// The corners `cell` may have with its current floor style.
pub fn corner_options(level: &Snapshot, cell: Cell) -> Vec<Corner> {
    let style = kind(&level.floors, cell);
    Corner::ALL
        .into_iter()
        .filter(|c| corner_allowed(level, cell, *c, style).is_ok())
        .collect()
}
/// Cells with an open (cut-away) corner under `pack`'s floor styles.
pub fn open_corners_with(pack: &Pack, floors: &Overrides) -> Vec<(Cell, Corner)> {
    floors
        .iter()
        .filter_map(|(cell, patch)| {
            let open = pack
                .floors
                .styles
                .get(patch.style)
                .and_then(|s| s.corner.as_ref())
                .is_some_and(|c| c.open);
            patch.corner.filter(|_| open).map(|corner| (*cell, corner))
        })
        .collect()
}
pub fn open_corners(floors: &Overrides) -> Vec<(Cell, Corner)> {
    open_corners_with(pack::get(), floors)
}
/// Wall edges left open by cut corners: both edges meeting at each cut.
pub fn open_edges_with(pack: &Pack, floors: &Overrides) -> BTreeSet<Edge> {
    open_corners_with(pack, floors)
        .into_iter()
        .flat_map(|(cell, corner)| corner.edges(cell))
        .collect()
}
pub fn open_edges(floors: &Overrides) -> BTreeSet<Edge> {
    open_edges_with(pack::get(), floors)
}
/// The level's effective wall edges: room boundaries minus stair openings and
/// the edges opened by cut corners.
pub fn walls(
    rooms: &BTreeSet<Cell>,
    regions: &Regions,
    stairs: &BTreeSet<Stair>,
    floors: &Overrides,
) -> BTreeSet<Edge> {
    let cut = open_edges(floors);
    rooms::wall_edges(rooms, regions, stairs)
        .into_iter()
        .filter(|e| !cut.contains(e))
        .collect()
}
/// Whether the box `min..max` (in xz) on storey `y` reaches over the missing
/// triangle of a cut corner. The triangle's right angle is the cell corner and
/// its legs run half a tile along both edges.
pub fn cut_overlaps(floors: &Overrides, min: Vec3, max: Vec3, y: f32) -> bool {
    let legs = pack::get().half_tile();
    open_corners(floors)
        .into_iter()
        .filter(|(cell, _)| cell.0[1] as f32 == y)
        .any(|(cell, corner)| {
            let v = corner.vertex(cell);
            let (sx, sz) = corner.sign();
            // Distances from the corner into the cell along each axis.
            let range = |v: f32, lo: f32, hi: f32, s: f32| {
                let (a, b) = ((v - lo) * s, (v - hi) * s);
                (a.min(b), a.max(b))
            };
            let (lo_x, hi_x) = range(v.x, min.x, max.x, sx);
            let (lo_z, hi_z) = range(v.z, min.z, max.z, sz);
            hi_x > 0. && hi_z > 0. && lo_x.max(0.) + lo_z.max(0.) < legs
        })
}
pub fn at(floors: &Overrides, cell: Cell) -> Option<(Cell, Patch)> {
    floors.get(&cell).copied().map(|p| (cell, p))
}
pub fn safe_spawn(floors: &Overrides, cell: Cell) -> bool {
    styles()[kind(floors, cell)].safe_spawn
}
fn kind(floors: &Overrides, cell: Cell) -> usize {
    floors.get(&cell).map_or(0, |p| p.style)
}
// Explicit wrapping arithmetic keeps variation identical between runs and build profiles.
fn seed(cell: Cell) -> u32 {
    let [x, y, z] = cell.0;
    let mut h = (x as u32).wrapping_mul(0x9e3779b9)
        ^ (y as u32).wrapping_mul(0x85ebca6b)
        ^ (z as u32).wrapping_mul(0xc2b2ae35);
    h ^= h >> 16;
    h = h.wrapping_mul(0x7feb352d);
    h ^ (h >> 15)
}
fn emit(out: &mut Vec<Placement>, asset: &str, position: Vec3, rotation: u8) {
    out.push(Placement {
        asset: asset.into(),
        position: position.to_array(),
        rotation: rotation as f32,
        scale: 1.,
        role: Role::Floor,
        floor: position.y,
    });
}
pub fn placements(level: &Snapshot) -> Vec<Placement> {
    placements_with(pack::get(), level)
}
/// [`placements`] with the floor recipes and models of `pack`. Geometry still
/// follows the installed global pack's grid.
pub(crate) fn placements_with(pack: &Pack, level: &Snapshot) -> Vec<Placement> {
    let mut out = rooms::placements_with(
        pack,
        &level.rooms,
        &level.walls,
        &level.stairs,
        &level.regions,
        &open_edges_with(pack, &level.floors),
    );
    let openings: BTreeSet<_> = level
        .stairs
        .iter()
        .flat_map(|s| std::iter::once(s.opening()).chain(s.upper_sides()))
        .collect();
    let footprints: BTreeSet<_> = level.stairs.iter().flat_map(|s| s.footprint()).collect();
    let mut remaining: BTreeSet<_> = level.rooms.difference(&openings).copied().collect();
    let owners: BTreeMap<_, _> = level
        .regions
        .iter()
        .enumerate()
        .flat_map(|(i, r)| r.iter().map(move |c| (*c, i)))
        .collect();
    // A cell's corner counts only when its style has a corner piece in `pack`.
    let cornered = |cell: Cell| -> Option<(Corner, &FloorCorner)> {
        let patch = level.floors.get(&cell)?;
        Some((
            patch.corner?,
            pack.floors.styles[patch.style].corner.as_ref()?,
        ))
    };
    while let Some(cell) = remaining.pop_first() {
        let style = kind(&level.floors, cell);
        let h = seed(cell);
        let center = cell.center();
        let turn = |rotate: bool, v: u32| if rotate { (v % 4) as u8 } else { 0 };
        if footprints.contains(&cell) {
            emit(&mut out, &pack.stairs.under_floor, center, 0);
            continue;
        }
        let recipe = &pack.floors.styles[style].recipe;
        if let Some((corner, def)) = cornered(cell)
            && let Some(pieces) = corner_quarters(recipe, def, corner, h)
        {
            let quarter = pack.grid.tile / 4.;
            for (asset, (sx, sz), rotation) in pieces {
                emit(
                    &mut out,
                    asset,
                    center + Vec3::new(sx * quarter, 0., sz * quarter),
                    rotation,
                );
            }
            continue;
        }
        match recipe {
            FloorRecipe::Open => {}
            FloorRecipe::Single { asset, rotate } => {
                emit(&mut out, asset, center, turn(*rotate, h));
            }
            FloorRecipe::Block {
                block,
                cells,
                single,
            } => {
                let [x, y, z] = cell.0;
                let n = *cells as i32;
                let square: Vec<_> = (0..n)
                    .flat_map(|i| (0..n).map(move |j| (i, j)))
                    .filter(|&ij| ij != (0, 0))
                    .map(|(i, j)| Cell([x + i, y, z + j]))
                    .collect();
                // Block sections never span material boundaries, rooms, or stair openings.
                let fits = square.iter().all(|c| {
                    remaining.contains(c)
                        && !footprints.contains(c)
                        && kind(&level.floors, *c) == style
                        && owners.get(c) == owners.get(&cell)
                        && cornered(*c).is_none()
                });
                if fits {
                    for c in &square {
                        remaining.remove(c);
                    }
                    let o = (cells - 1) as f32 * pack.half_tile();
                    emit(&mut out, block, center + Vec3::new(o, 0., o), 0);
                } else {
                    emit(&mut out, single, center, 0);
                }
            }
            FloorRecipe::Mixed {
                large,
                large_every,
                subdivide,
                rotate,
                small,
                small_modulo,
                small_fallback,
            } => {
                // Larger slabs mix with smaller pieces; all options completely cover their cell.
                if h.is_multiple_of(*large_every) {
                    emit(&mut out, large, center, turn(*rotate, h));
                } else {
                    let n = *subdivide;
                    let step = pack.grid.tile / n as f32;
                    let half = pack.grid.tile / 2.;
                    let offsets = (0..n).flat_map(|a| {
                        (0..n).map(move |b| {
                            (
                                (a as f32 + 0.5) * step - half,
                                (b as f32 + 0.5) * step - half,
                            )
                        })
                    });
                    let modulo = small_modulo.unwrap_or(small.len() as u32);
                    for (i, (ox, oz)) in offsets.enumerate() {
                        let variant = h.wrapping_add((i as u32).wrapping_mul(0x9e3779b9));
                        let asset = small
                            .get((variant % modulo) as usize)
                            .or(small_fallback.as_ref())
                            .expect(
                                "validated: modulo is non-zero and indexes small or has a fallback",
                            );
                        emit(
                            &mut out,
                            asset,
                            center + Vec3::new(ox, 0., oz),
                            turn(*rotate, variant),
                        );
                    }
                }
            }
        }
    }
    // Ceilings, one storey up, where the storey above has no floor of its own
    // and no stairwell rises through it.
    let step = pack.grid.floor_step;
    for (cell, patch) in &level.floors {
        let Some(def) = patch.ceiling.and_then(|c| pack.ceilings.styles.get(c)) else {
            continue;
        };
        let Cell([x, y, z]) = *cell;
        let above = Cell([x, y + step, z]);
        let floored = level.rooms.contains(&above)
            && !matches!(
                pack.floors.styles[kind(&level.floors, above)].recipe,
                FloorRecipe::Open
            );
        if !floored && !openings.contains(&above) {
            out.push(Placement {
                asset: def.asset.clone(),
                position: (cell.center() + Vec3::Y * step as f32).to_array(),
                rotation: 0.,
                scale: 1.,
                role: Role::Ceiling,
                floor: cell.0[1] as f32,
            });
        }
    }
    out
}

/// One quarter-cell piece: its asset, the quarter's direction from the cell
/// centre as x/z signs, and its rotation.
type Quarter<'a> = (&'a str, (f32, f32), u8);

/// The four quarter pieces of a cell with `corner`, as (asset, quarter
/// direction as x/z signs, rotation), in the order a `Mixed` recipe with
/// `subdivide: 2` lays them. `None` when the style has no piece for the other
/// quarters (the cell is then laid without its corner).
fn corner_quarters<'a>(
    recipe: &'a FloorRecipe,
    def: &'a FloorCorner,
    corner: Corner,
    h: u32,
) -> Option<Vec<Quarter<'a>>> {
    let mut pieces = Vec::with_capacity(4);
    for (i, sign) in [(-1., -1.), (-1., 1.), (1., -1.), (1., 1.)]
        .into_iter()
        .enumerate()
    {
        if sign == corner.sign() {
            pieces.push((def.asset.as_str(), sign, corner.turns_from(def.cuts)));
            continue;
        }
        if let Some(quarters) = &def.quarters {
            pieces.push((quarters.as_str(), sign, 0));
            continue;
        }
        // The recipe's own small piece for this quarter, as an uncut cell
        // would get it, so a corner changes only its own quarter.
        let FloorRecipe::Mixed {
            subdivide: 2,
            rotate,
            small,
            small_modulo,
            small_fallback,
            ..
        } = recipe
        else {
            return None;
        };
        let variant = h.wrapping_add((i as u32).wrapping_mul(0x9e3779b9));
        let modulo = small_modulo.unwrap_or(small.len() as u32);
        let asset = small
            .get(variant.checked_rem(modulo)? as usize)
            .or(small_fallback.as_ref())?;
        let rotation = if *rotate { (variant % 4) as u8 } else { 0 };
        pieces.push((asset.as_str(), sign, rotation));
    }
    Some(pieces)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Editor, FloorAction};
    fn editor() -> Editor {
        Editor {
            layers: Default::default(),
            editing: None,
            spawn: None,
            height: 0,
            undo: vec![],
            rooms: BTreeSet::new(),
            regions: vec![],
            walls: Default::default(),
            stairs: BTreeSet::new(),
            floors: Overrides::new(),
            props: vec![],
            status: String::new(),
        }
    }
    fn selection(x: i32, z: i32) -> FloorSelection {
        FloorSelection {
            start: Cell([0, 0, 0]),
            end: Cell([x, 0, z]),
        }
    }
    fn floor_objects(level: &Snapshot) -> Vec<Placement> {
        placements(level)
            .into_iter()
            .filter(|p| p.role == Role::Floor)
            .collect()
    }
    // The asset-name assertions below are tests of the bundled KayKit manifest.
    #[test]
    fn types_choose_repeatable_variants_and_keep_room_boundaries_and_undo() {
        let mut e = editor();
        let sel = selection(3, 3);
        e.apply_floor_action(sel, FloorAction::Create);
        let before = e.snapshot();
        let walls = rooms::wall_edges(&e.rooms, &e.regions, &e.stairs);
        assert!(e.paint_floor(sel, 1));
        let objects = floor_objects(&e.snapshot());
        assert!(objects.iter().all(|p| p.asset.starts_with("floor_dirt_")));
        assert!(
            objects
                .iter()
                .map(|p| &p.asset)
                .collect::<BTreeSet<_>>()
                .len()
                > 2
        );
        assert_eq!(objects, floor_objects(&e.snapshot()));
        assert_eq!(walls, rooms::wall_edges(&e.rooms, &e.regions, &e.stairs));
        assert!(!e.paint_floor(sel, 1));
        let snapshot = e.undo.pop().unwrap();
        e.restore(snapshot);
        assert_eq!(before, e.snapshot());
    }
    #[test]
    fn grates_retile_automatically_after_partial_repaint_and_erase() {
        let mut e = editor();
        let sel = selection(1, 1);
        e.apply_floor_action(sel, FloorAction::Create);
        e.paint_floor(sel, 4);
        assert_eq!(floor_objects(&e.snapshot()).len(), 1);
        assert_eq!(
            floor_objects(&e.snapshot())[0].asset,
            "floor_tile_extralarge_grates"
        );
        assert!(e.paint_floor(selection(0, 0), 2));
        assert_eq!(
            floor_objects(&e.snapshot())
                .iter()
                .filter(|p| p.asset == "floor_tile_big_grate")
                .count(),
            3
        );
        e.paint_floor(selection(0, 0), 4);
        assert_eq!(floor_objects(&e.snapshot()).len(), 1);
        e.apply_floor_action(selection(0, 0), FloorAction::Remove);
        assert_eq!(floor_objects(&e.snapshot()).len(), 3);
        assert!(!e.floors.contains_key(&Cell([0, 0, 0])));
    }
    #[test]
    fn procedural_pieces_never_join_adjacent_rooms_or_cover_stairs() {
        let mut e = editor();
        e.apply_floor_action(selection(0, 1), FloorAction::Create);
        e.apply_floor_action(
            FloorSelection {
                start: Cell([1, 0, 0]),
                end: Cell([1, 0, 1]),
            },
            FloorAction::Create,
        );
        e.paint_floor(selection(1, 1), 4);
        assert_eq!(floor_objects(&e.snapshot()).len(), 4);
        e.apply_floor_action(selection(0, 0), FloorAction::Stairs);
        assert!(
            !floor_objects(&e.snapshot())
                .iter()
                .any(|p| p.asset == "floor_tile_extralarge_grates")
        );
        let opening = e.stairs.iter().next().unwrap().opening();
        assert!(
            !floor_objects(&e.snapshot())
                .iter()
                .any(|p| p.position[1] == opening.0[1] as f32
                    && Cell::from_point(Vec3::from_array(p.position), opening.0[1]) == opening)
        );
    }
    #[test]
    fn wide_stairwells_leave_the_upper_cells_beside_them_without_floor() {
        let mut e = editor();
        e.apply_floor_action(selection(2, 2), FloorAction::Create);
        e.apply_floor_action(
            FloorSelection {
                start: Cell([0, 4, 0]),
                end: Cell([2, 4, 1]),
            },
            FloorAction::Create,
        );
        let stair = Stair {
            style: rooms::stair_style("Wide"),
            ..Stair::new(Cell([1, 0, 1]), 0)
        };
        let plan = e
            .plan_stair_change(
                FloorSelection {
                    start: stair.base,
                    end: stair.base,
                },
                Some(stair),
            )
            .unwrap();
        let floored: BTreeSet<_> = floor_objects(&plan)
            .iter()
            .map(|p| Cell::from_point(Vec3::from_array(p.position), p.position[1] as i32))
            .collect();
        for cell in [Cell([0, 4, 1]), Cell([1, 4, 1]), Cell([2, 4, 1])] {
            assert!(!floored.contains(&cell), "{cell:?}");
            assert!(!eligible(
                &plan,
                FloorSelection {
                    start: cell,
                    end: cell
                }
            ));
            assert_eq!(
                corner_allowed(&plan, cell, Corner::NE, 4),
                Err("Keep stairs and landings uncut")
            );
        }
        // The rest of the upper room keeps its floor.
        for x in 0..3 {
            assert!(floored.contains(&Cell([x, 4, 0])), "{x}");
        }
    }
    #[test]
    fn long_stairs_lay_their_under_floor_on_every_cell_and_cannot_be_painted() {
        let mut e = editor();
        e.apply_floor_action(selection(0, 2), FloorAction::Create);
        let stair = Stair {
            style: rooms::stair_style("Long"),
            ..Stair::new(Cell([0, 0, 0]), 0)
        };
        let plan = e.plan_stair_change(selection(0, 0), Some(stair)).unwrap();
        e.restore(plan);
        let under = &pack::get().stairs.under_floor;
        let objects = floor_objects(&e.snapshot());
        for cell in stair.footprint() {
            let here: Vec<_> = objects
                .iter()
                .filter(|p| Cell::from_point(Vec3::from_array(p.position), 0) == cell)
                .collect();
            assert_eq!(here.len(), 1, "{cell:?}: {here:?}");
            assert_eq!(&here[0].asset, under);
        }
        let second = FloorSelection {
            start: Cell([0, 0, 1]),
            end: Cell([0, 0, 1]),
        };
        assert!(!floors_eligible(&e, second));
        assert!(!e.paint_floor(second, 1));
        assert!(floors_eligible(
            &e,
            FloorSelection {
                start: Cell([0, 0, 2]),
                end: Cell([0, 0, 2]),
            }
        ));
    }
    fn floors_eligible(e: &Editor, selection: FloorSelection) -> bool {
        eligible(&e.snapshot(), selection)
    }

    #[test]
    fn every_type_covers_irregular_rooms_at_native_size_and_loads_collision() {
        let mut e = editor();
        let sel = selection(2, 2);
        e.apply_floor_action(sel, FloorAction::Create);
        let pack = pack::get();
        let tile = pack.grid.tile;
        for (style, definition) in styles().iter().enumerate() {
            e.paint_floor(sel, style);
            let objects = floor_objects(&e.snapshot());
            // Each piece covers the footprint its recipe gives it.
            let area: f32 = objects
                .iter()
                .map(|p| match &definition.recipe {
                    FloorRecipe::Mixed {
                        large,
                        subdivide,
                        small,
                        small_fallback,
                        ..
                    } => {
                        if p.asset == *large {
                            tile * tile
                        } else {
                            assert!(
                                small.contains(&p.asset)
                                    || small_fallback.as_ref() == Some(&p.asset),
                                "{} is not in {}",
                                p.asset,
                                definition.label
                            );
                            (tile / *subdivide as f32).powi(2)
                        }
                    }
                    FloorRecipe::Block {
                        block,
                        cells,
                        single,
                    } => {
                        if p.asset == *block {
                            (*cells as f32 * tile).powi(2)
                        } else {
                            assert_eq!(p.asset, *single);
                            tile * tile
                        }
                    }
                    FloorRecipe::Single { asset, .. } => {
                        assert_eq!(p.asset, *asset);
                        tile * tile
                    }
                    FloorRecipe::Open => 0.,
                })
                .sum();
            if matches!(definition.recipe, FloorRecipe::Open) {
                assert!(objects.is_empty(), "{} places nothing", definition.label);
            } else {
                assert_eq!(
                    area,
                    9. * tile * tile,
                    "incorrect native coverage for {}",
                    definition.label
                );
            }
            crate::physics::CollisionWorld::from_level(&e.snapshot(), &BTreeSet::new()).unwrap();
        }
        e.paint_floor(sel, 4);
        e.apply_floor_action(
            FloorSelection {
                start: Cell([1, 0, 1]),
                end: Cell([1, 0, 1]),
            },
            FloorAction::Remove,
        );
        assert_eq!(floor_objects(&e.snapshot()).len(), 8);
    }

    #[test]
    fn collision_and_spawn_follow_generated_type_and_undo() {
        use crate::physics::{Character, CollisionWorld};
        let mut e = editor();
        let sel = selection(0, 0);
        e.apply_floor_action(sel, FloorAction::Create);
        e.paint_floor(sel, 2);
        e.apply_floor_action(sel, FloorAction::Spawn);
        let scene = CollisionWorld::from_level(&e.snapshot(), &BTreeSet::new()).unwrap();
        assert!(scene.spawn_position(sel.start).is_ok());
        e.paint_floor(sel, 5);
        assert_eq!(e.spawn, None);
        let scene = CollisionWorld::from_level(&e.snapshot(), &BTreeSet::new()).unwrap();
        let mut character = Character::at(Vec3::Y * 0.2);
        for _ in 0..60 {
            character.step(&scene, Vec3::ZERO, false, 1. / 60.);
        }
        assert!(character.feet.y < -0.06);
        let snapshot = e.undo.pop().unwrap();
        e.restore(snapshot);
        assert_eq!(e.spawn, Some(sel.start));
    }

    fn cell_selection(cell: Cell) -> FloorSelection {
        FloorSelection {
            start: cell,
            end: cell,
        }
    }
    fn rect(x0: i32, z0: i32, x1: i32, z1: i32) -> FloorSelection {
        FloorSelection {
            start: Cell([x0, 0, z0]),
            end: Cell([x1, 0, z1]),
        }
    }
    /// Floor placements whose centre lies in `cell`.
    fn floor_in(level: &Snapshot, cell: Cell) -> Vec<Placement> {
        floor_objects(level)
            .into_iter()
            .filter(|p| {
                Cell::from_point(Vec3::from_array(p.position), p.position[1] as i32) == cell
            })
            .collect()
    }

    #[test]
    fn open_cuts_need_an_outer_room_corner_and_no_stairs() {
        let mut e = editor();
        e.apply_floor_action(rect(0, 0, 2, 1), FloorAction::Create);
        let level = e.snapshot();
        let ok = |cell: [i32; 3], corner| corner_allowed(&level, Cell(cell), corner, 0);
        for (cell, corner) in [
            ([0, 0, 0], Corner::NW),
            ([2, 0, 0], Corner::NE),
            ([0, 0, 1], Corner::SW),
            ([2, 0, 1], Corner::SE),
        ] {
            assert_eq!(ok(cell, corner), Ok(()), "{cell:?} {corner:?}");
        }
        let inner = Err("Cut corners need an outer room corner");
        assert_eq!(ok([0, 0, 0], Corner::NE), inner);
        assert_eq!(ok([0, 0, 0], Corner::SE), inner);
        assert_eq!(ok([1, 0, 0], Corner::NE), inner);
        assert_eq!(ok([1, 0, 1], Corner::SW), inner);
        assert_eq!(ok([5, 0, 5], Corner::NE), Err("Select a room cell"));
        assert_eq!(corner_options(&level, Cell([0, 0, 0])), vec![Corner::NW]);
        assert!(corner_options(&level, Cell([1, 0, 0])).is_empty());
        // Another room across an edge or only diagonally beyond the corner.
        e.apply_floor_action(rect(3, -1, 3, -1), FloorAction::Create);
        e.apply_floor_action(rect(-1, 2, -1, 2), FloorAction::Create);
        let level = e.snapshot();
        assert_eq!(
            corner_allowed(&level, Cell([2, 0, 0]), Corner::NE, 0),
            inner
        );
        assert_eq!(
            corner_allowed(&level, Cell([0, 0, 1]), Corner::SW, 0),
            inner
        );
        assert_eq!(
            corner_allowed(&level, Cell([2, 0, 1]), Corner::SE, 0),
            Ok(())
        );
        // Stair cells and landings stay uncut.
        let mut e = editor();
        e.apply_floor_action(rect(0, 0, 0, 2), FloorAction::Create);
        assert!(e.apply_floor_action(cell_selection(Cell([0, 0, 1])), FloorAction::Stairs));
        let level = e.snapshot();
        for cell in [Cell([0, 0, 1]), Cell([0, 0, 2]), Cell([0, 4, 0])] {
            assert_eq!(
                corner_allowed(&level, cell, Corner::SE, 0),
                Err("Keep stairs and landings uncut"),
                "{cell:?}"
            );
        }
    }

    #[test]
    fn blend_corners_fit_anywhere_and_drop_when_repainted_with_an_open_style() {
        let mut e = editor();
        e.apply_floor_action(rect(0, 0, 2, 2), FloorAction::Create);
        let middle = Cell([1, 0, 1]);
        let walls = e.wall_edges();
        assert!(e.set_corner(middle, Some(Corner::NE)).is_err());
        assert!(e.paint_floor(cell_selection(middle), 1));
        assert_eq!(e.set_corner(middle, Some(Corner::NE)), Ok(true));
        assert_eq!(e.set_corner(middle, Some(Corner::NE)), Ok(false));
        assert_eq!(e.wall_edges(), walls);
        assert_eq!(corner_options(&e.snapshot(), middle).len(), 4);
        // Repainting as Stone would make it an open cut in the room interior.
        assert!(e.paint_floor(cell_selection(middle), 0));
        assert!(!e.floors.contains_key(&middle));
        // An outer corner survives the repaint, as a cut.
        let outer = Cell([2, 0, 0]);
        assert!(e.paint_floor(cell_selection(outer), 1));
        assert_eq!(e.set_corner(outer, Some(Corner::NE)), Ok(true));
        assert!(e.paint_floor(cell_selection(outer), 0));
        assert_eq!(
            e.floors.get(&outer),
            Some(&Patch {
                style: 0,
                corner: Some(Corner::NE),
                ceiling: None,
            })
        );
        assert_eq!(e.wall_edges().len(), walls.len() - 2);
    }

    #[test]
    fn growing_the_room_beside_a_cut_drops_it() {
        let mut e = editor();
        e.apply_floor_action(rect(0, 0, 1, 1), FloorAction::Create);
        let cell = Cell([1, 0, 0]);
        assert_eq!(e.set_corner(cell, Some(Corner::NE)), Ok(true));
        let undo = e.undo.len();
        assert!(e.apply_floor_action(rect(2, -1, 2, -1), FloorAction::Create));
        assert_eq!(e.undo.len(), undo + 1);
        assert_eq!(corner_of(&e.floors, cell), None);
        assert!(e.floors.is_empty());
        e.restore(e.undo.last().unwrap().clone());
        assert_eq!(corner_of(&e.floors, cell), Some(Corner::NE));
    }

    #[test]
    fn corner_pieces_turn_to_their_corner_and_fill_the_other_quarters() {
        let tile = pack::get().grid.tile;
        let cell = Cell([0, 0, 0]);
        for (style, piece, expected) in [
            (
                0,
                "floor_tile_small_corner",
                [
                    (Corner::NE, 2),
                    (Corner::SE, 1),
                    (Corner::SW, 0),
                    (Corner::NW, 3),
                ],
            ),
            (
                1,
                "floor_dirt_small_corner",
                [
                    (Corner::NE, 0),
                    (Corner::SE, 3),
                    (Corner::SW, 2),
                    (Corner::NW, 1),
                ],
            ),
        ] {
            let FloorRecipe::Mixed {
                small,
                small_fallback,
                ..
            } = &styles()[style].recipe
            else {
                panic!("expected a Mixed recipe");
            };
            for (corner, rotation) in expected {
                let mut e = editor();
                e.apply_floor_action(cell_selection(cell), FloorAction::Create);
                e.paint_floor(cell_selection(cell), style);
                assert_eq!(e.set_corner(cell, Some(corner)), Ok(true));
                let objects = floor_objects(&e.snapshot());
                assert_eq!(objects.len(), 4, "{objects:?}");
                let (sx, sz) = corner.sign();
                let quarter = cell.center() + Vec3::new(sx, 0., sz) * tile / 4.;
                for p in &objects {
                    let at = Vec3::from_array(p.position);
                    let offset = (at - cell.center()).abs();
                    assert!(offset.distance(Vec3::new(1., 0., 1.) * tile / 4.) < 1e-5);
                    if at.distance(quarter) < 1e-5 {
                        assert_eq!((p.asset.as_str(), p.rotation), (piece, rotation as f32));
                    } else {
                        assert!(
                            small.contains(&p.asset) || small_fallback.as_ref() == Some(&p.asset),
                            "{}",
                            p.asset
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn grate_corners_use_quarter_tiles_and_never_join_a_block() {
        let mut e = editor();
        e.apply_floor_action(rect(0, 0, 1, 1), FloorAction::Create);
        e.paint_floor(rect(0, 0, 1, 1), 4);
        assert_eq!(e.set_corner(Cell([0, 0, 0]), Some(Corner::NW)), Ok(true));
        let objects = floor_objects(&e.snapshot());
        let count = |asset: &str| objects.iter().filter(|p| p.asset == asset).count();
        assert_eq!(count("floor_tile_small"), 3);
        assert_eq!(count("floor_tile_small_corner"), 1);
        assert_eq!(count("floor_tile_big_grate"), 3);
        assert_eq!(count("floor_tile_extralarge_grates"), 0);
        assert_eq!(objects.len(), 7);
    }

    #[test]
    fn a_corner_changes_only_its_own_cell() {
        let mut e = editor();
        e.apply_floor_action(rect(0, 0, 3, 3), FloorAction::Create);
        let before = e.snapshot();
        let cell = Cell([3, 0, 0]);
        assert_eq!(e.set_corner(cell, Some(Corner::NE)), Ok(true));
        let after = e.snapshot();
        for other in rooms::rectangle(Cell([0, 0, 0]), Cell([3, 0, 3])).unwrap() {
            if other != cell {
                assert_eq!(
                    floor_in(&before, other),
                    floor_in(&after, other),
                    "{other:?}"
                );
            }
        }
        assert_ne!(floor_in(&before, cell), floor_in(&after, cell));
    }

    #[test]
    fn packs_without_corner_pieces_ignore_corners() {
        let tiny = Pack::load(
            &std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("src/testdata/tiny_pack.ron"),
        )
        .unwrap();
        assert!(tiny.floors.styles.iter().all(|s| s.corner.is_none()));
        let mut e = editor();
        e.apply_floor_action(rect(0, 0, 1, 1), FloorAction::Create);
        let plain = placements_with(&tiny, &e.snapshot());
        e.floors.insert(
            Cell([0, 0, 0]),
            Patch {
                style: 0,
                corner: Some(Corner::NW),
                ceiling: None,
            },
        );
        assert!(open_edges_with(&tiny, &e.floors).is_empty());
        assert_eq!(placements_with(&tiny, &e.snapshot()), plain);
    }

    #[test]
    fn cut_overlap_follows_the_missing_triangle() {
        let mut floors = Overrides::new();
        let cell = Cell([0, 0, 0]);
        floors.insert(
            cell,
            Patch {
                style: 0,
                corner: Some(Corner::NE),
                ceiling: None,
            },
        );
        // The NE vertex is at (2, -2); the hypotenuse runs from (0, -2) to (2, 0).
        let at = |x: f32, z: f32, half: f32| {
            cut_overlaps(
                &floors,
                Vec3::new(x - half, 0., z - half),
                Vec3::new(x + half, 1., z + half),
                0.,
            )
        };
        assert!(at(1.5, -1.5, 0.1));
        assert!(!at(-1., 1., 0.4));
        assert!(!at(0.5, -0.5, 0.2));
        assert!(at(0.9, -0.9, 0.2));
        // Outside the cell beyond the corner is not the triangle.
        assert!(!at(2.5, -2.5, 0.2));
        // Another storey is unaffected.
        assert!(!cut_overlaps(
            &floors,
            Vec3::new(1., 4., -2.),
            Vec3::new(2., 5., -1.),
            4.
        ));
    }

    #[test]
    fn fixture_recipe_drives_floor_assets() {
        let text = std::fs::read_to_string(pack::test_manifest()).unwrap();
        let start = text.find("    floors: (").unwrap();
        let fixture = format!(
            "{}{}",
            &text[..start],
            r#"    floors: (styles: [
        (label: "Stone", safe_spawn: true, recipe: Mixed(
            large: "floor_tile_large", large_every: 3, subdivide: 2, rotate: true,
            small: ["floor_tile_small"])),
        (label: "Fixture", safe_spawn: true,
            recipe: Single(asset: "fixture_floor", rotate: false)),
    ]),
)
"#
        );
        let fixture = Pack::parse(&fixture, std::path::PathBuf::new()).unwrap();
        assert_eq!(fixture.floors.styles.len(), 2);
        let mut e = editor();
        let sel = selection(2, 1);
        e.apply_floor_action(sel, FloorAction::Create);
        assert!(e.paint_floor(sel, 1));
        let floors: Vec<_> = placements_with(&fixture, &e.snapshot())
            .into_iter()
            .filter(|p| p.role == Role::Floor)
            .collect();
        assert_eq!(floors.len(), 6);
        assert!(
            floors
                .iter()
                .all(|p| p.asset == "fixture_floor" && p.rotation == 0.)
        );
    }

    #[test]
    fn ceilings_hang_one_storey_up_except_under_a_floor() {
        let pack =
            crate::pack::Pack::load(&crate::project_root().join("packs/scifi_pack.ron")).unwrap();
        assert!(!pack.ceilings.styles.is_empty());
        let step = pack.grid.floor_step;
        let ceiling = Patch {
            ceiling: Some(0),
            ..DEFAULT
        };
        let (a, b) = (Cell([0, 0, 0]), Cell([1, 0, 0]));
        let level = Snapshot {
            layers: Default::default(),
            spawn: None,
            // The cell above `b` is a room, whose own floor is `b`'s ceiling.
            rooms: BTreeSet::from([a, b, Cell([1, step, 0])]),
            regions: vec![],
            walls: Default::default(),
            stairs: BTreeSet::new(),
            floors: Overrides::from([(a, ceiling), (b, ceiling)]),
            props: vec![],
        };
        let ceilings: Vec<_> = placements_with(&pack, &level)
            .into_iter()
            .filter(|p| p.role == Role::Ceiling)
            .collect();
        assert_eq!(ceilings.len(), 1);
        assert_eq!(ceilings[0].asset, pack.ceilings.styles[0].asset);
        assert_eq!(ceilings[0].position, [0., step as f32, 0.]);
        // It belongs to the storey below, for floor visibility.
        assert_eq!(ceilings[0].floor, 0.);
    }

    #[test]
    fn ceilings_are_stored_beside_floor_styles() {
        let mut floors = Overrides::new();
        let cell = Cell([0, 0, 0]);
        set(
            &mut floors,
            cell,
            Patch {
                ceiling: Some(1),
                ..DEFAULT
            },
        );
        assert_eq!(floors[&cell].ceiling, Some(1));
        set(&mut floors, cell, DEFAULT);
        assert!(floors.is_empty());
        // The bundled pack has no ceilings, so painting one is refused and
        // pruning drops any that a level names.
        let level = Snapshot {
            layers: Default::default(),
            spawn: None,
            rooms: BTreeSet::from([cell]),
            regions: vec![],
            walls: Default::default(),
            stairs: BTreeSet::new(),
            floors: Overrides::new(),
            props: vec![],
        };
        let selection = crate::FloorSelection {
            start: cell,
            end: cell,
        };
        assert!(paint_ceiling(&level, selection, Some(0)).is_err());
        let mut floors = Overrides::from([(
            cell,
            Patch {
                style: 1,
                corner: None,
                ceiling: Some(0),
            },
        )]);
        prune(&mut floors, &level.rooms, &level.stairs);
        assert_eq!(floors[&cell].ceiling, None);
        assert_eq!(floors[&cell].style, 1);
    }
}
