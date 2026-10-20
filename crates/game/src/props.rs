//! Pack props, shared by rendering, picking, validation and physics.
//!
//! A prop either stands on the floor, stands on top of another prop, (when its
//! pack entry has a `mount`) hangs on a wall section, or (with `hang`) hangs
//! from the ceiling. `Prop::position` is the model origin on a wall, and
//! otherwise the point under the model's centre on the floor or prop it stands
//! on, or for a ceiling prop on its storey's floor; the floor it belongs to is
//! derived.
use crate::pack::{Bounds, PropDef, WallMount};
use crate::*;

/// Prop types in gallery order; the index is the protocol kind.
pub fn types() -> &'static [PropDef] {
    &crate::pack::get().props
}
/// Kind of the prop type `id`. Panics on an unknown id.
#[cfg(test)]
pub fn kind(id: &str) -> usize {
    types()
        .iter()
        .position(|t| t.id == id)
        .unwrap_or_else(|| panic!("Unknown prop type {id}"))
}
#[derive(Clone, Debug, PartialEq)]
pub struct Prop {
    pub kind: usize,
    pub position: [f32; 3],
    /// Rotation about Y in fractional quarter turns (1.0 = 90 degrees).
    pub rotation: f32,
    /// Positive uniform scale relative to the authored model.
    pub scale: f32,
    /// Placed freely: allowed to run into walls and other props, as set
    /// dressing such as a rack wedged across a corridor.
    pub free: bool,
    /// The prefab layer item this prop was composed from.
    pub origin: crate::prefabs::Origin,
}
fn model_bounds(kind: usize) -> Option<Bounds> {
    crate::pack::get().prop_bounds(kind)
}
fn mount_of(kind: usize) -> Option<WallMount> {
    types().get(kind).and_then(|def| def.mount)
}
/// The gap below the ceiling of a prop kind that hangs from it.
pub fn hang_of(kind: usize) -> Option<f32> {
    types().get(kind).and_then(|def| def.hang)
}
fn quarter_turns(rotation: f32) -> Quat {
    Quat::from_rotation_y(rotation * std::f32::consts::FRAC_PI_2)
}
/// The storey (a multiple of `floor_step`) at or below world height `y`.
pub fn floor_level(y: f32) -> f32 {
    let step = crate::pack::get().grid.floor_step as f32;
    (y / step).floor() * step
}
/// Whether a floor prop at `y` stands on a storey floor rather than on another prop.
fn on_floor(y: f32) -> bool {
    y == floor_level(y)
}
impl Prop {
    pub fn mount(&self) -> Option<WallMount> {
        mount_of(self.kind)
    }
    /// The storey this prop belongs to: the floor its wall stands on, the floor
    /// it stands on, or the floor of the prop stack it rests on.
    pub fn floor(&self) -> f32 {
        match self.mount() {
            Some(mount) => floor_level(self.position[1] - mount.height),
            None => floor_level(self.position[1]),
        }
    }
    /// Gap between the stored y and the model's base: the pack's floor surface
    /// on a storey floor, nothing when resting on another prop or a wall, and
    /// up to just under the ceiling for a hanging prop.
    fn lift(&self) -> f32 {
        if let Some(hang) = hang_of(self.kind) {
            let height = model_bounds(self.kind).map_or(0., |(min, max)| max.y - min.y);
            crate::pack::get().grid.floor_step as f32 - hang - height * self.scale
        } else if self.mount().is_none() && on_floor(self.position[1]) {
            crate::pack::get().grid.floor_surface
        } else {
            0.
        }
    }
    /// The direction a wall-mounted prop faces (into the room).
    pub fn facing(&self) -> Vec3 {
        quarter_turns(self.rotation) * Vec3::Z
    }
    pub(crate) fn placement(&self) -> Option<Placement> {
        let def = types().get(self.kind)?;
        let (min, max) = model_bounds(self.kind)?;
        let rotation = quarter_turns(self.rotation);
        let position = if def.mount.is_some() {
            // The model is authored around its wall anchor; spawn it as stored.
            Vec3::from_array(self.position)
        } else {
            let center = (min + max) * 0.5;
            let offset = rotation * (Vec3::new(center.x, min.y, center.z) * self.scale);
            Vec3::from_array(self.position) + Vec3::Y * self.lift() - offset
        };
        Some(Placement {
            asset: def.model().into(),
            position: position.to_array(),
            rotation: self.rotation,
            scale: self.scale,
            role: Role::Prop(self.kind),
            floor: self.floor(),
        })
    }
    pub fn bounds(&self) -> Option<Bounds> {
        let (min, max) = model_bounds(self.kind)?;
        if self.mount().is_none() {
            let size = (max - min) * self.scale;
            let angle = self.rotation * std::f32::consts::FRAC_PI_2;
            let (sin, cos) = if self.rotation.fract() == 0. {
                if (self.rotation as i32).rem_euclid(2) == 0 {
                    (0., 1.)
                } else {
                    (1., 0.)
                }
            } else {
                (angle.sin().abs(), angle.cos().abs())
            };
            let half = Vec3::new(
                size.x * cos + size.z * sin,
                size.y,
                size.x * sin + size.z * cos,
            ) * 0.5;
            let center = Vec3::from_array(self.position) + Vec3::Y * (self.lift() + size.y * 0.5);
            return Some((center - half, center + half));
        }
        let placement = self.placement()?;
        let transform = Mat4::from_scale_rotation_translation(
            Vec3::splat(self.scale),
            quarter_turns(self.rotation),
            Vec3::from_array(placement.position),
        );
        let mut lo = Vec3::INFINITY;
        let mut hi = Vec3::NEG_INFINITY;
        for x in [min.x, max.x] {
            for y in [min.y, max.y] {
                for z in [min.z, max.z] {
                    let point = transform.transform_point3(Vec3::new(x, y, z));
                    lo = lo.min(point);
                    hi = hi.max(point);
                }
            }
        }
        Some((lo, hi))
    }
    fn contains_top(&self, point: Vec3) -> bool {
        let Some((min, max)) = model_bounds(self.kind) else {
            return false;
        };
        let Some(placement) = self.placement() else {
            return false;
        };
        let local = quarter_turns(self.rotation).inverse()
            * (point - Vec3::from_array(placement.position))
            / self.scale;
        (min.x - 0.0001..=max.x + 0.0001).contains(&local.x)
            && (min.z - 0.0001..=max.z + 0.0001).contains(&local.z)
    }
    /// Half extent of the model along a wall running in `axis` (0 = X, 1 = Z)
    /// when facing away from that wall.
    fn half_along_wall(&self, axis: u8) -> Option<f32> {
        let (min, max) = self.bounds()?;
        Some(if axis == 0 {
            (max.x - min.x) / 2.
        } else {
            (max.z - min.z) / 2.
        })
    }
}
/// Boxes closer than this along an axis only touch; it absorbs the rounding of
/// scaled bounds, so a scaled prop can rest on another.
const TOUCH: f32 = 1e-4;
fn overlap(a: Bounds, b: Bounds) -> bool {
    let touch = Vec3::splat(TOUCH);
    (a.0 + touch).cmplt(b.1).all() && (b.0 + touch).cmplt(a.1).all()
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
/// The prop (other than `ignore`) whose top surface a prop centred at `point` rests on.
fn support_prop(level: &Snapshot, point: Vec3, ignore: Option<usize>) -> Option<usize> {
    level.props.iter().enumerate().find_map(|(i, p)| {
        if Some(i) == ignore || hang_of(p.kind).is_some() {
            return None;
        }
        let (_, max) = p.bounds()?;
        let on_top = (max.y - point.y).abs() < 0.001 && p.contains_top(point);
        on_top.then_some(i)
    })
}
/// The highest prop top on storey `floor` under the point (x, z), for stacking.
pub fn support_at(level: &Snapshot, x: f32, z: f32, floor: f32) -> Option<f32> {
    level
        .props
        .iter()
        .filter(|p| p.floor() == floor && hang_of(p.kind).is_none())
        .filter(|p| p.contains_top(Vec3::new(x, 0., z)))
        .filter_map(|p| p.bounds())
        .map(|(_, max)| max.y)
        .max_by(f32::total_cmp)
}
/// Wall mounting: the wall section a mounted prop hangs on and the room cell it faces.
fn mounted_edge(level: &Snapshot, prop: &Prop, mount: WallMount) -> Result<Edge, &'static str> {
    let pack = crate::pack::get();
    let origin = Vec3::from_array(prop.position);
    let floor = prop.floor();
    if (origin.y - mount.height - floor).abs() > 0.001 {
        return Err("Wall props hang at their pack height");
    }
    if (prop.rotation - prop.rotation.round()).abs() > 0.001 {
        return Err("Wall props must face away from their wall");
    }
    let normal = prop.facing();
    let on_wall = origin - normal * mount.inset;
    let edge = Edge::nearest(on_wall, floor as i32);
    let expected_axis = if normal.x.abs() > 0.5 { 1 } else { 0 };
    if edge.axis != expected_axis {
        return Err("Wall props face away from their wall");
    }
    let center = edge.center();
    let offset = on_wall - center;
    let (along, across) = if edge.axis == 0 {
        (offset.x, offset.z)
    } else {
        (offset.z, offset.x)
    };
    if across.abs() > 0.01 {
        return Err("Keep wall props on the wall line");
    }
    let half = prop
        .half_along_wall(edge.axis)
        .ok_or("Prop model unavailable")?;
    if along.abs() + half > pack.half_tile() + 0.001 {
        return Err("Wall prop does not fit on this wall section");
    }
    if !level.wall_edges().contains(&edge) {
        return Err("Mount wall props on a wall");
    }
    if level.walls.get(&edge).is_some_and(|s| s.is_open()) {
        return Err("That wall section is open");
    }
    let facing_cell = Cell::from_point(on_wall + normal * pack.half_tile(), floor as i32);
    if !level.rooms.contains(&facing_cell) {
        return Err("Wall props face into a room");
    }
    let (min, max) = prop.bounds().ok_or("Prop model unavailable")?;
    if min.y < floor - 0.001 || max.y > floor + pack.walls.height + 0.001 {
        return Err("Wall prop does not fit within the wall height");
    }
    Ok(edge)
}
pub fn validate(level: &Snapshot, prop: &Prop, ignore: Option<usize>) -> Result<(), &'static str> {
    if prop.kind >= types().len()
        || !prop.rotation.is_finite()
        || !prop.scale.is_finite()
        || prop.scale <= 0.
        || !Vec3::from_array(prop.position).is_finite()
    {
        return Err("Invalid prop");
    }
    let bounds = prop.bounds().ok_or("Prop model unavailable")?;
    let pack = crate::pack::get();
    let hangs = hang_of(prop.kind).is_some();
    if let Some(mount) = prop.mount() {
        mounted_edge(level, prop, mount)?;
    } else if hangs && !on_floor(prop.position[1]) {
        return Err("Ceiling props hang over their storey's floor");
    } else if on_floor(prop.position[1]) {
        // A free prop only needs room floor under its middle.
        let cells = if prop.free {
            vec![Cell::from_point(
                Vec3::from_array(prop.position),
                prop.position[1] as i32,
            )]
        } else {
            support_cells(prop)
        };
        if hangs {
            if cells
                .iter()
                .any(|c| !c.in_bounds() || !level.rooms.contains(c))
                || cells.is_empty()
            {
                return Err("Hang ceiling props over a room");
            }
        } else if cells.is_empty()
            || cells.iter().any(|c| {
                !c.in_bounds() || !level.rooms.contains(c) || !floors::safe_spawn(&level.floors, *c)
            })
        {
            return Err("Place on solid room floor");
        }
        // A cut corner has no floor in its missing triangle.
        if !hangs
            && !prop.free
            && floors::cut_overlaps(&level.floors, bounds.0, bounds.1, prop.position[1])
        {
            return Err("Place on solid room floor");
        }
        if cells
            .iter()
            .any(|c| level.stairs.iter().any(|s| s.reserved_cells().contains(c)))
        {
            return Err("Keep stairs and landings clear");
        }
    } else if support_prop(level, Vec3::from_array(prop.position), ignore).is_none() {
        return Err("Place on the floor or on top of another prop");
    }
    // Stairs wider than their cell overhang the cells beside them.
    if level
        .stairs
        .iter()
        .any(|s| s.style.def().width > pack.grid.tile + 1e-3 && overlap(bounds, s.world_bounds()))
    {
        return Err("Keep stairs and landings clear");
    }
    if level.spawn.is_some_and(|c| spawn_overlap(prop, c)) {
        return Err("Keep the spawn point clear");
    }
    if prop.mount().is_none() && !prop.free {
        let edges = level.wall_edges();
        let (along, up, depth) = (
            pack.half_tile(),
            pack.walls.height / 2.,
            pack.walls.clearance_half_depth,
        );
        if edges
            .iter()
            .filter(|e| !level.walls.get(e).is_some_and(|s| s.is_open()))
            .any(|e| {
                let half = if e.axis == 0 {
                    Vec3::new(along, up, depth)
                } else {
                    Vec3::new(depth, up, along)
                };
                let center = e.center() + Vec3::Y * up;
                overlap(bounds, (center - half, center + half))
            })
        {
            return Err("Prop overlaps a wall");
        }
    }
    // Free props neither collide nor block others.
    if !prop.free
        && level.props.iter().enumerate().any(|(i, p)| {
            Some(i) != ignore && !p.free && p.bounds().is_some_and(|b| overlap(bounds, b))
        })
    {
        return Err("Prop overlaps another prop");
    }
    Ok(())
}
/// A wall-mounted prop of `kind` hung on `edge`, facing `room` (one of the
/// edge's adjacent cells), `along` units from the section's centre.
pub fn mounted(kind: usize, edge: Edge, room: Cell, along: f32) -> Option<Prop> {
    let mount = mount_of(kind)?;
    let pack = crate::pack::get();
    let center = edge.center();
    let toward = room.center() - center;
    let rotation = if edge.axis == 0 {
        if toward.z > 0. { 0 } else { 2 }
    } else if toward.x > 0. {
        1
    } else {
        3
    };
    let mut prop = Prop {
        origin: Default::default(),
        free: false,
        scale: 1.,
        kind,
        position: [0., 0., 0.],
        rotation: rotation as f32,
    };
    let half = prop.half_along_wall(edge.axis)?;
    let along = along.clamp(
        -(pack.half_tile() - half).max(0.),
        (pack.half_tile() - half).max(0.),
    );
    let normal = prop.facing();
    let on_wall = center
        + if edge.axis == 0 {
            Vec3::X * along
        } else {
            Vec3::Z * along
        };
    let origin = on_wall + normal * mount.inset + Vec3::Y * mount.height;
    prop.position = origin.to_array();
    Some(prop)
}
/// The prop that would be placed from a cursor ray: wall props snap to the
/// hovered wall section, floor props land on the floor plane or on top of the
/// first prop the ray hits.
pub fn under_cursor(
    editor: &Editor,
    kind: usize,
    rotation: f32,
    origin: Vec3,
    direction: Vec3,
    floor_point: Vec3,
) -> Prop {
    let height = editor.height;
    let fallback = Prop {
        origin: Default::default(),
        free: false,
        scale: 1.,
        kind,
        position: [floor_point.x, height as f32, floor_point.z],
        rotation,
    };
    if mount_of(kind).is_some() {
        let edges = editor.wall_edges();
        let Some(edge) = walls::pick_edge(origin, direction, &edges, height) else {
            return fallback;
        };
        let Some(distance) = walls::edge_distance(origin, direction, edge) else {
            return fallback;
        };
        let hit = origin + direction * distance;
        let center = edge.center();
        let along = if edge.axis == 0 {
            hit.x - center.x
        } else {
            hit.z - center.z
        };
        // Face the room the camera looks from, falling back to the other side.
        let [a, b] = edge.adjacent();
        let toward_camera = |cell: Cell| (cell.center() - center).dot(origin - center) > 0.;
        let room = [a, b]
            .into_iter()
            .filter(|c| editor.rooms.contains(c))
            .max_by_key(|c| toward_camera(*c))
            .unwrap_or(a);
        return mounted(kind, edge, room, along).unwrap_or(fallback);
    }
    // Stacking: the nearest prop top the ray passes through, if any. Ceiling
    // props never stack.
    let mut best: Option<(f32, Vec3)> = None;
    if direction.y < -1e-6 && hang_of(kind).is_none() {
        for p in editor
            .props
            .iter()
            .filter(|p| p.floor() == height as f32 && hang_of(p.kind).is_none())
        {
            let Some((_, max)) = p.bounds() else {
                continue;
            };
            let t = (max.y - origin.y) / direction.y;
            if t <= 0. {
                continue;
            }
            let point = origin + direction * t;
            if p.contains_top(point) && best.is_none_or(|(best_t, _)| t < best_t) {
                best = Some((t, Vec3::new(point.x, max.y, point.z)));
            }
        }
    }
    match best {
        Some((_, point)) => Prop {
            origin: Default::default(),
            free: false,
            kind,
            position: point.to_array(),
            rotation,
            scale: 1.,
        },
        None => fallback,
    }
}
pub fn prune(level: &mut Snapshot) {
    let old = std::mem::take(&mut level.props);
    for prop in old {
        if validate(level, &prop, None).is_ok() {
            level.props.push(prop);
        }
    }
}
pub fn placements(level: &Snapshot) -> Vec<Placement> {
    let mut out = floors::placements(level);
    out.extend(level.props.iter().filter_map(Prop::placement));
    out
}
pub fn pick(editor: &Editor, origin: Vec3, direction: Vec3) -> Option<usize> {
    let wall_distance = walls::pick_edge(origin, direction, &editor.wall_edges(), editor.height)
        .and_then(|e| walls::edge_distance(origin, direction, e))
        .unwrap_or(f32::INFINITY);
    editor
        .props
        .iter()
        .enumerate()
        .filter(|(_, p)| p.floor() == editor.height as f32)
        .filter_map(|(i, p)| {
            let (min, max) = p.bounds()?;
            let distance = walls::ray_box(origin, direction, min, max)?;
            // Wall props sit inside the wall's pick box, so they win ties with it.
            (distance <= wall_distance || p.mount().is_some()).then_some((i, distance))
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
                + Quat::from_rotation_y(prop.rotation * std::f32::consts::FRAC_PI_2) * Vec3::Z,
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
    let candidate = tool.prop_preview.as_ref().filter(|p| {
        !play.active
            && !tool.props_open
            && validate(&editor.snapshot(), p, tool.moving_prop).is_ok()
    });
    let mut found = false;
    for (entity, kind, mut transform, mut visible) in &mut previews {
        if let Some(prop) = candidate.filter(|p| p.kind == kind.0) {
            if let Some(p) = prop.placement() {
                *transform = Transform::from_translation(Vec3::from_array(p.position))
                    .with_rotation(Quat::from_rotation_y(
                        p.rotation * std::f32::consts::FRAC_PI_2,
                    ))
                    .with_scale(Vec3::splat(p.scale));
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
        let preview = commands
            .spawn((
                Preview(prop.kind),
                Transform::from_translation(Vec3::from_array(p.position))
                    .with_rotation(Quat::from_rotation_y(
                        p.rotation * std::f32::consts::FRAC_PI_2,
                    ))
                    .with_scale(Vec3::splat(p.scale)),
                Visibility::Inherited,
            ))
            .id();
        crate::insert_model(&mut commands.entity(preview), &server, &p.asset);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boxes_that_only_touch_within_rounding_do_not_overlap() {
        let lower = (Vec3::ZERO, Vec3::new(1., 0.17024858, 1.));
        let upper = (Vec3::new(0., 0.17024857, 0.), Vec3::ONE);
        assert!(!overlap(lower, upper));
        let deeper = (Vec3::new(0., 0.16, 0.), Vec3::ONE);
        assert!(overlap(lower, deeper));
    }
    fn editor() -> Editor {
        let mut e = Editor {
            layers: Default::default(),
            editing: None,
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
            origin: Default::default(),
            free: false,
            scale: 1.,
            kind,
            position: [x, 0., z],
            rotation: 0.,
        }
    }
    #[test]
    fn free_props_may_run_into_walls_and_other_props() {
        let mut e = editor();
        // The room ends at x = 6; a chest at 5.15 reaches into that wall.
        let wedged = prop(kind("chest"), 5.15, 0.);
        assert_eq!(
            validate(&e.snapshot(), &wedged, None),
            Err("Prop overlaps a wall")
        );
        let free = Prop {
            origin: Default::default(),
            free: true,
            ..wedged.clone()
        };
        assert_eq!(validate(&e.snapshot(), &free, None), Ok(()));
        assert!(e.place_prop(free, None));
        // A normal prop may overlap it, and so may another free one.
        let beside = prop(kind("barrel_small"), 4.5, 0.);
        assert_eq!(validate(&e.snapshot(), &beside, None), Ok(()));
        // Its middle must still be over room floor.
        let outside = Prop {
            origin: Default::default(),
            free: true,
            ..prop(kind("chest"), 6.4, 0.)
        };
        assert_eq!(
            validate(&e.snapshot(), &outside, None),
            Err("Place on solid room floor")
        );
    }

    #[test]
    fn free_placement_multiple_props_per_cell_move_rotate_remove_and_undo() {
        let mut e = editor();
        let a = prop(kind("barrel_small"), -0.83, -0.62);
        let b = prop(kind("barrel_small"), 0.81, 0.74);
        assert!(e.place_prop(a.clone(), None));
        assert!(e.place_prop(b.clone(), None));
        assert_eq!(e.props[0].position, [-0.83, 0., -0.62]);
        assert_eq!(
            Cell::from_point(Vec3::from_array(a.position), 0),
            Cell::from_point(Vec3::from_array(b.position), 0)
        );
        let before = e.snapshot();
        let moved = Prop {
            origin: Default::default(),
            free: false,
            rotation: 1.,
            ..prop(kind("barrel_small"), 3.17, 0.29)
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
        assert!(!e.place_prop(prop(kind("chest"), 0., 0.), Some(99)));
        assert_eq!(e.undo.len(), steps);
    }
    #[test]
    fn placement_rejects_missing_floor_overlap_walls_spawn_and_stairs() {
        let mut e = editor();
        assert!(!e.place_prop(prop(kind("chest"), 20., 0.), None));
        assert!(!e.place_prop(prop(kind("chest"), 5.1, 0.), None));
        e.spawn = Some(Cell([0, 0, 0]));
        assert!(!e.place_prop(prop(kind("chest"), 0., 0.), None));
        e.spawn = None;
        assert!(e.place_prop(prop(kind("chest"), 0., 0.), None));
        assert!(!e.valid_spawn(Cell([0, 0, 0])));
        assert!(!e.place_prop(prop(kind("barrel_small"), 0., 0.), None));
        e.remove_prop(0);
        e.apply_floor_action(
            FloorSelection {
                start: Cell([0, 0, 0]),
                end: Cell([0, 0, 0]),
            },
            FloorAction::Stairs,
        );
        assert!(!e.place_prop(prop(kind("barrel_small"), 0., 0.), None));
        assert!(!e.place_prop(prop(kind("barrel_small"), 0., 4.), None));
    }
    #[test]
    fn props_stay_clear_of_wide_stairs_and_their_side_cells() {
        let mut e = editor();
        let barrel = kind("barrel_small");
        // A wide stair on the middle row: its sides are (-1, 0, 0) and (1, 0, 0).
        let wide = Stair {
            style: rooms::stair_style("Wide"),
            ..Stair::new(Cell([0, 0, 0]), 0)
        };
        let plan = e
            .plan_stair_change(
                FloorSelection {
                    start: wide.base,
                    end: wide.base,
                },
                Some(wide),
            )
            .unwrap();
        e.restore(plan);
        assert_eq!(
            validate(&e.snapshot(), &prop(barrel, 4., 0.), None),
            Err("Keep stairs and landings clear")
        );
        assert_eq!(
            validate(&e.snapshot(), &prop(barrel, -4.5, 0.5), None),
            Err("Keep stairs and landings clear")
        );
        assert!(validate(&e.snapshot(), &prop(barrel, 4., -4.), None).is_ok());
        // A stone stair overhangs its cell by half a unit: a prop in the next
        // cell of the same room must keep off its rail.
        let mut e = editor();
        let stone = Stair {
            style: rooms::stair_style("Stone"),
            ..Stair::new(Cell([0, 0, 0]), 0)
        };
        let plan = e
            .plan_stair_change(
                FloorSelection {
                    start: stone.base,
                    end: stone.base,
                },
                Some(stone),
            )
            .unwrap();
        e.restore(plan);
        let half = prop(barrel, 0., 0.).bounds().unwrap();
        let x = 2. + (half.1.x - half.0.x) / 2. + 0.1;
        assert_eq!(
            validate(&e.snapshot(), &prop(barrel, x, 0.), None),
            Err("Keep stairs and landings clear")
        );
        assert!(validate(&e.snapshot(), &prop(barrel, x + 0.5, 0.), None).is_ok());
        // Narrow stairs keep the old cell-only rule.
        let mut e = editor();
        e.apply_floor_action(
            FloorSelection {
                start: Cell([0, 0, 0]),
                end: Cell([0, 0, 0]),
            },
            FloorAction::Stairs,
        );
        assert!(validate(&e.snapshot(), &prop(barrel, x, 0.), None).is_ok());
    }

    #[test]
    fn props_keep_off_the_missing_triangle_of_a_cut_corner() {
        let mut e = editor();
        let chest = kind("chest");
        let over_cut = prop(chest, 4.8, -4.8);
        let kept = prop(chest, 2.9, -2.9);
        assert_eq!(validate(&e.snapshot(), &over_cut, None), Ok(()));
        assert!(e.place_prop(over_cut.clone(), None));
        assert_eq!(
            e.set_corner(Cell([1, 0, -1]), Some(rooms::Corner::NE)),
            Ok(true)
        );
        // The cut removed the chest standing over it; undo brings it back.
        assert!(e.props.is_empty());
        assert_eq!(
            validate(&e.snapshot(), &over_cut, None),
            Err("Place on solid room floor")
        );
        assert_eq!(validate(&e.snapshot(), &kept, None), Ok(()));
        let snapshot = e.undo.pop().unwrap();
        e.restore(snapshot);
        assert_eq!(e.props, vec![over_cut]);
    }

    #[test]
    fn floor_edits_prune_supported_props_and_undo_restores_them() {
        let mut e = editor();
        let selected = FloorSelection {
            start: Cell([0, 0, 0]),
            end: Cell([0, 0, 0]),
        };
        e.place_prop(prop(kind("chest"), 0., 0.), None);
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
        for kind in (0..types().len()).filter(|k| types()[*k].mount.is_none()) {
            for rotation in 0..4 {
                let p = Prop {
                    origin: Default::default(),
                    free: false,
                    rotation: rotation as f32,
                    ..prop(kind, 0.37, -0.29)
                };
                let (min, max) = p.bounds().unwrap();
                assert!(((min + max).x * 0.5 - 0.37).abs() < 0.0001);
                assert!((min.y - 0.05).abs() < 0.0001);
                let placement = p.placement().unwrap();
                assert_eq!(placement.floor, 0.);
                assert_eq!(placement.role, Role::Prop(kind));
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
    fn wall_props_hang_on_walls_face_the_room_and_pick_over_the_wall() {
        let mut e = editor();
        let banner = kind("banner_red");
        let torch = kind("torch_mounted");
        // The north wall of cell (0, 0, -1): room is on the +Z side (rotation 0).
        let edge = Edge::side(Cell([0, 0, -1]), 0);
        let prop = mounted(banner, edge, Cell([0, 0, -1]), 0.).unwrap();
        assert_eq!(prop.rotation, 0.);
        assert_eq!(prop.position, [0., 0., -6.]);
        assert_eq!(prop.floor(), 0.);
        assert!(validate(&e.snapshot(), &prop, None).is_ok());
        assert!(e.place_prop(prop.clone(), None));
        // Wall props win the pick against their own wall.
        assert_eq!(pick(&e, Vec3::new(0., 2., 3.), -Vec3::Z), Some(0));
        // Facing the wrong way, off the wall line, hanging on an open section, or
        // facing out of the level is rejected.
        for (bad, reason) in [
            (
                Prop {
                    origin: Default::default(),
                    free: false,
                    rotation: 1.,
                    ..prop.clone()
                },
                "Wall props face away from their wall",
            ),
            (
                Prop {
                    origin: Default::default(),
                    free: false,
                    position: [0., 0., -5.5],
                    ..prop.clone()
                },
                "Keep wall props on the wall line",
            ),
            (
                Prop {
                    origin: Default::default(),
                    free: false,
                    position: [0., 1., -6.],
                    ..prop.clone()
                },
                "Wall props hang at their pack height",
            ),
            (
                Prop {
                    origin: Default::default(),
                    free: false,
                    rotation: 2.,
                    ..prop.clone()
                },
                "Wall props face into a room",
            ),
        ] {
            assert_eq!(validate(&e.snapshot(), &bad, None), Err(reason));
        }
        e.convert_wall(edge, crate::walls::style("Open"));
        assert!(e.props.is_empty(), "opening the wall drops the banner");
        // A torch hangs against the wall face at its pack height, offset along the wall.
        let east = Edge::side(Cell([1, 0, 0]), 1);
        let prop = mounted(torch, east, Cell([1, 0, 0]), 1.).unwrap();
        assert_eq!(prop.rotation, 3.);
        assert!((prop.position[0] - 5.5).abs() < 1e-5);
        assert!((prop.position[1] - 2.6).abs() < 1e-5);
        assert!((prop.position[2] - 1.).abs() < 1e-5);
        assert!(e.place_prop(prop, None));
        // Too wide to fit beside the torch on the same section.
        let triple = mounted(kind("banner_triple_red"), east, Cell([1, 0, 0]), 0.).unwrap();
        assert_eq!(
            validate(&e.snapshot(), &triple, None),
            Err("Prop overlaps another prop")
        );
    }
    #[test]
    fn props_stack_on_prop_tops_and_fall_with_their_support() {
        let mut e = editor();
        let table = prop(kind("table_medium"), 0., 0.);
        assert!(e.place_prop(table.clone(), None));
        let top = table.bounds().unwrap().1.y;
        let plate = Prop {
            origin: Default::default(),
            free: false,
            scale: 1.,
            kind: kind("plate"),
            position: [0.3, top, -0.2],
            rotation: 0.,
        };
        assert!(validate(&e.snapshot(), &plate, None).is_ok());
        assert_eq!(plate.floor(), 0.);
        assert!(e.place_prop(plate.clone(), None));
        // The plate sits flush on the table and renders on the ground floor.
        let placement = plate.placement().unwrap();
        assert!((placement.position[1] - top).abs() < 1e-5);
        assert_eq!(placement.floor, 0.);
        // Nothing supports a prop floating beside the table or hanging over its edge.
        let floating = Prop {
            origin: Default::default(),
            free: false,
            position: [3., top, 0.],
            ..plate.clone()
        };
        assert_eq!(
            validate(&e.snapshot(), &floating, None),
            Err("Place on the floor or on top of another prop")
        );
        // The ray-cast preview lands on the table top (beside the plate).
        let preview = under_cursor(
            &e,
            kind("candle"),
            0.,
            Vec3::new(-0.5, 6., 0.5),
            -Vec3::Y,
            Vec3::new(-0.5, 0., 0.5),
        );
        assert!((preview.position[1] - top).abs() < 1e-5);
        // Moving or removing the table takes the plate with it; undo restores both.
        let before = e.snapshot();
        assert!(e.place_prop(prop(kind("table_medium"), 3., 3.), Some(0)));
        assert_eq!(e.props.len(), 1);
        let snapshot = e.undo.pop().unwrap();
        e.restore(snapshot);
        assert_eq!(e.snapshot(), before);
        assert!(e.remove_prop(0));
        assert!(e.props.is_empty());
    }
    #[test]
    fn wall_shelves_support_props_in_every_direction_and_removal_prunes_the_stack() {
        for shelf_id in ["shelf_small", "shelf_large"] {
            for side in 0..4 {
                let mut e = editor();
                let room = match side {
                    0 => Cell([0, 0, -1]),
                    1 => Cell([1, 0, 0]),
                    2 => Cell([0, 0, 1]),
                    _ => Cell([-1, 0, 0]),
                };
                let edge = Edge::side(room, side);
                let shelf = mounted(kind(shelf_id), edge, room, 0.).unwrap();
                assert!(
                    e.place_prop(shelf.clone(), None),
                    "{shelf_id}: {}",
                    e.status
                );
                let (min, max) = shelf.bounds().unwrap();
                let point = Vec3::new((min.x + max.x) / 2., max.y, (min.z + max.z) / 2.);
                assert_eq!(support_at(&e.snapshot(), point.x, point.z, 0.), Some(max.y));
                let item = under_cursor(
                    &e,
                    kind("candle"),
                    0.,
                    point + Vec3::Y * 5.,
                    -Vec3::Y,
                    Vec3::new(point.x, 0., point.z),
                );
                assert!((item.position[1] - max.y).abs() < 1e-5);
                assert!(
                    e.place_prop(item, None),
                    "{shelf_id}, side {side}: {}",
                    e.status
                );
                let before = e.snapshot();
                assert!(e.remove_prop(0));
                assert!(e.props.is_empty());
                let snapshot = e.undo.pop().unwrap();
                e.restore(snapshot);
                assert_eq!(e.snapshot(), before);
                assert!(e.convert_wall(edge, crate::walls::style("Open")));
                assert!(e.props.is_empty());
            }
        }
    }
    #[test]
    fn props_block_the_playtest_character_and_removal_clears_collision() {
        let mut e = editor();
        e.place_prop(prop(kind("chest"), 0., 0.), None);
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
    fn scaled_free_rotation_keeps_bounds_rendering_and_support_aligned() {
        let mut e = editor();
        let p = Prop {
            origin: Default::default(),
            free: false,
            scale: 1.4,
            rotation: 37.5 / 90.,
            ..prop(kind("table_medium"), 0., 0.)
        };
        assert!(e.place_prop(p.clone(), None));
        let placement = p.placement().unwrap();
        assert_eq!(placement.rotation, p.rotation);
        assert_eq!(placement.scale, p.scale);
        let matrix = Mat4::from_scale_rotation_translation(
            Vec3::splat(p.scale),
            quarter_turns(p.rotation),
            Vec3::from_array(placement.position),
        );
        let (model_min, model_max) = model_bounds(p.kind).unwrap();
        let (min, max) = p.bounds().unwrap();
        for x in [model_min.x, model_max.x] {
            for y in [model_min.y, model_max.y] {
                for z in [model_min.z, model_max.z] {
                    let point = matrix.transform_point3(Vec3::new(x, y, z));
                    assert!(point.cmpge(min - Vec3::splat(0.0001)).all());
                    assert!(point.cmple(max + Vec3::splat(0.0001)).all());
                }
            }
        }
        assert!((min.y - crate::pack::get().grid.floor_surface).abs() < 0.0001);
        assert_eq!(support_at(&e.snapshot(), 0., 0., 0.), Some(max.y));
        // A corner of the rotated AABB is outside the actual tabletop.
        assert_eq!(
            support_at(&e.snapshot(), max.x - 0.001, max.z - 0.001, 0.),
            None
        );
        let item = Prop {
            origin: Default::default(),
            free: false,
            scale: 0.7,
            position: [0., max.y, 0.],
            ..prop(kind("candle"), 0., 0.)
        };
        assert!(e.place_prop(item, None));
        for scale in [0., -1., f32::NAN, f32::INFINITY] {
            assert_eq!(
                validate(&e.snapshot(), &Prop { scale, ..p.clone() }, Some(0)),
                Err("Invalid prop")
            );
        }
        assert_eq!(
            validate(
                &e.snapshot(),
                &Prop {
                    origin: Default::default(),
                    free: false,
                    rotation: f32::NAN,
                    ..p
                },
                Some(0)
            ),
            Err("Invalid prop")
        );
    }

    #[test]
    fn selected_transform_sliders_preserve_values_when_moving_and_group_drag_undo() {
        let mut e = editor();
        assert!(e.place_prop(prop(kind("chest"), 0., 0.), None));
        let before = e.snapshot();
        let undo_count = e.undo.len();
        let mut tool = RoomTool {
            selected_prop: Some(0),
            prop_control_drag: Some(160.),
            ..default()
        };
        for x in [70., 85., 93.] {
            assert!(prop_picker::selected_click(
                &mut e,
                &mut tool,
                Vec2::new(1440. - 300. + x, 160.),
                1440.
            ));
        }
        assert_eq!(e.undo.len(), undo_count + 1);
        assert!(e.props[0].rotation.fract() != 0.);
        tool.prop_control_drag = None;
        tool.prop_control_recorded = false;
        assert!(prop_picker::selected_click(
            &mut e,
            &mut tool,
            Vec2::new(1440. - 25., 210.),
            1440.
        ));
        assert!((e.props[0].scale - 1.1).abs() < 0.0001);
        prop_picker::selected_click(&mut e, &mut tool, Vec2::new(1440. - 220., 68.), 1440.);
        assert_eq!(tool.prop_rotation, e.props[0].rotation);
        assert_eq!(tool.prop_scale, e.props[0].scale);
        let previous = e.undo.pop().unwrap();
        e.restore(previous);
        let previous = e.undo.pop().unwrap();
        e.restore(previous);
        assert_eq!(e.snapshot(), before);
    }

    #[test]
    fn picker_arms_free_placement_and_selected_prop_controls_preserve_rooms() {
        let mut e = editor();
        let mut tool = RoomTool::default();
        let size = Vec2::new(1440., 960.);
        prop_picker::choose(&mut tool, prop_picker::card_rect(0, size).center(), size);
        assert_eq!(tool.placing_prop, Some(0));
        assert!(tool.selected_floor.is_none());
        e.place_prop(prop(kind("chest"), 0.37, -0.29), None);
        tool.placing_prop = None;
        tool.selected_prop = Some(0);
        prop_picker::selected_click(&mut e, &mut tool, Vec2::new(size.x - 220., 68.), size.x);
        assert_eq!(tool.moving_prop, Some(0));
        tool.cancel_props();
        tool.selected_prop = Some(0);
        assert!(prop_picker::selected_click(
            &mut e,
            &mut tool,
            Vec2::new(size.x - 50., 108.),
            size.x
        ));
        assert!(e.props.is_empty());
        assert_eq!(e.rooms.len(), 9);
    }
}
