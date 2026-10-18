//! Store floor intent per cell; generate native-sized models from room topology.
use crate::{
    FloorSelection, Placement, Role, Snapshot,
    pack::{self, FloorRecipe, FloorStyleDef, Pack},
    rooms::{self, Cell, Stair},
};
use bevy::prelude::*;
use std::collections::{BTreeMap, BTreeSet};

/// Floor styles of the installed pack, in editor order. Index 0 is the default.
pub fn styles() -> &'static [FloorStyleDef] {
    &pack::get().floors.styles
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Patch {
    pub style: usize,
}
pub type Overrides = BTreeMap<Cell, Patch>;
pub fn eligible(level: &Snapshot, selection: FloorSelection) -> bool {
    selection.cells().is_some_and(|cells| {
        cells.iter().all(|c| {
            level.rooms.contains(c)
                && !level
                    .stairs
                    .iter()
                    .any(|s| s.base == *c || s.opening() == *c)
        })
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
        if style == 0 {
            next.remove(&cell);
        } else {
            next.insert(cell, Patch { style });
        }
    }
    Ok(next)
}
pub fn prune(floors: &mut Overrides, cells: &BTreeSet<Cell>, stairs: &BTreeSet<Stair>) {
    floors.retain(|c, _| {
        cells.contains(c) && !stairs.iter().any(|s| s.base == *c || s.opening() == *c)
    });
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
        rotation,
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
    );
    let openings: BTreeSet<_> = level.stairs.iter().map(|s| s.opening()).collect();
    let mut remaining: BTreeSet<_> = level.rooms.difference(&openings).copied().collect();
    let owners: BTreeMap<_, _> = level
        .regions
        .iter()
        .enumerate()
        .flat_map(|(i, r)| r.iter().map(move |c| (*c, i)))
        .collect();
    while let Some(cell) = remaining.pop_first() {
        let style = kind(&level.floors, cell);
        let h = seed(cell);
        let center = cell.center();
        let turn = |rotate: bool, v: u32| if rotate { (v % 4) as u8 } else { 0 };
        if level.stairs.iter().any(|s| s.base == cell) {
            emit(&mut out, &pack.stairs.under_floor, center, 0);
            continue;
        }
        match &pack.floors.styles[style].recipe {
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
                        && kind(&level.floors, *c) == style
                        && owners.get(c) == owners.get(&cell)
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
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Editor, FloorAction};
    fn editor() -> Editor {
        Editor {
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
                })
                .sum();
            assert_eq!(
                area,
                9. * tile * tile,
                "incorrect native coverage for {}",
                definition.label
            );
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

    #[test]
    fn fixture_recipe_drives_floor_assets() {
        let text = std::fs::read_to_string(pack::default_path()).unwrap();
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
                .all(|p| p.asset == "fixture_floor" && p.rotation == 0)
        );
    }
}
