//! Characterisation tests that pin the generated level output for the bundled pack.
//!
//! `busy_editor` builds a level touching every placement branch (all junction
//! types, every wall style, all stair rotations and styles, every floor recipe
//! and every prop). The goldens in `src/testdata` must stay byte-identical; regenerate
//! them with `UPDATE_GOLDEN=1` only when output is meant to change.
use crate::{
    Editor, FloorAction, FloorSelection, physics, props,
    rooms::{self, Cell, Corner, Stair, StairStyle},
    walls::{WallOverrides, WallStyle},
};
use std::collections::BTreeSet;

fn rect(x0: i32, z0: i32, x1: i32, z1: i32, y: i32) -> FloorSelection {
    FloorSelection {
        start: Cell([x0, y, z0]),
        end: Cell([x1, y, z1]),
    }
}

pub(crate) fn busy_editor() -> Editor {
    let mut e = Editor {
        layers: Default::default(),
        editing: None,
        spawn: None,
        height: 0,
        undo: vec![],
        rooms: BTreeSet::new(),
        regions: vec![],
        walls: WallOverrides::new(),
        stairs: BTreeSet::new(),
        floors: crate::floors::Overrides::new(),
        props: vec![],
        status: String::new(),
    };
    // Rooms: A and B touch along a shared boundary (tee junctions), D touches B only
    // diagonally (a crossing), C stands alone and U sits above part of A.
    for (x0, z0, x1, z1, y) in [
        (0, 0, 11, 8, 0),    // A
        (12, 4, 15, 10, 0),  // B
        (20, 0, 23, 3, 0),   // C
        (16, 11, 18, 13, 0), // D
        (0, 0, 2, 2, 4),     // U
    ] {
        assert!(e.apply_floor_action(rect(x0, z0, x1, z1, y), FloorAction::Create));
    }
    // Stairs in every rotation; add_stair creates the upper landings.
    for (base, rotation) in [
        (Cell([21, 0, 1]), 0),
        (Cell([17, 0, 12]), 1),
        (Cell([22, 0, 2]), 2),
        (Cell([10, 0, 6]), 3),
    ] {
        rooms::add_stair(
            &mut e.rooms,
            &mut e.stairs,
            Stair::new(base, rotation),
            &mut e.regions,
        )
        .expect("golden stair");
    }
    // Walls: spread every non-plain style over the ground-floor edges.
    let edges: Vec<_> = e
        .wall_edges()
        .into_iter()
        .filter(|edge| edge.vertex.0[1] == 0)
        .collect();
    let styles = WallStyle::count() - 1;
    let chosen: Vec<_> = edges.iter().step_by(4).take(styles).copied().collect();
    assert_eq!(chosen.len(), styles);
    for (edge, style) in chosen.into_iter().zip(WallStyle::all().skip(1)) {
        assert!(e.convert_wall(edge, style));
    }
    // Floors: a 3x3 patch of each style, a grate block beside a grate strip (block
    // fit and single fallback), and open grates crossing the A/B room boundary.
    for (style, (x0, z0, x1, z1)) in [
        (1, (0, 0, 2, 2)),
        (2, (3, 0, 5, 2)),
        (3, (6, 0, 8, 2)),
        (4, (0, 3, 2, 5)),
        (5, (3, 3, 5, 5)),
        (6, (6, 3, 8, 5)),
        (4, (0, 6, 1, 7)),
        (4, (2, 6, 2, 8)),
        (5, (11, 4, 12, 5)),
    ] {
        assert!(e.paint_floor(rect(x0, z0, x1, z1, 0), style));
    }
    // Corners, after walls so the wall styles keep their edges: open cuts on
    // outer room corners (Stone and Wood from the recipe's small pieces, Grate
    // and Spikes with quarter tiles) and a dirt edge inside the Dirt patch.
    for (style, (x0, z0, x1, z1, y)) in [
        (2, (23, 0, 23, 0, 0)),
        (4, (1, 1, 2, 2, 4)),
        (6, (18, 13, 18, 13, 0)),
    ] {
        assert!(e.paint_floor(rect(x0, z0, x1, z1, y), style));
    }
    for (cell, corner) in [
        (Cell([11, 0, 0]), Corner::NE),
        (Cell([1, 0, 1]), Corner::NE),
        (Cell([23, 0, 0]), Corner::NE),
        (Cell([2, 4, 2]), Corner::SE),
        (Cell([18, 0, 13]), Corner::SE),
    ] {
        assert_eq!(e.set_corner(cell, Some(corner)), Ok(true), "{cell:?}");
    }
    // Every non-default stair style in room E, added last so the rooms, walls and
    // floors above keep their output. Upper rooms beside the Stone and Wide
    // stairwells keep the walls hiding Stone's overhang and the Wide stairwell's
    // floorless side cells in the fixture; Long and Wood cover two cells.
    for (x0, z0, x1, z1, y) in [
        (30, 0, 46, 4, 0), // E
        (30, 0, 32, 2, 4), // over Stone
        (33, 0, 37, 2, 4), // over Wide
    ] {
        assert!(e.apply_floor_action(rect(x0, z0, x1, z1, y), FloorAction::Create));
    }
    for (id, base) in [
        ("Stone", Cell([31, 0, 2])),
        ("Wide", Cell([35, 0, 2])),
        ("Long", Cell([40, 0, 1])),
        ("Wood", Cell([43, 0, 1])),
        ("Walled", Cell([45, 0, 2])),
        ("WallLeft", Cell([38, 0, 2])),
        ("WallRight", Cell([46, 0, 2])),
    ] {
        let stair = Stair {
            style: rooms::stair_style(id),
            ..Stair::new(base, 0)
        };
        rooms::add_stair(&mut e.rooms, &mut e.stairs, stair, &mut e.regions)
            .unwrap_or_else(|err| panic!("golden {id} stair: {err}"));
    }
    // Props are pushed directly (no validation) so every kind is present.
    for k in 0..props::types().len() {
        let floor = if k == 9 { 4. } else { 0. };
        let y = floor + props::types()[k].mount.map_or(0., |m| m.height);
        e.props.push(props::Prop {
            origin: Default::default(),
            free: false,
            scale: 1.,
            kind: k,
            position: [0.5 + 2.5 * k as f32, y, 30.25],
            rotation: (k % 4) as f32,
        });
    }
    for r in 0..4u8 {
        e.props.push(props::Prop {
            origin: Default::default(),
            free: false,
            scale: 1.,
            kind: 0,
            position: [1.1 + 4. * r as f32, 0., 20.6],
            rotation: r as f32,
        });
    }
    e.spawn = Some(Cell([10, 0, 1]));
    e
}

/// Compare `actual` with `src/testdata/<file>`, or rewrite it when `UPDATE_GOLDEN` is set.
pub(crate) fn assert_golden(file: &str, actual: &str) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src/testdata")
        .join(file);
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::write(&path, actual).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
    if expected != actual {
        let (line, (want, got)) = expected
            .lines()
            .chain(std::iter::repeat("<eof>"))
            .zip(actual.lines().chain(std::iter::repeat("<eof>")))
            .enumerate()
            .find(|(_, (a, b))| a != b)
            .unwrap_or((0, ("<same lines>", "<same lines>")));
        panic!(
            "{file} differs at line {}:\n  expected: {want}\n  actual:   {got}",
            line + 1
        );
    }
}

#[test]
fn kaykit_placements_are_stable() {
    let e = busy_editor();
    let placements = props::placements(&e.snapshot());
    let mut text = String::new();
    for p in &placements {
        let [x, y, z] = p.position;
        text.push_str(&format!(
            "{} {:?} {:?} {:?} {} floor={:?} door={:?}\n",
            p.asset,
            x,
            y,
            z,
            p.rotation,
            p.floor,
            physics::door_edge(p)
        ));
    }
    let assets: BTreeSet<&str> = placements.iter().map(|p| p.asset.as_str()).collect();
    let mut expected: Vec<&str> = vec![
        "wall_half",
        "wall",
        "wall_corner",
        "wall_Tsplit",
        "wall_crossing",
        "stairs_narrow",
        "floor_tile_large",
        "floor_tile_small",
        "floor_tile_small_broken_A",
        "floor_tile_small_broken_B",
        "floor_tile_small_weeds_A",
        "floor_tile_small_weeds_B",
        "floor_dirt_large",
        "floor_dirt_small_A",
        "floor_dirt_small_B",
        "floor_dirt_small_C",
        "floor_dirt_small_D",
        "floor_dirt_small_weeds",
        "floor_wood_large",
        "floor_wood_small",
        "floor_wood_large_dark",
        "floor_wood_small_dark",
        "floor_tile_extralarge_grates",
        "floor_tile_extralarge_grates_open",
        "floor_tile_big_grate",
        "floor_tile_big_grate_open",
        "floor_tile_big_spikes",
        "floor_tile_small_corner",
        "floor_dirt_small_corner",
    ];
    expected.extend(WallStyle::all().filter(|s| !s.is_open()).map(|s| s.asset()));
    expected.extend(props::types().iter().map(|t| t.model()));
    expected.extend(StairStyle::all().map(|s| s.def().asset.as_str()));
    let missing: Vec<_> = expected.iter().filter(|a| !assets.contains(*a)).collect();
    assert!(missing.is_empty(), "fixture misses assets: {missing:?}");
    assert_golden("kaykit_placements.txt", &text);
}
