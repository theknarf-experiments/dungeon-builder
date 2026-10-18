//! Free-positioned pack props, shared by rendering, picking, validation and physics.
use crate::*;
use std::sync::OnceLock;

pub const PAGE_SIZE: usize = 6;
pub const TYPES: &[(&str, &str)] = &[
    ("chest", "Chest"),
    ("chest_gold", "Gold chest"),
    ("barrel_large", "Barrel"),
    ("barrel_small", "Small barrel"),
    ("crates_stacked", "Stacked crates"),
    ("chair", "Chair"),
    ("table_small", "Small table"),
    ("table_medium", "Table"),
    ("bed_frame", "Bed"),
    ("pillar", "Pillar"),
];
#[derive(Clone, Debug, PartialEq)]
pub struct Prop {
    pub kind: usize,
    pub position: [f32; 3],
    pub rotation: u8,
}
type Bounds = (Vec3, Vec3);
fn model_bounds(kind: usize) -> Option<Bounds> {
    static BOUNDS: OnceLock<Result<Vec<Bounds>, String>> = OnceLock::new();
    BOUNDS
        .get_or_init(|| {
            TYPES
                .iter()
                .map(|(asset, _)| physics::model_bounds(asset))
                .collect()
        })
        .as_ref()
        .ok()?
        .get(kind)
        .copied()
}
impl Prop {
    fn placement(&self) -> Option<Placement> {
        let (min, max) = model_bounds(self.kind)?;
        let center = (min + max) * 0.5;
        let rotation = Quat::from_rotation_y(self.rotation as f32 * std::f32::consts::FRAC_PI_2);
        let offset = rotation * Vec3::new(center.x, min.y, center.z);
        Some(Placement {
            asset: TYPES.get(self.kind)?.0.into(),
            position: (Vec3::from_array(self.position) + Vec3::Y * 0.05 - offset).to_array(),
            rotation: self.rotation,
        })
    }
    pub fn bounds(&self) -> Option<Bounds> {
        let (min, max) = model_bounds(self.kind)?;
        let size = max - min;
        let half = if self.rotation.is_multiple_of(2) {
            size * 0.5
        } else {
            Vec3::new(size.z, size.y, size.x) * 0.5
        };
        let center = Vec3::from_array(self.position) + Vec3::Y * (0.05 + size.y * 0.5);
        Some((center - half, center + half))
    }
}
fn overlap(a: Bounds, b: Bounds) -> bool {
    a.0.cmplt(b.1).all() && b.0.cmplt(a.1).all()
}
fn support_cells(prop: &Prop) -> Vec<Cell> {
    let Some((min, max)) = prop.bounds() else {
        return vec![];
    };
    let start = Cell::from_point(min + Vec3::splat(0.001), prop.position[1] as i32);
    let end = Cell::from_point(max - Vec3::splat(0.001), prop.position[1] as i32);
    rooms::rectangle(start, end).unwrap_or_default()
}
fn spawn_overlap(prop: &Prop, cell: Cell) -> bool {
    prop.bounds().is_some_and(|bounds| {
        overlap(
            bounds,
            (
                cell.center() + Vec3::new(-0.4, 0., -0.4),
                cell.center() + Vec3::new(0.4, 1.85, 0.4),
            ),
        )
    })
}
pub fn blocks_spawn(props: &[Prop], cell: Cell) -> bool {
    props.iter().any(|p| spawn_overlap(p, cell))
}
pub fn validate(level: &Snapshot, prop: &Prop, ignore: Option<usize>) -> Result<(), &'static str> {
    if prop.kind >= TYPES.len()
        || prop.rotation >= 4
        || !Vec3::from_array(prop.position).is_finite()
    {
        return Err("Invalid prop");
    }
    let bounds = prop.bounds().ok_or("Prop model unavailable")?;
    let cells = support_cells(prop);
    if cells.is_empty()
        || cells.iter().any(|c| {
            !c.in_bounds() || !level.rooms.contains(c) || !floors::safe_spawn(&level.floors, *c)
        })
    {
        return Err("Place on solid room floor");
    }
    if cells
        .iter()
        .any(|c| level.stairs.iter().any(|s| s.required_cells().contains(c)))
    {
        return Err("Keep stairs and landings clear");
    }
    if level.spawn.is_some_and(|c| spawn_overlap(prop, c)) {
        return Err("Keep the spawn point clear");
    }
    let edges = rooms::wall_edges(&level.rooms, &level.regions, &level.stairs);
    if edges.iter().any(|e| {
        let half = if e.axis == 0 {
            Vec3::new(2., 2., 0.16)
        } else {
            Vec3::new(0.16, 2., 2.)
        };
        let center = e.center() + Vec3::Y * 2.;
        overlap(bounds, (center - half, center + half))
    }) {
        return Err("Prop overlaps a wall");
    }
    if level
        .props
        .iter()
        .enumerate()
        .any(|(i, p)| Some(i) != ignore && p.bounds().is_some_and(|b| overlap(bounds, b)))
    {
        return Err("Prop overlaps another prop");
    }
    Ok(())
}
pub fn prune(level: &mut Snapshot) {
    let old = std::mem::take(&mut level.props);
    for prop in old {
        if validate(level, &prop, None).is_ok() {
            level.props.push(prop);
        }
    }
}
pub fn floor_height(placement: &Placement) -> f32 {
    TYPES
        .iter()
        .position(|(asset, _)| *asset == placement.asset)
        .and_then(model_bounds)
        .map_or(placement.position[1], |(min, _)| {
            (placement.position[1] - 0.05 + min.y).round()
        })
}
pub fn placements(level: &Snapshot) -> Vec<Placement> {
    let mut out = floors::placements(level);
    out.extend(level.props.iter().filter_map(Prop::placement));
    out
}
pub fn pick(editor: &Editor, origin: Vec3, direction: Vec3) -> Option<usize> {
    let wall_distance = walls::pick_edge(
        origin,
        direction,
        &rooms::wall_edges(&editor.rooms, &editor.regions, &editor.stairs),
        editor.height,
    )
    .and_then(|e| walls::edge_distance(origin, direction, e))
    .unwrap_or(f32::INFINITY);
    editor
        .props
        .iter()
        .enumerate()
        .filter(|(_, p)| p.position[1] == editor.height as f32)
        .filter_map(|(i, p)| {
            let (min, max) = p.bounds()?;
            let distance = walls::ray_box(origin, direction, min, max)?;
            (distance < wall_distance).then_some((i, distance))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}
pub fn draw(gizmos: &mut Gizmos, editor: &Editor, tool: &RoomTool) {
    if let Some(prop) = tool.selected_prop.and_then(|i| editor.props.get(i)) {
        outline(gizmos, prop, Color::srgb(1., 0.7, 0.2));
    }
    if let Some(prop) = &tool.prop_preview {
        let color = if validate(&editor.snapshot(), prop, tool.moving_prop).is_ok() {
            Color::srgb(0.3, 1., 0.5)
        } else {
            Color::srgb(1., 0.2, 0.2)
        };
        outline(gizmos, prop, color);
    }
}
fn outline(gizmos: &mut Gizmos, prop: &Prop, color: Color) {
    if let Some((min, max)) = prop.bounds() {
        gizmos.cube(
            Transform::from_translation((min + max) * 0.5)
                .with_scale(max - min + Vec3::splat(0.04)),
            color,
        );
        gizmos.arrow(
            Vec3::from_array(prop.position) + Vec3::Y * 0.2,
            Vec3::from_array(prop.position)
                + Vec3::Y * 0.2
                + Quat::from_rotation_y(prop.rotation as f32 * std::f32::consts::FRAC_PI_2)
                    * Vec3::Z,
            color,
        );
    }
}
#[derive(Component)]
pub(crate) struct Preview(usize);
pub fn preview(
    mut commands: Commands,
    server: Res<AssetServer>,
    tool: Res<RoomTool>,
    editor: Res<Editor>,
    play: Res<playtest::Playtest>,
    mut previews: Query<(Entity, &Preview, &mut Transform, &mut Visibility)>,
) {
    let candidate = tool
        .prop_preview
        .as_ref()
        .filter(|p| !play.active && validate(&editor.snapshot(), p, tool.moving_prop).is_ok());
    let mut found = false;
    for (entity, kind, mut transform, mut visible) in &mut previews {
        if let Some(prop) = candidate.filter(|p| p.kind == kind.0) {
            if let Some(p) = prop.placement() {
                *transform = Transform::from_translation(Vec3::from_array(p.position))
                    .with_rotation(Quat::from_rotation_y(
                        p.rotation as f32 * std::f32::consts::FRAC_PI_2,
                    ));
                *visible = Visibility::Inherited;
                found = true;
            }
        } else {
            commands.entity(entity).despawn();
        }
    }
    if !found
        && let Some(prop) = candidate
        && let Some(p) = prop.placement()
    {
        commands.spawn((
            Preview(prop.kind),
            WorldAssetRoot(server.load(format!("{}.gltf#Scene0", p.asset))),
            Transform::from_translation(Vec3::from_array(p.position)).with_rotation(
                Quat::from_rotation_y(p.rotation as f32 * std::f32::consts::FRAC_PI_2),
            ),
            Visibility::Inherited,
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn editor() -> Editor {
        let mut e = Editor {
            spawn: None,
            height: 0,
            undo: vec![],
            rooms: BTreeSet::new(),
            regions: vec![],
            walls: Default::default(),
            stairs: BTreeSet::new(),
            floors: Default::default(),
            props: vec![],
            status: String::new(),
        };
        e.apply_floor_action(
            FloorSelection {
                start: Cell([-1, 0, -1]),
                end: Cell([1, 0, 1]),
            },
            FloorAction::Create,
        );
        e
    }
    fn prop(kind: usize, x: f32, z: f32) -> Prop {
        Prop {
            kind,
            position: [x, 0., z],
            rotation: 0,
        }
    }
    #[test]
    fn free_placement_multiple_props_per_cell_move_rotate_remove_and_undo() {
        let mut e = editor();
        let a = prop(3, -0.83, -0.62);
        let b = prop(3, 0.81, 0.74);
        assert!(e.place_prop(a.clone(), None));
        assert!(e.place_prop(b.clone(), None));
        assert_eq!(e.props[0].position, [-0.83, 0., -0.62]);
        assert_eq!(
            Cell::from_point(Vec3::from_array(a.position), 0),
            Cell::from_point(Vec3::from_array(b.position), 0)
        );
        let before = e.snapshot();
        let moved = Prop {
            rotation: 1,
            ..prop(3, 3.17, 0.29)
        };
        assert!(e.place_prop(moved.clone(), Some(0)));
        assert_eq!(e.props[0], moved);
        let snapshot = e.undo.pop().unwrap();
        e.restore(snapshot);
        assert_eq!(e.snapshot(), before);
        assert!(e.remove_prop(0));
        assert_eq!(e.props, vec![b]);
        let snapshot = e.undo.pop().unwrap();
        e.restore(snapshot);
        assert_eq!(e.snapshot(), before);
        let steps = e.undo.len();
        assert!(!e.place_prop(a, Some(0)));
        assert!(!e.place_prop(prop(0, 0., 0.), Some(99)));
        assert_eq!(e.undo.len(), steps);
    }
    #[test]
    fn placement_rejects_missing_floor_overlap_walls_spawn_and_stairs() {
        let mut e = editor();
        assert!(!e.place_prop(prop(0, 20., 0.), None));
        assert!(!e.place_prop(prop(0, 5.1, 0.), None));
        e.spawn = Some(Cell([0, 0, 0]));
        assert!(!e.place_prop(prop(0, 0., 0.), None));
        e.spawn = None;
        assert!(e.place_prop(prop(0, 0., 0.), None));
        assert!(!e.valid_spawn(Cell([0, 0, 0])));
        assert!(!e.place_prop(prop(3, 0., 0.), None));
        e.remove_prop(0);
        e.apply_floor_action(
            FloorSelection {
                start: Cell([0, 0, 0]),
                end: Cell([0, 0, 0]),
            },
            FloorAction::Stairs,
        );
        assert!(!e.place_prop(prop(3, 0., 0.), None));
        assert!(!e.place_prop(prop(3, 0., 4.), None));
    }
    #[test]
    fn floor_edits_prune_supported_props_and_undo_restores_them() {
        let mut e = editor();
        let selected = FloorSelection {
            start: Cell([0, 0, 0]),
            end: Cell([0, 0, 0]),
        };
        e.place_prop(prop(0, 0., 0.), None);
        let before = e.snapshot();
        e.apply_floor_action(selected, FloorAction::Remove);
        assert!(e.props.is_empty());
        let snapshot = e.undo.pop().unwrap();
        e.restore(snapshot);
        assert_eq!(e.snapshot(), before);
        e.paint_floor(selected, 5);
        assert!(e.props.is_empty());
        let snapshot = e.undo.pop().unwrap();
        e.restore(snapshot);
        assert_eq!(e.snapshot(), before);
        e.apply_floor_action(selected, FloorAction::Stairs);
        assert!(e.props.is_empty());
    }
    #[test]
    fn models_are_centered_grounded_rotated_and_pickable_on_their_floor() {
        let mut e = editor();
        for kind in 0..TYPES.len() {
            for rotation in 0..4 {
                let p = Prop {
                    rotation,
                    ..prop(kind, 0.37, -0.29)
                };
                let (min, max) = p.bounds().unwrap();
                assert!(((min + max).x * 0.5 - 0.37).abs() < 0.0001);
                assert!((min.y - 0.05).abs() < 0.0001);
                let placement = p.placement().unwrap();
                assert!((floor_height(&placement) - 0.).abs() < 0.0001);
                assert!(e.place_prop(p.clone(), None));
                assert_eq!(pick(&e, Vec3::new(0.37, 8., -0.29), -Vec3::Y), Some(0));
                e.height = 4;
                assert_eq!(pick(&e, Vec3::new(0.37, 8., -0.29), -Vec3::Y), None);
                e.height = 0;
                e.remove_prop(0);
            }
        }
    }
    #[test]
    fn props_block_the_playtest_character_and_removal_clears_collision() {
        let mut e = editor();
        e.place_prop(prop(0, 0., 0.), None);
        let scene = physics::CollisionWorld::from_level(&e.snapshot(), &BTreeSet::new()).unwrap();
        let mut c = physics::Character::at(Vec3::new(-2., 0.15, 0.));
        for _ in 0..60 {
            c.step(&scene, Vec3::X * 3., false, 1. / 60.);
        }
        assert!(
            c.feet.x < -0.9,
            "character passed through chest: {:?}",
            c.feet
        );
        e.remove_prop(0);
        let scene = physics::CollisionWorld::from_level(&e.snapshot(), &BTreeSet::new()).unwrap();
        let mut c = physics::Character::at(Vec3::new(-2., 0.15, 0.));
        for _ in 0..60 {
            c.step(&scene, Vec3::X * 3., false, 1. / 60.);
        }
        assert!(c.feet.x > 0.5);
    }
    #[test]
    fn picker_arms_free_placement_and_selected_prop_controls_preserve_rooms() {
        let mut e = editor();
        let mut tool = RoomTool::default();
        tool.toggle_props();
        assert!(tool.props_open);
        assert!(tool.selected_floor.is_none());
        let y = INSPECTOR_TOP + 16.;
        let width = 1440.;
        prop_picker::click(&mut e, &mut tool, Vec2::new(width - 50., y + 70.), width);
        assert_eq!(tool.placing_prop, Some(0));
        e.place_prop(prop(0, 0.37, -0.29), None);
        tool.placing_prop = None;
        tool.selected_prop = Some(0);
        prop_picker::click(&mut e, &mut tool, Vec2::new(width - 220., y + 250.), width);
        assert_eq!(tool.moving_prop, Some(0));
        tool.cancel_props();
        tool.selected_prop = Some(0);
        assert!(prop_picker::click(
            &mut e,
            &mut tool,
            Vec2::new(width - 50., y + 280.),
            width
        ));
        assert!(e.props.is_empty());
        assert_eq!(e.rooms.len(), 9);
    }
}
