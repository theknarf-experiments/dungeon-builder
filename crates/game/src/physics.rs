//! Box3D static collision and capsule movement, following the mover used by speedrun.
use crate::{
    Placement, Role, Snapshot,
    pack::{Pack, Ramp},
    rooms::{self, Edge},
};
use bevy::prelude::*;
use box3d::{BodyDef, CollisionPlane, MoverCapsule, QueryFilter, ShapeDef};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

pub const EYE_HEIGHT: f32 = 1.55;
const RADIUS: f32 = 0.28;
const PROBE: f32 = 0.08;

fn b3(v: Vec3) -> box3d::Vec3 {
    box3d::Vec3::new(v.x, v.y, v.z)
}
fn vec(v: box3d::Vec3) -> Vec3 {
    Vec3::new(v.x, v.y, v.z)
}
fn capsule(radius: f32) -> MoverCapsule {
    MoverCapsule::new(b3(Vec3::Y * RADIUS), b3(Vec3::Y * (1.8 - RADIUS)), radius)
}

#[derive(Clone)]
struct Part {
    vertices: Vec<Vec3>,
    indices: Vec<u32>,
    transform: Mat4,
    door_leaf: bool,
}

/// World must drop before its backing mesh allocations.
pub struct CollisionWorld {
    pub world: box3d::World,
    _meshes: Vec<box3d::Mesh>,
}
impl Default for CollisionWorld {
    fn default() -> Self {
        Self {
            world: box3d::World::new(b3(Vec3::ZERO)),
            _meshes: vec![],
        }
    }
}

impl CollisionWorld {
    fn add_mesh(&mut self, vertices: &[Vec3], indices: &[u32]) -> Result<(), String> {
        if indices.is_empty() {
            return Ok(());
        }
        let mesh = box3d::Mesh::from_triangles_with_options(
            &vertices.iter().copied().map(b3).collect::<Vec<_>>(),
            indices,
            None,
            box3d::MeshCreateOptions {
                weld_vertices: true,
                weld_tolerance: 0.0001,
                ..default()
            },
        )
        .map_err(|e| format!("Invalid collision mesh: {e:?}"))?;
        let body = self.world.spawn_body(BodyDef::static_at(b3(Vec3::ZERO)));
        body.create_mesh(&mesh, b3(Vec3::ONE), ShapeDef::default());
        self._meshes.push(mesh);
        Ok(())
    }

    pub fn from_level(level: &Snapshot, open_doors: &BTreeSet<Edge>) -> Result<Self, String> {
        let mut scene = Self::default();
        let mut cache = BTreeMap::<String, Vec<Part>>::new();
        let pack = crate::pack::get();
        for placement in crate::props::placements(level) {
            if let Role::Stair(style) = placement.role
                && let Some(ramp) = style.def().ramp
            {
                scene.add_stair_ramp(&placement, &ramp, style.def().run)?;
                continue;
            }
            if !cache.contains_key(&placement.asset) {
                let mut parts = vec![];
                for asset_part in pack.parts(&placement.asset) {
                    for mut part in read_model(pack, &pack.model_file(asset_part.model))? {
                        part.transform = asset_part.transform * part.transform;
                        parts.push(part);
                    }
                }
                cache.insert(placement.asset.clone(), parts);
            }
            let root = placement_transform(&placement);
            let door_open = door_edge(&placement).is_some_and(|e| open_doors.contains(&e));
            for part in &cache[&placement.asset] {
                let local = if part.door_leaf && door_open {
                    part.transform * pack.door_open()
                } else {
                    part.transform
                };
                let transform = root * local;
                let vertices: Vec<_> = part
                    .vertices
                    .iter()
                    .map(|v| transform.transform_point3(*v))
                    .collect();
                scene.add_mesh(&vertices, &part.indices)?;
            }
        }
        Ok(scene)
    }

    pub fn spawn_position(&self, cell: rooms::Cell) -> Result<Vec3, String> {
        let start = cell.center() + Vec3::Y * 0.9;
        let delta = -Vec3::Y * 1.2;
        let cap = capsule(RADIUS);
        let fraction = self.world.cast_mover(
            b3(start),
            cap.points(),
            cap.radius,
            b3(delta),
            QueryFilter::default(),
        );
        if fraction >= 1. {
            return Err("No solid ground at the spawn point".into());
        }
        Ok(start + delta * fraction + Vec3::Y * 0.02)
    }

    /// A ramp rising `grid.floor_step` over `run` in the stair model's local space.
    fn add_stair_ramp(&mut self, placement: &Placement, r: &Ramp, run: f32) -> Result<(), String> {
        let rise = crate::pack::get().grid.floor_step as f32;
        let matrix = placement_transform(placement);
        // Continuous tread surface between landings, plus side rails that follow
        // the slope, or stand flat-topped at `rail_height` for walled stairs.
        for (left, right, rail) in [
            (-r.tread_half_width, r.tread_half_width, false),
            (-r.half_width, -r.tread_half_width, true),
            (r.tread_half_width, r.half_width, true),
        ] {
            let (high, low) = if rail {
                (
                    r.rail_height.unwrap_or(rise + r.rail_lift),
                    r.rail_height.unwrap_or(r.rail_lift),
                )
            } else {
                (rise + r.tread_lift, r.tread_lift)
            };
            let points = [
                Vec3::new(left, high, 0.),
                Vec3::new(right, high, 0.),
                Vec3::new(left, low, run),
                Vec3::new(right, low, run),
                Vec3::new(left, r.bottom, 0.),
                Vec3::new(right, r.bottom, 0.),
                Vec3::new(left, r.bottom, run),
                Vec3::new(right, r.bottom, run),
            ];
            let indices = [
                0, 2, 1, 1, 2, 3, 4, 5, 6, 5, 7, 6, 0, 1, 4, 1, 5, 4, 2, 6, 3, 3, 6, 7, 0, 4, 2, 2,
                4, 6, 1, 3, 5, 3, 7, 5,
            ];
            self.add_mesh(&points.map(|p| matrix.transform_point3(p)), &indices)?;
        }
        Ok(())
    }
}

fn placement_transform(p: &Placement) -> Mat4 {
    Mat4::from_scale_rotation_translation(
        Vec3::splat(p.scale),
        Quat::from_rotation_y(p.rotation * std::f32::consts::FRAC_PI_2),
        Vec3::from_array(p.position),
    )
}

pub fn door_edge(p: &Placement) -> Option<Edge> {
    match p.role {
        Role::WallSection { edge, style } if style.is_door() => Some(edge),
        _ => None,
    }
}

/// Reads the triangle meshes of `pack`'s glTF scene in the model at `path`,
/// marking door leaves by `pack`'s leaf suffix.
fn read_model(pack: &Pack, path: &Path) -> Result<Vec<Part>, String> {
    let root = path.parent().unwrap_or(Path::new("."));
    let file =
        gltf::Gltf::open(path).map_err(|e| format!("Cannot load {}: {e}", path.display()))?;
    let buffers: Vec<Vec<u8>> = file
        .buffers()
        .map(|buffer| match buffer.source() {
            gltf::buffer::Source::Uri(uri) if uri.starts_with("data:") => Err(format!(
                "{}: embedded data: URI buffers are not supported",
                path.display()
            )),
            gltf::buffer::Source::Uri(uri) => fs::read(root.join(uri))
                .map_err(|e| format!("{}: cannot read buffer {uri}: {e}", path.display())),
            gltf::buffer::Source::Bin => {
                file.blob.clone().ok_or("Missing binary glTF buffer".into())
            }
        })
        .collect::<Result<_, _>>()?;
    let mut parts = vec![];
    for node in file
        .scenes()
        .nth(pack.models.scene)
        .ok_or_else(|| {
            format!(
                "{}: model has no scene {}",
                path.display(),
                pack.models.scene
            )
        })?
        .nodes()
    {
        read_node(pack, node, Mat4::IDENTITY, &buffers, &mut parts)?;
    }
    Ok(parts)
}

/// Bounds of the model at `path`, read the way `pack` reads its models.
pub fn model_bounds(pack: &Pack, path: &Path) -> Result<(Vec3, Vec3), String> {
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);
    for part in read_model(pack, path)? {
        for vertex in part.vertices {
            let p = part.transform.transform_point3(vertex);
            min = min.min(p);
            max = max.max(p);
        }
    }
    Ok((min, max))
}

fn read_node(
    pack: &Pack,
    node: gltf::Node,
    parent: Mat4,
    buffers: &[Vec<u8>],
    parts: &mut Vec<Part>,
) -> Result<(), String> {
    let transform = parent * Mat4::from_cols_array_2d(&node.transform().matrix());
    if let Some(mesh) = node.mesh() {
        for primitive in mesh.primitives() {
            if primitive.mode() != gltf::mesh::Mode::Triangles {
                return Err("Unsupported non-triangle model".into());
            }
            let reader = primitive.reader(|buffer| Some(buffers[buffer.index()].as_slice()));
            let vertices: Vec<Vec3> = reader
                .read_positions()
                .ok_or("Missing model positions")?
                .map(Vec3::from_array)
                .collect();
            let indices = reader
                .read_indices()
                .map(|i| i.into_u32().collect())
                .unwrap_or_else(|| (0..vertices.len() as u32).collect());
            parts.push(Part {
                vertices,
                indices,
                transform,
                door_leaf: node.name().is_some_and(|name| pack.is_door_leaf(name)),
            });
        }
    }
    for child in node.children() {
        read_node(pack, child, transform, buffers, parts)?;
    }
    Ok(())
}

#[derive(Clone, Debug)]
pub struct Character {
    pub feet: Vec3,
    pub velocity: Vec3,
    pub grounded: bool,
}
impl Character {
    pub fn at(feet: Vec3) -> Self {
        Self {
            feet,
            velocity: Vec3::ZERO,
            grounded: false,
        }
    }

    pub fn step(&mut self, scene: &CollisionWorld, wish: Vec3, jump: bool, dt: f32) {
        let ground = ground_probe(&scene.world, self.feet);
        self.grounded = (self.grounded || self.velocity.y <= 0.1) && ground.is_some();
        if self.grounded {
            self.velocity.y = 0.;
            if let Some((normal, gap)) = ground {
                self.feet.y -= (gap / normal.y).min(PROBE);
            }
        }
        let rate = if self.grounded { 35. } else { 12. };
        let horizontal =
            Vec3::new(self.velocity.x, 0., self.velocity.z).move_towards(wish, rate * dt);
        self.velocity.x = horizontal.x;
        self.velocity.z = horizontal.z;
        if self.grounded
            && let Some((normal, _)) = ground
        {
            self.velocity.y = -(normal.x * self.velocity.x + normal.z * self.velocity.z) / normal.y;
        }
        if jump && self.grounded {
            self.velocity.y = 6.;
            self.grounded = false;
        }
        self.velocity.y = (self.velocity.y - 18. * dt).max(-35.);
        let translation = self.velocity * dt;
        let steps = ((translation.length() / 0.12).ceil() as usize).clamp(1, 8);
        let mut planes = vec![];
        for _ in 0..steps {
            let target = self.feet + translation / steps as f32;
            for _ in 0..6 {
                planes.clear();
                gather(&scene.world, self.feet, RADIUS, &mut planes);
                let delta = vec(box3d::solve_planes(b3(target - self.feet), &mut planes));
                let cap = capsule(RADIUS);
                let fraction = scene.world.cast_mover(
                    b3(self.feet),
                    cap.points(),
                    cap.radius,
                    b3(delta),
                    QueryFilter::default(),
                );
                let moved = delta * fraction;
                self.feet += moved;
                if moved.length_squared() < 0.0000001 {
                    break;
                }
            }
        }
        self.velocity = vec(box3d::clip_vector(b3(self.velocity), &planes));
        self.grounded = (self.grounded || self.velocity.y <= 0.1)
            && ground_probe(&scene.world, self.feet).is_some();
    }
}

fn gather(world: &box3d::World, feet: Vec3, radius: f32, planes: &mut Vec<CollisionPlane>) {
    let cap = capsule(radius);
    world.collide_mover(
        b3(feet),
        cap.points(),
        cap.radius,
        QueryFilter::default(),
        |_, plane| {
            planes.push(CollisionPlane::rigid(plane.plane));
            planes.len() < 64
        },
    );
}

fn ground_probe(world: &box3d::World, feet: Vec3) -> Option<(Vec3, f32)> {
    let cap = capsule(RADIUS + PROBE);
    let mut gap: Option<(Vec3, f32)> = None;
    world.collide_mover(
        b3(feet),
        cap.points(),
        cap.radius,
        QueryFilter::default(),
        |_, contact| {
            if contact.plane.normal.y >= 0.64 && contact.point.y <= RADIUS + 0.02 {
                let distance = (PROBE - contact.plane.offset).max(0.);
                let normal = vec(contact.plane.normal);
                // Prefer the incline at a floor/ramp seam so snapping to the
                // flat landing does not undo the capsule's upward motion.
                if gap.is_none_or(|(old, _)| normal.y < old.y) {
                    gap = Some((normal, distance));
                }
            }
            true
        },
    );
    gap
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        rooms::{Cell, Stair},
        walls,
    };
    fn level() -> Snapshot {
        Snapshot {
            layers: Default::default(),
            spawn: None,
            rooms: BTreeSet::new(),
            regions: vec![],
            walls: BTreeMap::new(),
            stairs: BTreeSet::new(),
            floors: crate::floors::Overrides::new(),
            props: vec![],
        }
    }
    fn flat() -> CollisionWorld {
        let scene = CollisionWorld::default();
        scene
            .world
            .spawn_body(BodyDef::static_at(b3(Vec3::new(0., -0.5, 0.))))
            .create_box(b3(Vec3::new(20., 0.5, 20.)), ShapeDef::default());
        scene
    }
    #[test]
    fn gravity_wall_collision_and_grounded_jump() {
        let scene = flat();
        scene
            .world
            .spawn_body(BodyDef::static_at(b3(Vec3::new(2., 2., 0.))))
            .create_box(b3(Vec3::new(0.5, 2., 5.)), ShapeDef::default());
        let mut player = Character::at(Vec3::new(0., 2., 0.));
        for _ in 0..180 {
            player.step(&scene, Vec3::ZERO, false, 1. / 60.);
        }
        assert!(player.feet.y.abs() < 0.02, "{player:?}");
        assert!(player.grounded, "{player:?}");
        for _ in 0..180 {
            player.step(&scene, Vec3::X * 4.5, false, 1. / 60.);
        }
        assert!(player.feet.x > 1. && player.feet.x < 1.25, "{player:?}");
        player.step(&scene, Vec3::ZERO, true, 1. / 60.);
        assert!(player.velocity.y > 0. && !player.grounded, "{player:?}");
        for _ in 0..180 {
            player.step(&scene, Vec3::ZERO, false, 1. / 60.);
        }
        assert!(player.grounded && player.feet.y.abs() < 0.02, "{player:?}");
    }
    #[test]
    fn walk_up_and_down_every_stair_style() {
        for style in rooms::StairStyle::all() {
            for rotation in 0..4 {
                let mut level = level();
                let stair = Stair {
                    style,
                    ..Stair::new(Cell([0, 0, 0]), rotation)
                };
                let mut cells: Vec<_> = stair.footprint();
                cells.extend(stair.sides());
                cells.push(stair.lower_landing());
                // No regions: the cells form one room.
                level.rooms.extend(cells);
                rooms::add_stair(
                    &mut level.rooms,
                    &mut level.stairs,
                    stair,
                    &mut level.regions,
                )
                .unwrap_or_else(|e| panic!("{}: {e}", style.id()));
                let scene = CollisionWorld::from_level(&level, &BTreeSet::new()).unwrap();
                let [dx, dz] = stair.direction();
                let forward = Vec3::new(dx as f32, 0., dz as f32);
                let start = stair.lower_landing().center() + Vec3::Y * 0.15;
                let mut player = Character::at(start);
                for _ in 0..300 {
                    player.step(&scene, forward * 4.5, false, 1. / 60.);
                }
                assert!(
                    player.feet.y > 4. && player.feet.dot(forward) > 2.5,
                    "{} rotation {rotation}: {player:?}",
                    style.id()
                );
                for _ in 0..330 {
                    player.step(&scene, -forward * 4.5, false, 1. / 60.);
                }
                assert!(
                    player.feet.y < 0.3 && player.feet.dot(forward) < start.dot(forward) + 0.5,
                    "{} rotation {rotation}: {player:?}",
                    style.id()
                );
            }
        }
    }

    #[test]
    fn walk_up_and_down_generated_stairs() {
        for rotation in 0..4 {
            let mut level = level();
            let stair = Stair::new(Cell([0, 0, 0]), rotation);
            level.rooms.insert(stair.base);
            rooms::add_stair(
                &mut level.rooms,
                &mut level.stairs,
                stair,
                &mut level.regions,
            )
            .unwrap();
            let scene = CollisionWorld::from_level(&level, &BTreeSet::new()).unwrap();
            let [dx, dz] = stair.direction();
            let forward = Vec3::new(dx as f32, 0., dz as f32);
            let mut player = Character::at(stair.required_cells()[1].center() + Vec3::Y * 0.15);
            for _ in 0..180 {
                player.step(&scene, forward * 4.5, false, 1. / 60.);
            }
            assert!(
                player.feet.y > 4. && player.feet.dot(forward) > 2.5,
                "rotation {rotation}: {player:?}"
            );
            for _ in 0..210 {
                player.step(&scene, -forward * 4.5, false, 1. / 60.);
            }
            assert!(
                player.feet.y < 0.3 && player.feet.dot(forward) < -2.5,
                "rotation {rotation}: {player:?}"
            );
        }
    }

    /// Where a character dropped at `feet` ends up after a second of standing still.
    fn settle(scene: &CollisionWorld, feet: Vec3) -> Vec3 {
        let mut player = Character::at(feet);
        for _ in 0..60 {
            player.step(scene, Vec3::ZERO, false, 1. / 60.);
        }
        player.feet
    }

    #[test]
    fn cut_corner_has_no_ground() {
        let mut level = level();
        let cell = Cell([1, 0, 0]);
        level.rooms = rooms::rectangle(Cell([0, 0, 0]), Cell([1, 0, 1]))
            .unwrap()
            .into_iter()
            .collect();
        level.floors.insert(
            cell,
            crate::floors::Patch {
                style: 0,
                corner: Some(rooms::Corner::NE),
                ceiling: None,
            },
        );
        let vertex = rooms::Corner::NE.vertex(cell);
        let in_cut = vertex + Vec3::new(-0.3, 0.2, 0.3);
        let kept_quarter = cell.center() + Vec3::new(-1., 0.2, -1.);
        let scene = CollisionWorld::from_level(&level, &BTreeSet::new()).unwrap();
        assert!(settle(&scene, in_cut).y < -0.5);
        assert!(settle(&scene, kept_quarter).y > -0.06);
        assert!(settle(&scene, cell.center() + Vec3::Y * 0.2).y > -0.06);
        // A blend corner keeps its whole floor.
        level.floors.insert(
            cell,
            crate::floors::Patch {
                style: 1,
                corner: Some(rooms::Corner::NE),
                ceiling: None,
            },
        );
        let scene = CollisionWorld::from_level(&level, &BTreeSet::new()).unwrap();
        assert!(settle(&scene, in_cut).y > -0.06);
        // Every style's corner pieces load as collision.
        for style in 0..crate::floors::styles().len() {
            level.floors.insert(
                cell,
                crate::floors::Patch {
                    style,
                    corner: Some(rooms::Corner::NE),
                    ceiling: None,
                },
            );
            CollisionWorld::from_level(&level, &BTreeSet::new()).unwrap();
        }
    }

    #[test]
    fn closed_door_blocks_and_open_door_is_walkable() {
        let mut level = level();
        let a = Cell([0, 0, 0]);
        let b = Cell([1, 0, 0]);
        rooms::edit_room(&mut level.rooms, &mut level.regions, a, a, false).unwrap();
        rooms::edit_room(&mut level.rooms, &mut level.regions, b, b, false).unwrap();
        let door = Edge::side(a, 1);
        level.walls.insert(door, walls::style("Door"));
        let closed = CollisionWorld::from_level(&level, &BTreeSet::new()).unwrap();
        let mut player = Character::at(Vec3::new(0., 0.15, 0.));
        for _ in 0..100 {
            player.step(&closed, Vec3::X * 4.5, false, 1. / 60.);
        }
        assert!(player.feet.x < 2., "{player:?}");
        let open = CollisionWorld::from_level(&level, &BTreeSet::from([door])).unwrap();
        for _ in 0..100 {
            player.step(&open, Vec3::X * 4.5, false, 1. / 60.);
        }
        assert!(player.feet.x > 3.5, "{player:?}");
    }
    #[test]
    fn door_role_only_for_door_styles() {
        let mut level = level();
        let a = Cell([0, 0, 0]);
        rooms::edit_room(&mut level.rooms, &mut level.regions, a, a, false).unwrap();
        let (door, scaffold, window) = (Edge::side(a, 0), Edge::side(a, 1), Edge::side(a, 2));
        level.walls.insert(door, walls::style("Door"));
        level.walls.insert(scaffold, walls::style("DoorScaffold"));
        level.walls.insert(window, walls::style("WindowOpen"));
        level.props.push(crate::props::Prop {
            origin: Default::default(),
            free: false,
            scale: 1.,
            kind: 0,
            position: [0., 0., 0.],
            rotation: 0.,
        });
        let placements = crate::props::placements(&level);
        let doors: BTreeSet<_> = placements.iter().filter_map(door_edge).collect();
        assert_eq!(doors, BTreeSet::from([door, scaffold]));
        let section = |edge| {
            placements
                .iter()
                .find(|p| matches!(p.role, Role::WallSection { edge: e, .. } if e == edge))
                .unwrap()
        };
        assert_eq!(door_edge(section(window)), None);
        for p in &placements {
            if matches!(p.role, Role::Wall | Role::Prop(_) | Role::Floor) {
                assert_eq!(door_edge(p), None, "{p:?}");
            }
        }
        assert!(placements.iter().any(|p| p.role == Role::Prop(0)));
        assert!(placements.iter().any(|p| p.role == Role::Wall));
    }
}
