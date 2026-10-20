//! Reusable level pieces.
//!
//! A prefab is level content (rooms, walls, floors, stairs and props) in its
//! own coordinates. An instance places a prefab at a cell offset with quarter
//! turns, plus an overlay of local changes that apply to that copy alone.
//! Everything outside the instances is the level's own base layer.
//!
//! The editor keeps working on the composed level in [`Editor`]'s fields, so
//! every tool, check and model generator is unchanged. After an edit,
//! [`Editor::sync`] compares those fields with the last composition and writes
//! each change to the layer that owns it: an instance's overlay, the prefab
//! itself while that instance is open for editing, or the base. Composing
//! again then carries prefab edits to every instance.
use crate::{
    Editor,
    floors::{self, Patch},
    props::Prop,
    rooms::{self, Cell, Corner, Edge, Stair, tile},
    walls::WallStyle,
};
use bevy::prelude::Vec3;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

/// Where content lives: the level itself or one instance.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Layer {
    Base,
    Instance(u32),
}

/// A prop within its layer. Ids are unique among all layers' props, but the
/// instances of one prefab share their prefab's ids.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct PropKey {
    pub layer: Layer,
    pub id: u32,
}

/// The layer item a composed prop came from. Bookkeeping, not content: props
/// compare equal whatever their origins.
#[derive(Clone, Copy, Debug, Default)]
pub struct Origin(pub Option<PropKey>);
impl PartialEq for Origin {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// One item of level content, keyed so a layer can override it alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Key {
    /// A room cell; its value is the cell's room (region) id.
    Cell(Cell),
    /// A wall edge's style; plain walls are never stored.
    Wall(Edge),
    /// A cell's floor patch; the default patch is never stored.
    Floor(Cell),
    /// A stair, by its base cell.
    Stair(Cell),
    Prop(u32),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Cell(u32),
    Wall(WallStyle),
    Floor(Patch),
    Stair(Stair),
    Prop(Prop),
}

pub type Content = BTreeMap<Key, Value>;
/// Per key, `Some` replaces or adds the prefab's value and `None` removes it.
pub type Overlay = BTreeMap<Key, Option<Value>>;

#[derive(Clone, Debug, PartialEq)]
pub struct Prefab {
    pub name: String,
    /// Content around local cell (0, 0, 0), the prefab's origin.
    pub content: Content,
}

/// Where an instance stands: content is turned `turns` quarter turns about Y
/// (each maps +X to -Z, as placements do) about the local origin, then moved
/// to `offset`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub offset: Cell,
    pub turns: u8,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Instance {
    pub prefab: u32,
    pub place: Place,
    /// Local changes, in the prefab's coordinates.
    pub overlay: Overlay,
}

fn turn_xz(x: i32, z: i32, turns: u8) -> (i32, i32) {
    (0..turns % 4).fold((x, z), |(x, z), _| (z, -x))
}

impl Place {
    /// The place that maps world content back to local content.
    pub fn inverse(self) -> Self {
        let turns = (4 - self.turns % 4) % 4;
        let Cell([x, y, z]) = self.offset;
        let (x, z) = turn_xz(-x, -z, turns);
        Self {
            offset: Cell([x, -y, z]),
            turns,
        }
    }
    pub fn cell(self, Cell([x, y, z]): Cell) -> Cell {
        let (x, z) = turn_xz(x, z, self.turns);
        let Cell([dx, dy, dz]) = self.offset;
        Cell([x + dx, y + dy, z + dz])
    }
    fn side(self, side: u8) -> u8 {
        (side + 3 * (self.turns % 4)) % 4
    }
    pub fn edge(self, edge: Edge) -> Edge {
        // `Edge::side` gives every edge as the north or west side of its vertex cell.
        let side = if edge.axis == 0 { 0 } else { 3 };
        Edge::side(self.cell(edge.vertex), self.side(side))
    }
    fn corner(self, corner: Corner) -> Corner {
        Corner::ALL[((corner.index() + 3 * (self.turns % 4)) % 4) as usize]
    }
    fn stair(self, stair: Stair) -> Stair {
        Stair {
            base: self.cell(stair.base),
            rotation: (stair.rotation + self.turns) % 4,
            ..stair
        }
    }
    fn prop(self, prop: &Prop) -> Prop {
        let [x, y, z] = prop.position;
        let (x, z) = (0..self.turns % 4).fold((x, z), |(x, z), _| (z, -x));
        let offset = self.offset.center();
        Prop {
            position: [x + offset.x, y + offset.y, z + offset.z],
            rotation: (prop.rotation + self.turns as f32).rem_euclid(4.),
            origin: Origin(None),
            ..prop.clone()
        }
    }
    pub fn key(self, key: Key) -> Key {
        match key {
            Key::Cell(c) => Key::Cell(self.cell(c)),
            Key::Wall(e) => Key::Wall(self.edge(e)),
            Key::Floor(c) => Key::Floor(self.cell(c)),
            Key::Stair(c) => Key::Stair(self.cell(c)),
            Key::Prop(id) => Key::Prop(id),
        }
    }
    pub fn value(self, value: &Value) -> Value {
        match value {
            Value::Floor(patch) => Value::Floor(Patch {
                corner: patch.corner.map(|c| self.corner(c)),
                ..*patch
            }),
            Value::Stair(stair) => Value::Stair(self.stair(*stair)),
            Value::Prop(prop) => Value::Prop(self.prop(prop)),
            Value::Cell(_) | Value::Wall(_) => value.clone(),
        }
    }
}

/// The cell a prop belongs to: the one under it, or for a wall prop the one
/// it faces into.
pub fn home(prop: &Prop) -> Cell {
    let mut point = Vec3::from_array(prop.position);
    if prop.mount().is_some() {
        point += prop.facing() * tile() * 0.25;
    }
    Cell::from_point(point, prop.floor() as i32)
}

/// The level as last composed and shown, keyed by layer item.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Composed {
    /// Each room cell's layer and room id within that layer.
    pub cells: BTreeMap<Cell, (Layer, u32)>,
    walls: BTreeMap<Edge, WallStyle>,
    floors: BTreeMap<Cell, Patch>,
    stairs: BTreeMap<Cell, Stair>,
    props: BTreeMap<PropKey, Prop>,
    /// The layers defining each cell, wall, floor and stair key, bottom first;
    /// the last one is what shows.
    owners: BTreeMap<Key, Vec<Layer>>,
}
impl Composed {
    fn insert(&mut self, layer: Layer, key: Key, value: Value) {
        match (key, value) {
            (Key::Cell(c), Value::Cell(region)) => {
                self.cells.insert(c, (layer, region));
            }
            (Key::Wall(e), Value::Wall(style)) => {
                self.walls.insert(e, style);
            }
            (Key::Floor(c), Value::Floor(patch)) => {
                self.floors.insert(c, patch);
            }
            (Key::Stair(c), Value::Stair(stair)) => {
                self.stairs.insert(c, stair);
            }
            (Key::Prop(id), Value::Prop(prop)) => {
                self.props.insert(PropKey { layer, id }, prop);
                return;
            }
            _ => return,
        }
        let owners = self.owners.entry(key).or_default();
        owners.retain(|l| *l != layer);
        owners.push(layer);
    }
}

/// Everything the composed level is made from.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layers {
    pub prefabs: BTreeMap<u32, Prefab>,
    /// Instances in composition order: a later one wins where two overlap,
    /// and the base wins over all of them.
    pub instances: BTreeMap<u32, Instance>,
    /// The level's own content, in world coordinates.
    pub base: Content,
    next_id: u32,
    /// What the editor showed after the last sync.
    pub composed: Composed,
}

impl Layers {
    /// The prefab library alone, for a level replaced from outside.
    pub fn library(&self) -> Self {
        Self {
            prefabs: self.prefabs.clone(),
            next_id: self.next_id,
            ..default()
        }
    }
    fn id(&mut self) -> u32 {
        self.next_id += 1;
        self.next_id
    }
    /// An instance's content with its overlay applied, in local coordinates.
    pub fn local(&self, instance: &Instance) -> Content {
        let mut content = self
            .prefabs
            .get(&instance.prefab)
            .map(|p| p.content.clone())
            .unwrap_or_default();
        for (key, value) in &instance.overlay {
            match value {
                Some(value) => content.insert(*key, value.clone()),
                None => content.remove(key),
            };
        }
        content
    }
    fn compose(&self) -> Composed {
        let mut out = Composed::default();
        for (&id, instance) in &self.instances {
            for (key, value) in self.local(instance) {
                out.insert(
                    Layer::Instance(id),
                    instance.place.key(key),
                    instance.place.value(&value),
                );
            }
        }
        for (key, value) in &self.base {
            out.insert(Layer::Base, *key, value.clone());
        }
        out
    }
    /// Stores the world `key` as `value` (or removes it) in `layer`: in the
    /// base, in the prefab of the instance being edited, or as an override of
    /// any other instance, dropping overrides that match the prefab again.
    fn write(&mut self, layer: Layer, key: Key, value: Option<Value>, editing: Option<u32>) {
        let value = value.map(|v| match v {
            Value::Prop(prop) => Value::Prop(Prop {
                origin: Origin(None),
                ..prop
            }),
            v => v,
        });
        let Layer::Instance(id) = layer else {
            match value {
                Some(value) => self.base.insert(key, value),
                None => self.base.remove(&key),
            };
            return;
        };
        let Some(instance) = self.instances.get_mut(&id) else {
            return;
        };
        let Some(prefab) = self.prefabs.get_mut(&instance.prefab) else {
            return;
        };
        let local = instance.place.inverse();
        let key = local.key(key);
        let value = value.map(|v| local.value(&v));
        if editing == Some(id) {
            instance.overlay.remove(&key);
            match value {
                Some(value) => prefab.content.insert(key, value),
                None => prefab.content.remove(&key),
            };
        } else if prefab.content.get(&key) == value.as_ref() {
            instance.overlay.remove(&key);
        } else {
            instance.overlay.insert(key, value);
        }
    }
    /// Shows `value` at the world `key`: a change goes to the layer that shows
    /// the key, a removal to every layer defining it (or a lower one would
    /// show through), and a new key to `owner`.
    fn set(&mut self, key: Key, value: Option<Value>, owner: Layer, editing: Option<u32>) {
        let definers = self.composed.owners.get(&key).cloned().unwrap_or_default();
        match (definers.last(), value) {
            (_, None) => {
                for layer in definers {
                    self.write(layer, key, None, editing);
                }
            }
            (Some(&layer), Some(value)) => self.write(layer, key, Some(value), editing),
            (None, Some(value)) => self.write(owner, key, Some(value), editing),
        }
    }
    /// The world cells an instance of `prefab` at `place` would cover.
    pub fn footprint(&self, content: &Content, place: Place) -> BTreeSet<Cell> {
        let mut cells: BTreeSet<Cell> = content
            .keys()
            .filter_map(|k| match k {
                Key::Cell(c) => Some(place.cell(*c)),
                _ => None,
            })
            .collect();
        for value in content.values() {
            if let Value::Stair(stair) = value {
                cells.extend(place.stair(*stair).reserved_cells());
            }
        }
        cells
    }
    /// Overrides of instance `id` in world coordinates.
    pub fn overrides(&self, id: u32) -> Vec<(Key, Option<Value>)> {
        let Some(instance) = self.instances.get(&id) else {
            return vec![];
        };
        instance
            .overlay
            .iter()
            .map(|(key, value)| {
                (
                    instance.place.key(*key),
                    value.as_ref().map(|v| instance.place.value(v)),
                )
            })
            .collect()
    }
    /// The overlay keys of instance `id` among the world keys `only`, or all
    /// of them when `only` is empty.
    fn overlay_keys(&self, id: u32, only: &[Key]) -> Vec<Key> {
        let Some(instance) = self.instances.get(&id) else {
            return vec![];
        };
        let local = instance.place.inverse();
        let only: Vec<Key> = only.iter().map(|k| local.key(*k)).collect();
        instance
            .overlay
            .keys()
            .filter(|k| only.is_empty() || only.contains(k))
            .copied()
            .collect()
    }
    /// The instance overriding any of the world keys `keys`, with those of
    /// them it overrides.
    pub fn overriding(&self, keys: &[Key]) -> Option<(u32, Vec<Key>)> {
        self.instances.keys().rev().find_map(|&id| {
            let local = self.instances[&id].place.inverse();
            let found: Vec<Key> = keys
                .iter()
                .filter(|k| self.instances[&id].overlay.contains_key(&local.key(**k)))
                .copied()
                .collect();
            (!found.is_empty()).then_some((id, found))
        })
    }
}

fn default<T: Default>() -> T {
    T::default()
}

/// A room of the edited level matched to the room it was at the last sync.
#[derive(Clone, Copy, PartialEq)]
enum Room {
    Old(Layer, u32),
    /// A room drawn since, by its index in `Editor::regions`.
    New(usize),
}

impl Editor {
    /// Each room cell's room, matched to the composed rooms: every composed
    /// room goes to the current room holding most of its cells.
    fn rooms_now(&self) -> BTreeMap<Cell, Room> {
        let all;
        let regions: Vec<&BTreeSet<Cell>> = if self.regions.is_empty() {
            all = self.rooms.clone();
            vec![&all]
        } else {
            self.regions.iter().collect()
        };
        let composed = &self.layers.composed;
        let mut best: BTreeMap<(Layer, u32), (usize, usize)> = BTreeMap::new();
        for (i, region) in regions.iter().enumerate() {
            let mut counts: BTreeMap<(Layer, u32), usize> = BTreeMap::new();
            for cell in region.iter() {
                if let Some(room) = composed.cells.get(cell) {
                    *counts.entry(*room).or_default() += 1;
                }
            }
            for (room, count) in counts {
                let entry = best.entry(room).or_insert((0, i));
                if count > entry.0 {
                    *entry = (count, i);
                }
            }
        }
        let mut ranked: Vec<_> = best.into_iter().collect();
        ranked.sort_by_key(|(room, (count, _))| (std::cmp::Reverse(*count), *room));
        let mut chosen: BTreeMap<usize, (Layer, u32)> = BTreeMap::new();
        for (room, (_, i)) in ranked {
            chosen.entry(i).or_insert(room);
        }
        regions
            .iter()
            .enumerate()
            .flat_map(|(i, region)| {
                let room = chosen
                    .get(&i)
                    .map_or(Room::New(i), |&(layer, id)| Room::Old(layer, id));
                region.iter().map(move |c| (*c, room))
            })
            .filter(|(c, _)| self.rooms.contains(c))
            .collect()
    }

    /// Writes edits made since the last sync to the layers that own them and
    /// shows the level composed again. Returns whether anything changed.
    pub fn sync(&mut self) -> bool {
        let rooms = self.rooms_now();
        let composed = &self.layers.composed;
        let props_unchanged = self.props.len() == composed.props.len()
            && self.props.iter().all(|p| {
                p.origin
                    .0
                    .is_some_and(|k| composed.props.get(&k).is_some_and(|c| c == p))
            });
        if props_unchanged
            && rooms.len() == composed.cells.len()
            && rooms.iter().all(
                |(c, r)| matches!(r, Room::Old(l, id) if composed.cells.get(c) == Some(&(*l, *id))),
            )
            && self.walls.iter().eq(composed.walls.iter())
            && self.floors.iter().eq(composed.floors.iter())
            && self.stairs.iter().eq(composed.stairs.values())
        {
            return false;
        }
        let mut layers = (*self.layers).clone();
        let editing = self.editing.filter(|i| layers.instances.contains_key(i));
        let fresh = editing.map_or(Layer::Base, Layer::Instance);
        let before = layers.composed.clone();

        // Rooms first: new cells join the layer of the room they extend, and
        // new rooms belong to the prefab being edited, or else the base.
        let owner_of = |room: &Room| match room {
            Room::Old(layer, _) => *layer,
            Room::New(_) => fresh,
        };
        let cell_owner: BTreeMap<Cell, Layer> =
            rooms.iter().map(|(c, r)| (*c, owner_of(r))).collect();
        let mut new_rooms: BTreeMap<usize, u32> = BTreeMap::new();
        let cells: BTreeSet<Cell> = before.cells.keys().chain(rooms.keys()).copied().collect();
        for cell in cells {
            let old = before.cells.get(&cell).copied();
            let key = Key::Cell(cell);
            match rooms.get(&cell) {
                None => layers.set(key, None, Layer::Base, editing),
                Some(&room) => {
                    let (layer, id) = match room {
                        Room::Old(layer, id) => (layer, id),
                        Room::New(i) => (fresh, *new_rooms.entry(i).or_insert_with(|| layers.id())),
                    };
                    if old == Some((layer, id)) {
                        continue;
                    }
                    // A cell that changed layer leaves the old one.
                    if old.is_some_and(|(l, _)| l != layer) {
                        layers.set(key, None, Layer::Base, editing);
                    }
                    layers.write(layer, key, Some(Value::Cell(id)), editing);
                }
            }
        }
        let owner = |cell: Cell| cell_owner.get(&cell).copied().unwrap_or(fresh);
        // A wall on one layer's cells is that layer's; one between two layers
        // connects them and belongs to the level, unless it borders the prefab
        // being edited.
        let wall_owner = |edge: Edge| {
            let sides: Vec<Layer> = edge
                .adjacent()
                .iter()
                .filter_map(|c| cell_owner.get(c).copied())
                .collect();
            match sides.as_slice() {
                _ if sides.contains(&fresh) && editing.is_some() => fresh,
                [one] => *one,
                [a, b] if a == b => *a,
                _ => Layer::Base,
            }
        };
        let edges: BTreeSet<Edge> = before
            .walls
            .keys()
            .chain(self.walls.keys())
            .copied()
            .collect();
        for edge in edges {
            let now = self.walls.get(&edge).copied();
            if before.walls.get(&edge).copied() != now {
                layers.set(
                    Key::Wall(edge),
                    now.map(Value::Wall),
                    wall_owner(edge),
                    editing,
                );
            }
        }
        let floor_cells: BTreeSet<Cell> = before
            .floors
            .keys()
            .chain(self.floors.keys())
            .copied()
            .collect();
        for cell in floor_cells {
            let now = self.floors.get(&cell).copied();
            if before.floors.get(&cell).copied() != now {
                layers.set(
                    Key::Floor(cell),
                    now.map(Value::Floor),
                    owner(cell),
                    editing,
                );
            }
        }
        let stairs: BTreeMap<Cell, Stair> = self.stairs.iter().map(|s| (s.base, *s)).collect();
        let bases: BTreeSet<Cell> = before.stairs.keys().chain(stairs.keys()).copied().collect();
        for base in bases {
            let now = stairs.get(&base).copied();
            if before.stairs.get(&base).copied() != now {
                layers.set(
                    Key::Stair(base),
                    now.map(Value::Stair),
                    owner(base),
                    editing,
                );
            }
        }
        let mut order = Vec::with_capacity(self.props.len());
        let mut seen = BTreeSet::new();
        for prop in &self.props {
            match prop.origin.0 {
                Some(key) if before.props.contains_key(&key) && seen.insert(key) => {
                    if before.props[&key] != *prop {
                        layers.write(
                            key.layer,
                            Key::Prop(key.id),
                            Some(Value::Prop(prop.clone())),
                            editing,
                        );
                    }
                    order.push(key);
                }
                _ => {
                    let layer = owner(home(prop));
                    let id = layers.id();
                    layers.write(
                        layer,
                        Key::Prop(id),
                        Some(Value::Prop(prop.clone())),
                        editing,
                    );
                    order.push(PropKey { layer, id });
                }
            }
        }
        for key in before.props.keys().filter(|k| !seen.contains(k)) {
            layers.write(key.layer, Key::Prop(key.id), None, editing);
        }
        self.show(layers, &order);
        true
    }

    /// Replaces the level with the composition of `layers`, keeping props in
    /// `order` first so selections by index stay put.
    fn show(&mut self, mut layers: Layers, order: &[PropKey]) {
        self.editing = self.editing.filter(|i| layers.instances.contains_key(i));
        let composed = layers.compose();
        self.rooms = composed.cells.keys().copied().collect();
        let mut regions: BTreeMap<(Layer, u32), BTreeSet<Cell>> = BTreeMap::new();
        for (cell, room) in &composed.cells {
            regions.entry(*room).or_default().insert(*cell);
        }
        self.regions = regions.into_values().collect();
        self.walls = composed
            .walls
            .iter()
            .filter(|(_, s)| **s != WallStyle::PLAIN)
            .map(|(e, s)| (*e, *s))
            .collect();
        self.floors = composed
            .floors
            .iter()
            .filter(|(_, p)| !p.is_default())
            .map(|(c, p)| (*c, *p))
            .collect();
        self.stairs = composed.stairs.values().copied().collect();
        let mut props = composed.props.clone();
        let ordered: Vec<(PropKey, Prop)> = order
            .iter()
            .filter_map(|k| props.remove(k).map(|p| (*k, p)))
            .collect();
        self.props = ordered
            .into_iter()
            .chain(props)
            .map(|(key, prop)| Prop {
                origin: Origin(Some(key)),
                ..prop
            })
            .collect();
        // Pieces placed side by side can conflict like any edit; keep the
        // composed level as valid as an edited one.
        floors::prune(&mut self.floors, &self.rooms, &self.stairs);
        rooms::prune_connections(
            &self.rooms,
            &mut self.walls,
            &mut self.stairs,
            &self.regions,
            &floors::open_edges(&self.floors),
        );
        self.prune_props();
        if self.spawn.is_some_and(|c| !self.valid_spawn(c)) {
            self.spawn = None;
        }
        layers.composed = Composed {
            cells: composed.cells,
            walls: self.walls.clone(),
            floors: self.floors.clone(),
            stairs: self.stairs.iter().map(|s| (s.base, *s)).collect(),
            props: self
                .props
                .iter()
                .filter_map(|p| Some((p.origin.0?, p.clone())))
                .collect(),
            owners: composed.owners,
        };
        self.layers = Arc::new(layers);
    }

    fn prop_order(&self) -> Vec<PropKey> {
        self.props.iter().filter_map(|p| p.origin.0).collect()
    }

    /// Applies `change` to a copy of the layers after syncing pending edits,
    /// then records an undo step and shows the result.
    fn change_layers<T>(
        &mut self,
        change: impl FnOnce(&mut Layers, &mut Vec<PropKey>) -> Result<T, String>,
    ) -> Result<T, String> {
        self.sync();
        let mut layers = (*self.layers).clone();
        let mut order = self.prop_order();
        let out = change(&mut layers, &mut order)?;
        self.remember();
        self.show(layers, &order);
        Ok(out)
    }

    /// The instance a composed cell belongs to.
    pub fn instance_at(&self, cell: Cell) -> Option<u32> {
        match self.layers.composed.cells.get(&cell) {
            Some((Layer::Instance(id), _)) => Some(*id),
            _ => None,
        }
    }

    /// Instances with cells among `cells`.
    pub fn instances_in(&self, cells: &[Cell]) -> BTreeSet<u32> {
        cells.iter().filter_map(|c| self.instance_at(*c)).collect()
    }

    /// The world cells instance `id` covers.
    pub fn instance_cells(&self, id: u32) -> BTreeSet<Cell> {
        self.layers
            .composed
            .cells
            .iter()
            .filter(|(_, (l, _))| *l == Layer::Instance(id))
            .map(|(c, _)| *c)
            .collect()
    }

    pub fn prefab_name(&self, prefab: u32) -> &str {
        self.layers
            .prefabs
            .get(&prefab)
            .map_or("missing prefab", |p| p.name.as_str())
    }

    /// The prefab named or numbered `name`.
    pub fn find_prefab(&self, name: &str) -> Option<u32> {
        let prefabs = &self.layers.prefabs;
        name.parse()
            .ok()
            .filter(|id| prefabs.contains_key(id))
            .or_else(|| {
                prefabs
                    .iter()
                    .find(|(_, p)| p.name == name)
                    .map(|(id, _)| *id)
            })
            .or_else(|| {
                let wanted = crate::pack::normalize(name);
                prefabs
                    .iter()
                    .find(|(_, p)| crate::pack::normalize(&p.name) == wanted)
                    .map(|(id, _)| *id)
            })
    }

    /// Turns the rooms touching `selection` into a new prefab, with stairs
    /// bringing the rooms they climb to, and puts an instance of it where they
    /// stood. Walls between those rooms and the rest of the level stay with
    /// the level, as connections. Returns the prefab id.
    pub fn make_prefab(&mut self, selection: &[Cell], name: Option<&str>) -> Result<u32, String> {
        self.sync();
        if !self.instances_in(selection).is_empty() {
            return Err("Selection is already part of a prefab".into());
        }
        let composed = self.layers.composed.clone();
        let mut rooms: BTreeSet<u32> = selection
            .iter()
            .filter_map(|c| match composed.cells.get(c) {
                Some((Layer::Base, r)) => Some(*r),
                _ => None,
            })
            .collect();
        if rooms.is_empty() {
            return Err("Select room cells to make a prefab".into());
        }
        let cells_of = |rooms: &BTreeSet<u32>| -> BTreeSet<Cell> {
            composed
                .cells
                .iter()
                .filter(|(_, (l, r))| *l == Layer::Base && rooms.contains(r))
                .map(|(c, _)| *c)
                .collect()
        };
        let first = cells_of(&rooms);
        for stair in self.stairs.iter().filter(|s| first.contains(&s.base)) {
            for cell in stair.required_cells() {
                if let Some((Layer::Base, r)) = composed.cells.get(&cell) {
                    rooms.insert(*r);
                }
            }
        }
        let cells = cells_of(&rooms);
        let min = |axis: usize| cells.iter().map(|c| c.0[axis]).min().unwrap_or(0);
        let place = Place {
            offset: Cell([min(0), min(1), min(2)]),
            turns: 0,
        };
        let name = match name {
            Some(name) if !name.trim().is_empty() => name.trim().to_string(),
            _ => (1..)
                .map(|n| format!("Prefab {n}"))
                .find(|n| self.layers.prefabs.values().all(|p| &p.name != n))
                .unwrap(),
        };
        if self.layers.prefabs.values().any(|p| p.name == name) {
            return Err(format!("A prefab is already named {name}"));
        }
        self.change_layers(|layers, order| {
            let local = place.inverse();
            let mut content = Content::new();
            let mut moved = BTreeSet::new();
            for (key, value) in std::mem::take(&mut layers.base) {
                let take = match (&key, &value) {
                    (Key::Cell(c) | Key::Floor(c) | Key::Stair(c), _) => cells.contains(c),
                    (Key::Wall(e), _) => {
                        let sides = e.adjacent();
                        sides.iter().any(|c| cells.contains(c))
                            && sides
                                .iter()
                                .all(|c| cells.contains(c) || !composed.cells.contains_key(c))
                    }
                    (Key::Prop(id), Value::Prop(prop)) => {
                        let take = cells.contains(&home(prop));
                        if take {
                            moved.insert(*id);
                        }
                        take
                    }
                    _ => false,
                };
                if take {
                    content.insert(local.key(key), local.value(&value));
                } else {
                    layers.base.insert(key, value);
                }
            }
            let prefab = layers.id();
            layers.prefabs.insert(prefab, Prefab { name, content });
            let instance = layers.id();
            layers.instances.insert(
                instance,
                Instance {
                    prefab,
                    place,
                    overlay: Overlay::new(),
                },
            );
            for key in order.iter_mut() {
                if key.layer == Layer::Base && moved.contains(&key.id) {
                    key.layer = Layer::Instance(instance);
                }
            }
            Ok(prefab)
        })
    }

    /// Why `content` cannot stand at `place`, ignoring instance `moving`.
    fn check_place(
        &self,
        content: &Content,
        place: Place,
        moving: Option<u32>,
    ) -> Result<(), String> {
        let cells = self.layers.footprint(content, place);
        if cells.is_empty() {
            return Err("Prefab is empty".into());
        }
        if cells.iter().any(|c| !c.in_bounds()) {
            return Err("Prefab would leave the level bounds".into());
        }
        let ours = |cell: &Cell| moving.is_some_and(|id| self.instance_at(*cell) == Some(id));
        if cells.iter().any(|c| self.rooms.contains(c) && !ours(c)) {
            return Err("Prefab overlaps existing rooms".into());
        }
        let reserved: BTreeSet<Cell> = self
            .stairs
            .iter()
            .filter(|s| !ours(&s.base))
            .flat_map(|s| s.reserved_cells())
            .collect();
        if cells.iter().any(|c| reserved.contains(c)) {
            return Err("Prefab overlaps a stairwell".into());
        }
        Ok(())
    }

    /// The cells an instance of `prefab` at `place` would cover, and whether it fits.
    pub fn prefab_preview(
        &self,
        prefab: u32,
        place: Place,
    ) -> (BTreeSet<Cell>, Result<(), String>) {
        let Some(def) = self.layers.prefabs.get(&prefab) else {
            return (BTreeSet::new(), Err("Unknown prefab".into()));
        };
        (
            self.layers.footprint(&def.content, place),
            self.check_place(&def.content, place, None),
        )
    }

    /// Places a new instance of `prefab`; returns its id.
    pub fn place_prefab(&mut self, prefab: u32, place: Place) -> Result<u32, String> {
        self.sync();
        let content = self
            .layers
            .prefabs
            .get(&prefab)
            .ok_or("Unknown prefab")?
            .content
            .clone();
        self.check_place(&content, place, None)?;
        self.change_layers(|layers, _| {
            let id = layers.id();
            layers.instances.insert(
                id,
                Instance {
                    prefab,
                    place,
                    overlay: Overlay::new(),
                },
            );
            Ok(id)
        })
    }

    /// Moves or turns instance `id`, overrides and all.
    pub fn move_instance(&mut self, id: u32, place: Place) -> Result<(), String> {
        self.sync();
        let instance = self.layers.instances.get(&id).ok_or("Unknown instance")?;
        if instance.place == place {
            return Err("Instance is already there".into());
        }
        let content = self.layers.local(instance);
        self.check_place(&content, place, Some(id))?;
        self.change_layers(|layers, _| {
            layers.instances.get_mut(&id).unwrap().place = place;
            Ok(())
        })
    }

    pub fn remove_instance(&mut self, id: u32) -> Result<(), String> {
        self.sync();
        self.change_layers(|layers, _| {
            layers.instances.remove(&id).ok_or("Unknown instance")?;
            Ok(())
        })
    }

    /// Turns instance `id` back into the level's own content, overrides
    /// included, cut loose from its prefab.
    pub fn unpack_instance(&mut self, id: u32) -> Result<(), String> {
        self.change_layers(|layers, order| {
            let instance = layers.instances.remove(&id).ok_or("Unknown instance")?;
            let content = layers.local(&instance);
            // Copies of one prefab share room and prop ids; give these their own.
            let mut rooms = BTreeMap::new();
            let mut props = BTreeMap::new();
            for (key, value) in content {
                let (key, value) = match (key, value) {
                    (Key::Cell(c), Value::Cell(r)) => {
                        let r = *rooms.entry(r).or_insert_with(|| layers.id());
                        (Key::Cell(c), Value::Cell(r))
                    }
                    (Key::Prop(old), value) => {
                        let new = layers.id();
                        props.insert(old, new);
                        (Key::Prop(new), value)
                    }
                    other => other,
                };
                layers
                    .base
                    .insert(instance.place.key(key), instance.place.value(&value));
            }
            for key in order.iter_mut() {
                if key.layer == Layer::Instance(id)
                    && let Some(new) = props.get(&key.id)
                {
                    *key = PropKey {
                        layer: Layer::Base,
                        id: *new,
                    };
                }
            }
            Ok(())
        })
    }

    /// Drops instance `id`'s overrides of the world keys `only`, or all of
    /// them when `only` is empty. Returns how many were dropped.
    pub fn revert_overrides(&mut self, id: u32, only: &[Key]) -> Result<usize, String> {
        self.sync();
        let keys = self.layers.overlay_keys(id, only);
        if keys.is_empty() {
            return Err("No overrides to revert".into());
        }
        self.change_layers(|layers, _| {
            let overlay = &mut layers.instances.get_mut(&id).unwrap().overlay;
            for key in &keys {
                overlay.remove(key);
            }
            Ok(keys.len())
        })
    }

    /// Moves instance `id`'s overrides of the world keys `only`, or all of
    /// them when `only` is empty, into its prefab, so every copy gets them.
    /// Returns how many.
    pub fn apply_overrides(&mut self, id: u32, only: &[Key]) -> Result<usize, String> {
        self.sync();
        let keys = self.layers.overlay_keys(id, only);
        if keys.is_empty() {
            return Err("No overrides to apply".into());
        }
        self.change_layers(|layers, _| {
            let instance = layers.instances.get_mut(&id).unwrap();
            let prefab = layers
                .prefabs
                .get_mut(&instance.prefab)
                .ok_or("Unknown prefab")?;
            for key in &keys {
                match instance.overlay.remove(key).flatten() {
                    Some(value) => prefab.content.insert(*key, value),
                    None => prefab.content.remove(key),
                };
            }
            Ok(keys.len())
        })
    }

    /// Opens instance `id`'s prefab for editing, so edits to that instance
    /// change every copy; `None` closes it.
    pub fn edit_prefab(&mut self, id: Option<u32>) -> Result<(), String> {
        self.sync();
        if let Some(id) = id
            && !self.layers.instances.contains_key(&id)
        {
            return Err("Unknown instance".into());
        }
        if self.editing == id {
            return Err(if id.is_some() {
                "Already editing that prefab".into()
            } else {
                "No prefab is open for editing".into()
            });
        }
        self.editing = id;
        self.status = match id {
            Some(id) => format!(
                "Editing prefab {}: changes reach every copy",
                self.prefab_name(self.layers.instances[&id].prefab)
            ),
            None => "Finished editing prefab".into(),
        };
        Ok(())
    }

    pub fn rename_prefab(&mut self, prefab: u32, name: &str) -> Result<(), String> {
        let name = name.trim().to_string();
        if name.is_empty() {
            return Err("Prefab names cannot be empty".into());
        }
        if self
            .layers
            .prefabs
            .iter()
            .any(|(id, p)| *id != prefab && p.name == name)
        {
            return Err(format!("A prefab is already named {name}"));
        }
        self.change_layers(|layers, _| {
            layers
                .prefabs
                .get_mut(&prefab)
                .ok_or("Unknown prefab")?
                .name = name;
            Ok(())
        })
    }

    /// Deletes a prefab no instance uses.
    pub fn delete_prefab(&mut self, prefab: u32) -> Result<(), String> {
        if self.layers.instances.values().any(|i| i.prefab == prefab) {
            return Err("Prefab is still placed; remove or unpack its instances first".into());
        }
        self.change_layers(|layers, _| {
            layers.prefabs.remove(&prefab).ok_or("Unknown prefab")?;
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{props, walls};

    fn editor() -> Editor {
        Editor {
            spawn: None,
            height: 0,
            undo: vec![],
            rooms: BTreeSet::new(),
            regions: vec![],
            walls: walls::WallOverrides::new(),
            stairs: BTreeSet::new(),
            floors: floors::Overrides::new(),
            props: vec![],
            layers: Default::default(),
            editing: None,
            status: String::new(),
        }
    }

    fn room(e: &mut Editor, a: [i32; 2], b: [i32; 2]) {
        rooms::edit_room(
            &mut e.rooms,
            &mut e.regions,
            Cell([a[0], 0, a[1]]),
            Cell([b[0], 0, b[1]]),
            false,
        )
        .unwrap();
        e.sync();
    }

    fn door() -> WallStyle {
        WallStyle::all().find(|s| s.is_door()).unwrap()
    }

    fn cell(x: i32, z: i32) -> Cell {
        Cell([x, 0, z])
    }

    /// A 2x2 room made a prefab, its instance at the origin, and a second
    /// copy at (5, 0). Returns (prefab, first instance, second instance).
    fn two_copies(e: &mut Editor) -> (u32, u32, u32) {
        room(e, [0, 0], [1, 1]);
        let prefab = e.make_prefab(&[cell(0, 0)], Some("Cell")).unwrap();
        let first = e.instance_at(cell(0, 0)).unwrap();
        let second = e
            .place_prefab(
                prefab,
                Place {
                    offset: cell(5, 0),
                    turns: 0,
                },
            )
            .unwrap();
        (prefab, first, second)
    }

    #[test]
    fn places_compose_with_their_inverse() {
        let place = Place {
            offset: Cell([3, 4, -2]),
            turns: 3,
        };
        let back = place.inverse();
        for c in [Cell([0, 0, 0]), Cell([2, 4, -1]), Cell([-5, 0, 7])] {
            assert_eq!(back.cell(place.cell(c)), c);
        }
        for turns in 0..4 {
            let place = Place { turns, ..place };
            for edge in [Edge::side(cell(1, 2), 0), Edge::side(cell(-1, 0), 1)] {
                assert_eq!(place.inverse().edge(place.edge(edge)), edge);
            }
        }
    }

    #[test]
    fn a_quarter_turn_matches_placement_rotations() {
        let turn = Place {
            offset: Cell([0, 0, 0]),
            turns: 1,
        };
        // +X goes to -Z: the cell east of the origin ends up north of it.
        assert_eq!(turn.cell(cell(1, 0)), cell(0, -1));
        // The east side of a cell becomes its north side.
        assert_eq!(
            turn.edge(Edge::side(cell(0, 0), 1)),
            Edge::side(cell(0, 0), 0)
        );
        assert_eq!(turn.corner(Corner::NE), Corner::NW);
        // A stair ascending toward -Z then ascends toward -X.
        let stair = turn.stair(Stair::new(cell(0, 0), 0));
        assert_eq!(stair.direction(), [-1, 0]);
    }

    #[test]
    fn making_a_prefab_keeps_the_level_and_creates_an_instance() {
        let mut e = editor();
        room(&mut e, [0, 0], [2, 1]);
        e.convert_wall(Edge::side(cell(0, 0), 3), door());
        e.sync();
        let level = (e.rooms.clone(), e.walls.clone());
        let prefab = e.make_prefab(&[cell(1, 1)], None).unwrap();
        assert_eq!(e.prefab_name(prefab), "Prefab 1");
        assert_eq!((e.rooms.clone(), e.walls.clone()), level);
        assert!(e.layers.base.is_empty());
        let id = e.instance_at(cell(2, 1)).unwrap();
        assert_eq!(e.instance_cells(id).len(), 6);
        // Undo returns the cells to the level itself.
        let snapshot = e.undo.pop().unwrap();
        e.restore(snapshot);
        assert_eq!(e.instance_at(cell(0, 0)), None);
        assert_eq!(e.layers.prefabs.len(), 0);
    }

    #[test]
    fn local_edits_override_one_copy_and_prefab_edits_reach_all() {
        let mut e = editor();
        let (prefab, first, second) = two_copies(&mut e);
        assert_eq!(e.rooms.len(), 8);
        // Local: a door in the first copy only.
        let west = Edge::side(cell(0, 0), 3);
        assert!(e.convert_wall(west, door()));
        e.sync();
        assert_eq!(e.layers.overrides(first).len(), 1);
        assert!(e.layers.overrides(second).is_empty());
        assert_eq!(e.walls.get(&Edge::side(cell(5, 0), 3)), None);
        // Editing the prefab through the second copy changes both.
        e.edit_prefab(Some(second)).unwrap();
        let north = Edge::side(cell(6, 0), 0);
        assert!(e.convert_wall(north, door()));
        e.sync();
        assert_eq!(e.walls.get(&Edge::side(cell(1, 0), 0)), Some(&door()));
        assert_eq!(e.walls.get(&north), Some(&door()));
        assert_eq!(e.layers.prefabs[&prefab].content.len(), 5);
        // The first copy keeps its own door.
        assert_eq!(e.walls.get(&west), Some(&door()));
        e.edit_prefab(None).unwrap();
        // Applying the first copy's door puts it in the prefab.
        assert_eq!(e.apply_overrides(first, &[]), Ok(1));
        assert_eq!(e.walls.get(&Edge::side(cell(5, 0), 3)), Some(&door()));
        assert!(e.layers.overrides(first).is_empty());
    }

    #[test]
    fn rooms_drawn_while_editing_grow_every_copy_and_undo_restores() {
        let mut e = editor();
        let (prefab, first, second) = two_copies(&mut e);
        e.edit_prefab(Some(first)).unwrap();
        e.remember();
        room(&mut e, [0, 3], [1, 3]);
        assert!(e.rooms.contains(&cell(5, 3)) && e.rooms.contains(&cell(6, 3)));
        assert_eq!(e.instance_cells(second).len(), 6);
        assert_eq!(e.regions.len(), 4);
        assert!(e.layers.base.is_empty());
        let snapshot = e.undo.pop().unwrap();
        e.restore(snapshot);
        e.sync();
        assert_eq!(e.rooms.len(), 8);
        assert_eq!(
            e.layers.prefabs[&prefab]
                .content
                .keys()
                .filter(|k| matches!(k, Key::Cell(_)))
                .count(),
            4
        );
    }

    #[test]
    fn removed_cells_and_reverts_round_trip() {
        let mut e = editor();
        let (_, first, _) = two_copies(&mut e);
        rooms::edit_room(&mut e.rooms, &mut e.regions, cell(1, 1), cell(1, 1), true).unwrap();
        e.sync();
        assert!(!e.rooms.contains(&cell(1, 1)));
        assert!(e.rooms.contains(&cell(6, 1)));
        assert_eq!(
            e.layers.overrides(first),
            vec![(Key::Cell(cell(1, 1)), None)]
        );
        assert_eq!(e.revert_overrides(first, &[]), Ok(1));
        assert!(e.rooms.contains(&cell(1, 1)));
        assert_eq!(e.rooms.len(), 8);
    }

    #[test]
    fn turned_copies_carry_props_walls_and_overrides() {
        let mut e = editor();
        room(&mut e, [0, 0], [1, 0]);
        let crate_kind = (0..props::types().len())
            .find(|&k| {
                props::types()[k].mount.is_none()
                    && props::types()[k].hang.is_none()
                    && props::validate(
                        &e.snapshot(),
                        &Prop {
                            origin: Default::default(),
                            kind: k,
                            position: [0., 0., 0.],
                            rotation: 0.,
                            scale: 0.5,
                            free: false,
                        },
                        None,
                    )
                    .is_ok()
            })
            .unwrap();
        let prop = Prop {
            origin: Default::default(),
            kind: crate_kind,
            position: [0., 0., 0.],
            rotation: 0.,
            scale: 0.5,
            free: false,
        };
        assert!(e.place_prop(prop, None));
        e.sync();
        let prefab = e.make_prefab(&[cell(0, 0)], None).unwrap();
        let place = Place {
            offset: cell(0, 4),
            turns: 1,
        };
        let id = e.place_prefab(prefab, place).unwrap();
        // The copy runs north from its origin, and its prop turned with it.
        assert!(e.rooms.contains(&cell(0, 4)) && e.rooms.contains(&cell(0, 3)));
        let index = e
            .props
            .iter()
            .position(|p| p.origin.0.is_some_and(|k| k.layer == Layer::Instance(id)))
            .unwrap();
        assert_eq!(e.props[index].rotation, 1.);
        assert_eq!(e.props[index].position, [0., 0., 4. * tile()]);
        // A door on the copy's east end lands in its overlay on the matching
        // local side: the local east side of the second cell.
        let east = Edge::side(cell(0, 3), 0);
        assert!(e.convert_wall(east, door()));
        e.sync();
        let local = &e.layers.instances[&id].overlay;
        assert_eq!(
            local.get(&Key::Wall(Edge::side(cell(1, 0), 1))),
            Some(&Some(Value::Wall(door())))
        );
        // Moving a copy's prop is an override; removing it too.
        assert!(e.remove_prop(index));
        e.sync();
        assert_eq!(e.layers.overrides(id).len(), 2);
        assert_eq!(e.props.len(), 1);
    }

    #[test]
    fn walls_between_copies_belong_to_the_level() {
        let mut e = editor();
        room(&mut e, [0, 0], [1, 1]);
        let prefab = e.make_prefab(&[cell(0, 0)], None).unwrap();
        e.place_prefab(
            prefab,
            Place {
                offset: cell(2, 0),
                turns: 0,
            },
        )
        .unwrap();
        let between = Edge::side(cell(1, 0), 1);
        assert!(e.convert_wall(between, door()));
        e.sync();
        assert_eq!(
            e.layers.base.get(&Key::Wall(between)),
            Some(&Value::Wall(door()))
        );
        assert!(e.layers.instances.values().all(|i| i.overlay.is_empty()));
        // A room drawn beside a copy is the level's too.
        room(&mut e, [0, 3], [1, 3]);
        assert_eq!(e.instance_at(cell(0, 3)), None);
        assert!(e.layers.base.contains_key(&Key::Cell(cell(0, 3))));
    }

    #[test]
    fn placement_rejects_overlaps_and_unpack_keeps_the_level() {
        let mut e = editor();
        let (prefab, first, second) = two_copies(&mut e);
        assert_eq!(
            e.place_prefab(
                prefab,
                Place {
                    offset: cell(1, 1),
                    turns: 0
                }
            ),
            Err("Prefab overlaps existing rooms".into())
        );
        assert!(
            e.move_instance(
                second,
                Place {
                    offset: cell(1, 0),
                    turns: 0
                }
            )
            .is_err()
        );
        e.move_instance(
            second,
            Place {
                offset: cell(2, 0),
                turns: 0,
            },
        )
        .unwrap();
        let level = (e.rooms.clone(), e.regions.len());
        e.unpack_instance(first).unwrap();
        e.unpack_instance(second).unwrap();
        assert_eq!((e.rooms.clone(), e.regions.len()), level);
        assert!(e.layers.instances.is_empty());
        e.delete_prefab(prefab).unwrap();
        assert!(e.layers.prefabs.is_empty());
    }
}
