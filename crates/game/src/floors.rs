//! Store floor intent per cell; generate native-sized models from room topology.
use crate::{
    FloorSelection, Placement, Snapshot,
    rooms::{self, Cell, Stair},
};
use bevy::prelude::*;
use std::collections::{BTreeMap, BTreeSet};

pub struct Style {
    pub label: &'static str,
    pub safe_spawn: bool,
}
pub const STYLES: &[Style] = &[
    Style {
        label: "Stone",
        safe_spawn: true,
    },
    Style {
        label: "Dirt",
        safe_spawn: true,
    },
    Style {
        label: "Wood",
        safe_spawn: true,
    },
    Style {
        label: "Dark wood",
        safe_spawn: true,
    },
    Style {
        label: "Grate",
        safe_spawn: true,
    },
    Style {
        label: "Open grate",
        safe_spawn: false,
    },
    Style {
        label: "Spikes",
        safe_spawn: false,
    },
];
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
    if style >= STYLES.len() || !eligible(level, selection) {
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
    STYLES[kind(floors, cell)].safe_spawn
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
    });
}
pub fn placements(level: &Snapshot) -> Vec<Placement> {
    let mut out = rooms::placements(&level.rooms, &level.walls, &level.stairs, &level.regions);
    out.retain(|p| p.asset != "floor_tile_large");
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
        let rotation = (h % 4) as u8;
        if level.stairs.iter().any(|s| s.base == cell) {
            emit(&mut out, "floor_tile_large", center, 0);
            continue;
        }
        match style {
            4 | 5 => {
                let [x, y, z] = cell.0;
                let block = [
                    Cell([x, y, z + 1]),
                    Cell([x + 1, y, z]),
                    Cell([x + 1, y, z + 1]),
                ];
                // Wide grate sections never span material boundaries, rooms, or stair openings.
                let fits = block.iter().all(|c| {
                    remaining.contains(c)
                        && kind(&level.floors, *c) == style
                        && owners.get(c) == owners.get(&cell)
                });
                let open = if style == 5 { "_open" } else { "" };
                if fits {
                    for c in block {
                        remaining.remove(&c);
                    }
                    emit(
                        &mut out,
                        &format!("floor_tile_extralarge_grates{open}"),
                        center + Vec3::new(2., 0., 2.),
                        0,
                    );
                } else {
                    emit(&mut out, &format!("floor_tile_big_grate{open}"), center, 0);
                }
            }
            6 => emit(&mut out, "floor_tile_big_spikes", center, rotation),
            _ => {
                // Larger slabs mix with 2m pieces; all options completely cover their cell.
                if h.is_multiple_of(3) {
                    let asset = match style {
                        1 => "floor_dirt_large",
                        2 => "floor_wood_large",
                        3 => "floor_wood_large_dark",
                        _ => "floor_tile_large",
                    };
                    emit(
                        &mut out,
                        asset,
                        center,
                        if style >= 2 { 0 } else { rotation },
                    );
                } else {
                    for (i, (x, z)) in [(-1., -1.), (-1., 1.), (1., -1.), (1., 1.)]
                        .into_iter()
                        .enumerate()
                    {
                        let variant = h.wrapping_add((i as u32).wrapping_mul(0x9e3779b9));
                        let asset = match style {
                            1 => [
                                "floor_dirt_small_A",
                                "floor_dirt_small_B",
                                "floor_dirt_small_C",
                                "floor_dirt_small_D",
                                "floor_dirt_small_weeds",
                            ][(variant % 5) as usize],
                            2 => "floor_wood_small",
                            3 => "floor_wood_small_dark",
                            _ => match variant % 12 {
                                0 => "floor_tile_small_broken_A",
                                1 => "floor_tile_small_broken_B",
                                2 => "floor_tile_small_weeds_A",
                                3 => "floor_tile_small_weeds_B",
                                _ => "floor_tile_small",
                            },
                        };
                        emit(
                            &mut out,
                            asset,
                            center + Vec3::new(x, 0., z),
                            if style >= 2 { 0 } else { (variant % 4) as u8 },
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
            .filter(|p| p.asset.starts_with("floor_"))
            .collect()
    }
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
        for (style, definition) in STYLES.iter().enumerate() {
            e.paint_floor(sel, style);
            let objects = floor_objects(&e.snapshot());
            let area: usize = objects
                .iter()
                .map(|p| {
                    if p.asset.contains("extralarge") {
                        64
                    } else if p.asset.contains("small") {
                        4
                    } else {
                        16
                    }
                })
                .sum();
            assert_eq!(
                area, 144,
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
}
