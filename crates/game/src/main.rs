use bevy::{
    app::ScheduleRunnerPlugin, asset::AssetPlugin, input::mouse::MouseWheel, prelude::*,
    window::ExitCondition, winit::WinitPlugin,
};
use std::{collections::BTreeSet, path::PathBuf, time::Duration};

mod floor_picker;
mod floors;
#[cfg(test)]
mod golden;
mod help_menu;
mod lighting;
mod materials;
mod mipmaps;
mod pack;
mod pack_assets;
mod physics;
mod playtest;
mod prefab_panel;
mod prefabs;
mod prop_picker;
mod props;
mod remote;
mod rooms;
mod stair_picker;
mod walls;
use rooms::{Cell, Corner, Edge, Stair, StairStyle, tile};
use walls::{WallOverrides, WallStyle};

const INSPECTOR_TOP: f32 = 0.0;
const INSPECTOR_WIDTH: f32 = 300.0;
const FLOOR_ACTION_TOP: f32 = 72.;
const OPTIONS_PER_PAGE: usize = 10;
// Overlay heights in world units above the pack's floor surface, so overlays
// sit just above the floor tiles without z-fighting them. See `overlay_lift`.
const GRID_LIFT: f32 = 0.02;
const FLOOR_HIGHLIGHT_LIFT: f32 = 0.07;
const CELL_MARK_LIFT: f32 = 0.10;
const ARROW_LIFT: f32 = 0.15;

/// Height above a floor's y of an overlay drawn `delta` above the walkable
/// floor surface.
fn overlay_lift(delta: f32) -> f32 {
    pack::get().grid.floor_surface + delta
}

#[cfg(test)]
fn project_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn main() {
    let options = match remote::Options::parse(std::env::args().skip(1)) {
        Ok(options) => options,
        Err(message) => {
            eprintln!("{message}");
            std::process::exit(2);
        }
    };
    let Some(manifest) = options
        .pack
        .clone()
        .or_else(|| std::env::var_os("DUNGEON_PACK").map(PathBuf::from))
    else {
        eprintln!(
            "No asset pack: pass --pack path/to/manifest.ron or set DUNGEON_PACK\n{}",
            remote::Options::USAGE
        );
        std::process::exit(2);
    };
    // `Pack::load` errors already name the manifest path.
    if let Err(message) = pack::Pack::load(&manifest).and_then(pack::install) {
        eprintln!("{message}");
        std::process::exit(2);
    }
    let assets = pack::get().models_dir();
    assert!(assets.is_dir(), "{} must exist", assets.display());
    init_io_pool();
    let mut app = App::new();
    // The pack's models directory is the default asset source.
    app.register_asset_source(
        bevy::asset::io::AssetSourceId::Default,
        pack_assets::source(pack::get()),
    );
    let plugins = DefaultPlugins.set(AssetPlugin {
        file_path: assets.to_string_lossy().into_owned(),
        ..default()
    });
    if options.headless {
        // No OS window: the editor camera renders to an image and a plain `Window`
        // entity stands in for the real one so UI, picking and input still work.
        app.add_plugins((
            plugins
                .set(WindowPlugin {
                    primary_window: None,
                    exit_condition: ExitCondition::DontExit,
                    ..default()
                })
                .disable::<WinitPlugin>(),
            ScheduleRunnerPlugin::run_loop(Duration::from_secs_f64(1. / 60.)),
        ));
    } else {
        app.add_plugins(plugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Dungeon builder / Level editor".into(),
                resolution: (options.size.x, options.size.y).into(),
                ..default()
            }),
            ..default()
        }));
    }
    app.add_plugins((
        bevy::feathers::FeathersPlugins,
        lighting::LightingPlugin,
        materials::MaterialsPlugin,
        mipmaps::MipmapsPlugin,
        help_menu::HelpPlugin,
        playtest::PlaytestPlugin,
        remote::RemoteControlPlugin(options),
    ))
    .insert_resource(bevy::feathers::theme::UiTheme(
        bevy::feathers::dark_theme::create_dark_theme(),
    ))
    .insert_resource(Editor {
        layers: Default::default(),
        editing: None,
        height: 0,
        spawn: None,
        undo: vec![],
        rooms: BTreeSet::new(),
        regions: vec![],
        walls: WallOverrides::new(),
        stairs: BTreeSet::new(),
        floors: crate::floors::Overrides::new(),
        props: vec![],
        status: "Ready - drag on the grid to select floor cells".into(),
    })
    .init_resource::<View>()
    .init_resource::<RoomTool>()
    .init_resource::<Dirty>()
    .init_resource::<Overlays>()
    .add_systems(
        Startup,
        (
            setup,
            setup_wall_highlight,
            setup_floor_highlight,
            floor_picker::setup.after(setup),
            stair_picker::setup.after(setup),
            prop_picker::setup,
            prefab_panel::setup,
        ),
    )
    .add_systems(
        Update,
        (
            navigate,
            edit,
            rebuild,
            floor_visibility,
            update_wall_highlight,
            update_floor_highlight,
            overlay_visibility,
            pose_props,
            draw_grid,
            update_inspector,
            update_floor_inspector,
            floor_picker::update,
            stair_picker::update,
            prefab_panel::update,
            prop_picker::update,
            prop_picker::selected_controls,
            prop_picker::model_layers,
            props::preview,
        )
            .chain(),
    )
    .run();
}

#[derive(Clone, Debug, PartialEq)]
struct Placement {
    asset: String,
    position: [f32; 3],
    rotation: f32,
    scale: f32,
    role: Role,
    /// World-unit floor level the placement belongs to, for floor visibility.
    floor: f32,
}

/// What a placement is, so consumers never infer it from asset names or positions.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Role {
    Floor,
    /// A ceiling one storey above a room cell, shown only when looking from inside.
    Ceiling,
    /// A plain wall model: a junction or a cell-side wall piece.
    Wall,
    WallSection {
        edge: Edge,
        style: WallStyle,
    },
    Stair(StairStyle),
    Prop(usize),
}

#[derive(Clone, Debug, PartialEq)]
struct Snapshot {
    spawn: Option<Cell>,
    rooms: BTreeSet<Cell>,
    regions: rooms::Regions,
    walls: WallOverrides,
    stairs: BTreeSet<Stair>,
    floors: floors::Overrides,
    props: Vec<props::Prop>,
    layers: std::sync::Arc<prefabs::Layers>,
}

impl Snapshot {
    /// Effective wall edges: room boundaries minus stair openings and cut corners.
    fn wall_edges(&self) -> BTreeSet<Edge> {
        floors::walls(&self.rooms, &self.regions, &self.stairs, &self.floors)
    }
}

#[derive(Resource)]
struct Editor {
    spawn: Option<Cell>,
    height: i32,
    undo: Vec<Snapshot>,
    rooms: BTreeSet<Cell>,
    regions: rooms::Regions,
    walls: WallOverrides,
    stairs: BTreeSet<Stair>,
    floors: floors::Overrides,
    props: Vec<props::Prop>,
    /// Base content, prefabs and instances the level above is composed from.
    layers: std::sync::Arc<prefabs::Layers>,
    /// The instance whose prefab is open for editing: edits to it change the
    /// prefab and so every copy, instead of that copy alone.
    editing: Option<u32>,
    status: String,
}

impl Editor {
    fn snapshot(&self) -> Snapshot {
        Snapshot {
            spawn: self.spawn,
            rooms: self.rooms.clone(),
            regions: self.regions.clone(),
            walls: self.walls.clone(),
            stairs: self.stairs.clone(),
            floors: self.floors.clone(),
            props: self.props.clone(),
            layers: self.layers.clone(),
        }
    }

    fn restore(&mut self, level: Snapshot) {
        self.spawn = level.spawn;
        self.rooms = level.rooms;
        self.regions = level.regions;
        self.walls = level.walls;
        self.stairs = level.stairs;
        self.floors = level.floors;
        self.props = level.props;
        self.layers = level.layers;
    }

    /// Effective wall edges: room boundaries minus stair openings and cut corners.
    fn wall_edges(&self) -> BTreeSet<Edge> {
        floors::walls(&self.rooms, &self.regions, &self.stairs, &self.floors)
    }

    fn valid_spawn(&self, cell: Cell) -> bool {
        self.rooms.contains(&cell)
            && floors::safe_spawn(&self.floors, cell)
            && !props::blocks_spawn(&self.props, cell)
            && !self.stairs.iter().any(|s| s.blocks(cell))
    }

    fn convert_wall(&mut self, edge: Edge, style: WallStyle) -> bool {
        if !self.wall_edges().contains(&edge)
            || self.walls.get(&edge).copied().unwrap_or(WallStyle::PLAIN) == style
        {
            return false;
        }
        self.remember();
        walls::set_style(&mut self.walls, edge, style);
        // Props hanging on a section that opened lose their wall.
        self.prune_props();
        self.status = format!("Selected wall: {}", style.label());
        true
    }

    fn apply_floor_action(&mut self, selection: FloorSelection, action: FloorAction) -> bool {
        if matches!(action, FloorAction::Spawn | FloorAction::ClearSpawn) {
            if selection.start != selection.end || !self.valid_spawn(selection.start) {
                return false;
            }
            let next = if action == FloorAction::Spawn {
                Some(selection.start)
            } else {
                None
            };
            if self.spawn == next
                || (action == FloorAction::ClearSpawn && self.spawn != Some(selection.start))
            {
                return false;
            }
            self.remember();
            self.spawn = next;
            return true;
        }
        if action == FloorAction::Corner {
            return selection.start == selection.end && self.cycle_corner(selection.start, false);
        }
        if action == FloorAction::Ceiling {
            return self.cycle_ceiling(selection, false);
        }
        if !matches!(action, FloorAction::Create | FloorAction::Remove) {
            let Ok(plan) = self.plan_stair_action(selection, action) else {
                return false;
            };
            self.remember();
            self.restore(plan);
            return true;
        }
        let Some((total, occupied)) = selection.counts(&self.rooms) else {
            return false;
        };
        if (action == FloorAction::Create && occupied == total)
            || (action == FloorAction::Remove && occupied == 0)
            || total == 0
        {
            return false;
        }
        let mut cells = self.rooms.clone();
        let mut regions = self.regions.clone();
        match rooms::edit_room(
            &mut cells,
            &mut regions,
            selection.start,
            selection.end,
            action == FloorAction::Remove,
        ) {
            Ok(true) => {
                self.remember();
                self.rooms = cells;
                self.regions = regions;
                floors::prune(&mut self.floors, &self.rooms, &self.stairs);
                self.prune_props();
                if self.spawn.is_some_and(|cell| !self.valid_spawn(cell)) {
                    self.spawn = None;
                }
                rooms::prune_connections(
                    &self.rooms,
                    &mut self.walls,
                    &mut self.stairs,
                    &self.regions,
                    &floors::open_edges(&self.floors),
                );
                true
            }
            _ => false,
        }
    }

    fn selected_stair(&self, selection: FloorSelection) -> Option<Stair> {
        if selection.start != selection.end {
            return None;
        }
        self.stairs
            .iter()
            .find(|s| s.opening() == selection.start || s.footprint().contains(&selection.start))
            .copied()
    }

    /// Plan giving the stair on the selected tile `style`, keeping its base and rotation.
    fn plan_stair_style(
        &self,
        selection: FloorSelection,
        style: StairStyle,
    ) -> Result<Snapshot, String> {
        let current = self.selected_stair(selection).ok_or("Select stairs")?;
        if current.style == style {
            return Err("Stairs already use that style".into());
        }
        self.plan_stair_change(selection, Some(Stair { style, ..current }))
    }

    fn set_stair_style(&mut self, selection: FloorSelection, style: StairStyle) -> bool {
        match self.plan_stair_style(selection, style) {
            Ok(plan) => {
                self.remember();
                self.restore(plan);
                self.status = format!("Stairs: {}", style.label());
                true
            }
            Err(message) => {
                self.status = message;
                false
            }
        }
    }

    fn plan_stair_action(
        &self,
        selection: FloorSelection,
        action: FloorAction,
    ) -> Result<Snapshot, String> {
        if selection.start != selection.end || !self.rooms.contains(&selection.start) {
            return Err("Select one room tile".into());
        }
        let current = self.selected_stair(selection);
        let next = match (action, current) {
            (FloorAction::Stairs, None) => Some(Stair::new(selection.start, 0)),
            (FloorAction::Floor, Some(_)) => None,
            (FloorAction::RotateLeft | FloorAction::RotateRight, Some(stair)) => Some(Stair {
                rotation: (stair.rotation
                    + if action == FloorAction::RotateLeft {
                        3
                    } else {
                        1
                    })
                    % 4,
                ..stair
            }),
            _ => return Err("Action unavailable for this tile".into()),
        };
        self.plan_stair_change(selection, next)
    }

    /// Replace whatever stair touches the selected tile with `next` (or none),
    /// keeping landings, walls, floors, props and the spawn point consistent.
    fn plan_stair_change(
        &self,
        selection: FloorSelection,
        next: Option<Stair>,
    ) -> Result<Snapshot, String> {
        if selection.start != selection.end || !self.rooms.contains(&selection.start) {
            return Err("Select one room tile".into());
        }
        let mut plan = self.snapshot();
        if let Some(stair) = self.selected_stair(selection) {
            plan.stairs.remove(&stair);
        }
        if let Some(stair) = next {
            rooms::add_stair(&mut plan.rooms, &mut plan.stairs, stair, &mut plan.regions)?;
        }
        // Floors first, so corners the new landings invalidate no longer open walls.
        floors::prune(&mut plan.floors, &plan.rooms, &plan.stairs);
        rooms::prune_connections(
            &plan.rooms,
            &mut plan.walls,
            &mut plan.stairs,
            &plan.regions,
            &floors::open_edges(&plan.floors),
        );
        props::prune(&mut plan);
        if plan.spawn.is_some_and(|cell| {
            !plan.rooms.contains(&cell) || plan.stairs.iter().any(|s| s.blocks(cell))
        }) {
            plan.spawn = None;
        }
        Ok(plan)
    }

    /// Gives the selected cells the ceiling style `ceiling`, or none.
    fn paint_ceiling(&mut self, selection: FloorSelection, ceiling: Option<usize>) -> bool {
        let next = match floors::paint_ceiling(&self.snapshot(), selection, ceiling) {
            Ok(next) => next,
            Err(message) => {
                self.status = message.into();
                return false;
            }
        };
        if next == self.floors {
            return false;
        }
        self.remember();
        self.floors = next;
        self.status = match ceiling {
            Some(c) => format!("Ceiling: {}", floors::ceiling_styles()[c].label),
            None => "Ceiling removed".into(),
        };
        true
    }

    /// Moves the selection to the ceiling style after (or, `back`, before) the
    /// first cell's, with no ceiling between the last style and the first.
    fn cycle_ceiling(&mut self, selection: FloorSelection, back: bool) -> bool {
        let count = floors::ceiling_styles().len() as i32 + 1;
        let current = self
            .floors
            .get(&selection.start)
            .and_then(|p| p.ceiling)
            .map_or(0, |c| c as i32 + 1);
        let next = (current + if back { -1 } else { 1 }).rem_euclid(count);
        self.paint_ceiling(selection, (next > 0).then(|| next as usize - 1))
    }

    fn paint_floor(&mut self, selection: FloorSelection, style: usize) -> bool {
        let next = match floors::paint(&self.snapshot(), selection, style) {
            Ok(next) => next,
            Err(message) => {
                self.status = message.into();
                return false;
            }
        };
        if next == self.floors {
            return false;
        }
        self.remember();
        self.floors = next;
        self.prune_props();
        if self.spawn.is_some_and(|c| !self.valid_spawn(c)) {
            self.spawn = None;
        }
        self.status = format!("Floor: {}", floors::styles()[style].label);
        true
    }

    /// Gives `cell` the diagonal `corner` (or none). Returns Ok(false) when the
    /// cell already has it, and the reason when the corner is not allowed.
    fn set_corner(&mut self, cell: Cell, corner: Option<Corner>) -> Result<bool, String> {
        let current = self.floors.get(&cell).copied();
        let style = current.map_or(0, |p| p.style);
        if let Some(corner) = corner {
            floors::corner_allowed(&self.snapshot(), cell, corner, style)?;
        } else if !self.rooms.contains(&cell) {
            return Err("Select a room cell".into());
        }
        if current.and_then(|p| p.corner) == corner {
            return Ok(false);
        }
        self.remember();
        let patch = floors::Patch {
            corner,
            ..current.unwrap_or(floors::DEFAULT)
        };
        floors::set(&mut self.floors, cell, patch);
        // Overrides and wall props on edges the cut opened go with their wall.
        rooms::prune_connections(
            &self.rooms,
            &mut self.walls,
            &mut self.stairs,
            &self.regions,
            &floors::open_edges(&self.floors),
        );
        self.prune_props();
        self.status = match corner {
            None => "Corner removed".into(),
            Some(corner) => format!(
                "Corner: {} ({})",
                corner.name().to_uppercase(),
                if floors::corner_def(style).is_some_and(|d| d.open) {
                    "cut"
                } else {
                    "edge"
                }
            ),
        };
        Ok(true)
    }

    /// Moves `cell` to its next allowed corner (none, NE, SE, SW, NW in turn,
    /// or backwards), skipping corners it cannot have.
    fn cycle_corner(&mut self, cell: Cell, backwards: bool) -> bool {
        let level = self.snapshot();
        let current = floors::corner_of(&self.floors, cell);
        let mut order: Vec<Option<Corner>> = vec![None];
        order.extend(floors::corner_options(&level, cell).into_iter().map(Some));
        if order.len() == 1 && current.is_none() {
            // Every corner is refused; report why.
            let style = self.floors.get(&cell).map_or(0, |p| p.style);
            self.status = Corner::ALL
                .into_iter()
                .find_map(|c| floors::corner_allowed(&level, cell, c, style).err())
                .unwrap_or("No corner can be cut here")
                .into();
            return false;
        }
        if backwards {
            order.reverse();
        }
        let next = order
            .iter()
            .position(|c| *c == current)
            .map_or(order[0], |i| order[(i + 1) % order.len()]);
        match self.set_corner(cell, next) {
            Ok(changed) => changed,
            Err(message) => {
                self.status = message;
                false
            }
        }
    }

    fn prune_props(&mut self) {
        let mut level = self.snapshot();
        props::prune(&mut level);
        self.props = level.props;
    }

    fn place_prop(&mut self, prop: props::Prop, replacing: Option<usize>) -> bool {
        self.place_prop_with_undo(prop, replacing, true)
    }

    fn place_prop_with_undo(
        &mut self,
        mut prop: props::Prop,
        replacing: Option<usize>,
        remember: bool,
    ) -> bool {
        if replacing.is_some_and(|i| i >= self.props.len()) {
            return false;
        }
        // A moved prop stays the same layer item.
        if let Some(i) = replacing {
            prop.origin = self.props[i].origin;
        }
        if let Err(message) = props::validate(&self.snapshot(), &prop, replacing) {
            self.status = message.into();
            return false;
        }
        if replacing.is_some_and(|i| self.props.get(i) == Some(&prop)) {
            return false;
        }
        if remember {
            self.remember();
        }
        if let Some(i) = replacing {
            self.props[i] = prop;
            // Anything that rested on the old position loses its support.
            self.prune_props();
        } else {
            self.props.push(prop);
        }
        true
    }

    fn remove_prop(&mut self, index: usize) -> bool {
        if index >= self.props.len() {
            return false;
        }
        self.remember();
        self.props.remove(index);
        self.prune_props();
        true
    }

    fn remember(&mut self) {
        let snapshot = self.snapshot();
        self.undo.push(snapshot);
        if self.undo.len() > 100 {
            self.undo.remove(0);
        }
    }
}

#[derive(Resource, Default)]
struct RoomTool {
    show_all: bool,
    /// Ceilings show in the orbit camera too, not only in the free camera and
    /// playtest.
    show_ceilings: bool,
    selected_wall: Option<Edge>,
    hovered_wall: Option<Edge>,
    wall_page: usize,
    props_open: bool,
    gallery_scroll: f32,
    selected_prop: Option<usize>,
    placing_prop: Option<usize>,
    moving_prop: Option<usize>,
    prop_rotation: f32,
    prop_scale: f32,
    prop_control_drag: Option<f32>,
    prop_control_recorded: bool,
    prop_preview: Option<props::Prop>,
    drag: Option<FloorDrag>,
    selected_floor: Option<FloorSelection>,
    /// The prefab being placed, its quarter turns, and the cell under the cursor.
    placing_prefab: Option<u32>,
    prefab_turns: u8,
    prefab_hover: Option<Cell>,
}
impl RoomTool {
    fn cancel_props(&mut self) {
        self.selected_prop = None;
        self.placing_prop = None;
        self.moving_prop = None;
        self.prop_preview = None;
        self.prop_control_drag = None;
        self.prop_control_recorded = false;
    }
    fn apply_floor_action(&mut self, editor: &mut Editor, action: FloorAction) -> bool {
        let Some(selection) = self.selected_floor else {
            return false;
        };
        if !editor.apply_floor_action(selection, action) {
            return false;
        }
        self.cancel_props();
        if matches!(action, FloorAction::Create | FloorAction::Remove) {
            self.selected_floor = None;
        }
        self.drag = None;
        true
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct FloorSelection {
    start: Cell,
    end: Cell,
}
impl FloorSelection {
    fn cells(self) -> Option<Vec<Cell>> {
        rooms::rectangle(self.start, self.end)
    }
    fn counts(self, occupied: &BTreeSet<Cell>) -> Option<(usize, usize)> {
        self.cells().map(|cells| {
            (
                cells.len(),
                cells.iter().filter(|cell| occupied.contains(cell)).count(),
            )
        })
    }
}

#[derive(Clone, Copy)]
struct FloorDrag {
    selection: FloorSelection,
    pointer_start: Vec2,
    wall: Option<Edge>,
}

#[derive(Clone, Copy, PartialEq)]
enum FloorAction {
    Create,
    Remove,
    Stairs,
    Floor,
    RotateLeft,
    RotateRight,
    Spawn,
    ClearSpawn,
    /// Cycle the selected cell's diagonally cut corner.
    Corner,
    /// Cycle the selected cells' ceiling style.
    Ceiling,
}
impl FloorAction {
    const ALL: [Self; 10] = [
        Self::Create,
        Self::Remove,
        Self::Stairs,
        Self::Floor,
        Self::RotateLeft,
        Self::RotateRight,
        Self::Spawn,
        Self::ClearSpawn,
        Self::Corner,
        Self::Ceiling,
    ];
}

fn pick_stair_tile(origin: Vec3, direction: Vec3, editor: &Editor) -> Option<(Cell, f32)> {
    editor
        .stairs
        .iter()
        .filter_map(|stair| {
            let tile = if stair.base.0[1] == editor.height {
                stair.base
            } else if stair.opening().0[1] == editor.height {
                stair.opening()
            } else {
                return None;
            };
            let (min, max) = stair.world_bounds();
            let margin = Vec3::new(0.03, 0., 0.03);
            walls::ray_box(origin, direction, min - margin, max + margin)
                .map(|distance| (tile, distance))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
}

fn number_floor(keys: &ButtonInput<KeyCode>) -> Option<i32> {
    [
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
        KeyCode::Digit5,
        KeyCode::Digit6,
        KeyCode::Digit7,
        KeyCode::Digit8,
        KeyCode::Digit9,
    ]
    .iter()
    .position(|key| keys.just_pressed(*key))
    .map(|index| index as i32 * pack::get().grid.floor_step)
}

fn visible_floor_actions(editor: &Editor, selection: FloorSelection) -> Vec<FloorAction> {
    let Some((total, occupied)) = selection.counts(&editor.rooms) else {
        return vec![];
    };
    let stair = editor.selected_stair(selection);
    FloorAction::ALL
        .into_iter()
        .filter(|action| match action {
            // Creating over part of one room extends it (an L-shaped room);
            // a fully occupied rectangle has nothing to add.
            FloorAction::Create => occupied < total,
            FloorAction::Remove => occupied > 0,
            FloorAction::Stairs => total == 1 && occupied == 1 && stair.is_none(),
            FloorAction::Spawn => {
                total == 1
                    && occupied == 1
                    && stair.is_none()
                    && editor.valid_spawn(selection.start)
                    && editor.spawn != Some(selection.start)
            }
            FloorAction::ClearSpawn => total == 1 && editor.spawn == Some(selection.start),
            FloorAction::Corner => {
                total == 1
                    && occupied == 1
                    && stair.is_none()
                    && !floors::corner_options(&editor.snapshot(), selection.start).is_empty()
            }
            FloorAction::Ceiling => {
                !floors::ceiling_styles().is_empty()
                    && floors::eligible(&editor.snapshot(), selection)
            }
            FloorAction::Floor | FloorAction::RotateLeft | FloorAction::RotateRight => {
                stair.is_some()
            }
        })
        .collect()
}

fn floor_panel_height(editor: &Editor, selection: FloorSelection) -> f32 {
    (FLOOR_ACTION_TOP + 32.)
        + visible_floor_actions(editor, selection).len() as f32 * 36.
        + if floors::eligible(&editor.snapshot(), selection) {
            floor_picker::height()
        } else {
            0.
        }
        + if editor.selected_stair(selection).is_some() {
            stair_picker::height()
        } else {
            0.
        }
}

/// The next style after the selected stair's, `step` (1 or -1) at a time, that
/// the stair can change to, or `None` when no other style fits.
fn cycle_stair_style(editor: &Editor, selection: FloorSelection, step: i32) -> Option<StairStyle> {
    let stair = editor.selected_stair(selection)?;
    let count = StairStyle::count() as i32;
    (1..count)
        .map(|i| (stair.style.0 as i32 + step * i).rem_euclid(count))
        .filter_map(|i| StairStyle::get(i as usize))
        .find(|style| editor.plan_stair_style(selection, *style).is_ok())
}

/// A camera placed anywhere, looking along `yaw` (about Y) and `pitch` (about X).
#[derive(Clone, Copy, Debug, PartialEq)]
struct FreeCamera {
    position: Vec3,
    yaw: f32,
    pitch: f32,
    /// Vertical field of view in degrees; small values give a long lens.
    fov: f32,
}
/// Bevy's default vertical field of view, used by the orbit camera.
const DEFAULT_FOV: f32 = 45.;
impl FreeCamera {
    fn from_transform(transform: &Transform) -> Self {
        let (yaw, pitch, _) = transform.rotation.to_euler(EulerRot::YXZ);
        Self {
            position: transform.translation,
            yaw,
            pitch,
            fov: DEFAULT_FOV,
        }
    }
    fn looking_at(position: Vec3, target: Vec3) -> Self {
        Self::from_transform(&Transform::from_translation(position).looking_at(target, Vec3::Y))
    }
    fn rotation(&self) -> Quat {
        Quat::from_euler(EulerRot::YXZ, self.yaw, self.pitch, 0.)
    }
    fn transform(&self) -> Transform {
        Transform::from_translation(self.position).with_rotation(self.rotation())
    }
}

/// The editor camera: an orbit around `target`, or a free camera when `free` is set.
#[derive(Resource)]
struct View {
    target: Vec3,
    yaw: f32,
    distance: f32,
    free: Option<FreeCamera>,
}
impl Default for View {
    fn default() -> Self {
        Self {
            target: Vec3::ZERO,
            yaw: 0.7,
            distance: 38.0,
            free: None,
        }
    }
}

#[derive(Component)]
struct Placed(f32);
#[derive(Component)]
struct WallHighlight;
#[derive(Component, Clone, Default)]
struct InspectorPart;
#[derive(Component, Clone, Default)]
struct VariantRow(usize);
#[derive(Component, Clone, Default)]
struct VariantPager;
#[derive(Component, Clone, Default)]
struct FloorInspectorPart;
#[derive(Component, Clone, Default)]
struct FloorPanelBackground;
#[derive(Component, Clone, Default)]
struct FloorSummary;
#[derive(Component, Clone)]
struct FloorActionLabel(FloorAction);
#[derive(Component)]
struct FloorHighlight;
/// The text span showing the selected cell's corner or ceiling in the floor
/// inspector, after its action's caption.
#[derive(Component, Clone, Default)]
struct ActionState;
#[derive(Component, Clone, Default)]
struct EditorHelp;

/// Shared text scene; callers can patch layout without repeating typography.
fn ui_label(text: &str, size: f32) -> impl Scene {
    bsn! {
        Text(text)
        TextFont { font_size: bevy::text::FontSize::Px(size) }
        TextColor(Color::srgb(0.83, 0.87, 0.93))
    }
}

/// Rich action text, including optional shortcuts and the live corner state.
fn floor_action_caption(action: FloorAction) -> impl Scene {
    let spans: &[(&str, bool)] = match action {
        FloorAction::Create => &[("C", true), ("reate room", false)],
        FloorAction::Remove => &[("Remove cells [", false), ("Backspace", true), ("]", false)],
        FloorAction::Spawn => &[("Set spawn point", false)],
        FloorAction::ClearSpawn => &[("Remove spawn point", false)],
        FloorAction::Stairs => &[("Turn into stairs", false)],
        FloorAction::Floor => &[("Turn into floor", false)],
        FloorAction::RotateLeft => &[("Rotate stairs left", false)],
        FloorAction::RotateRight => &[("Rotate stairs right [", false), ("R", true), ("]", false)],
        FloorAction::Corner => &[("Cut corner [", false), ("X", true), ("]: ", false)],
        FloorAction::Ceiling => &[("Ceiling [", false), ("I", true), ("]: ", false)],
    };
    let spans = spans
        .iter()
        .map(|&(text, underline)| {
            let marker = FloorActionLabel(action);
            let decoration = underline.then_some(bsn! { bevy::text::Underline });
            bsn! {
                TextSpan(text)
                marker
                TextFont { font_size: bevy::text::FontSize::Px(16.) }
                @{decoration}
            }
        })
        .collect::<Vec<_>>();
    let corner = matches!(action, FloorAction::Corner | FloorAction::Ceiling).then(|| {
        let marker = FloorActionLabel(action);
        bsn_list! {
            TextSpan("none")
            marker
            ActionState
            TextFont { font_size: bevy::text::FontSize::Px(16.) }
        }
    });
    let marker = FloorActionLabel(action);
    bsn! {
        @ui_label("", 16.)
        marker
        Children [ {spans} -- {corner} ]
    }
}

fn setup(mut commands: Commands) {
    let camera = commands
        .spawn((
            EditorCamera,
            bevy::ui::IsDefaultUiCamera,
            Camera3d::default(),
            Transform::from_xyz(24., 30., 24.).looking_at(Vec3::ZERO, Vec3::Y),
        ))
        .id();
    lighting::configure_camera(&mut commands.entity(camera), &pack::get().lighting);
    commands.spawn_scene(bsn! {
        EditorHelp
        @ui_label("Help [F1]", 16.)
        Node {
            position_type: PositionType::Absolute,
            left: px(18.),
            bottom: px(20.),
        }
    });
    commands.spawn_scene(bsn! {
        InspectorPart
        Node {
            position_type: PositionType::Absolute,
            right: px(0.),
            top: px(INSPECTOR_TOP),
            width: px(INSPECTOR_WIDTH),
            height: px(410.),
            display: Display::None,
        }
        BackgroundColor(Color::srgb(0.065, 0.08, 0.115))
    });
    commands.spawn_scene(bsn! {
        InspectorPart
        @ui_label("SELECTED WALL", 16.)
        Node {
            position_type: PositionType::Absolute,
            right: px(18.),
            top: px(INSPECTOR_TOP + 18.),
            width: px(INSPECTOR_WIDTH - 36.),
            display: Display::None,
        }
    });
    for row in 0..OPTIONS_PER_PAGE {
        commands.spawn_scene(bsn! {
            InspectorPart
            VariantRow(row)
            @ui_label("", 15.)
            Node {
                position_type: PositionType::Absolute,
                right: px(18.),
                top: px(INSPECTOR_TOP + 58. + row as f32 * 28.),
                width: px(INSPECTOR_WIDTH - 36.),
                display: Display::None,
            }
        });
    }
    commands.spawn_scene(bsn! {
        InspectorPart
        VariantPager
        @ui_label("", 15.)
        Node {
            position_type: PositionType::Absolute,
            right: px(18.),
            top: px(INSPECTOR_TOP + 360.),
            width: px(INSPECTOR_WIDTH - 36.),
            display: Display::None,
        }
    });
    let floor_panel = commands
        .spawn_scene(bsn! {
            FloorInspectorPart
            FloorPanelBackground
            GlobalZIndex(20)
            Node {
                position_type: PositionType::Absolute,
                right: px(0.),
                top: px(INSPECTOR_TOP),
                width: px(INSPECTOR_WIDTH),
                height: px(180.),
                display: Display::None,
            }
            BackgroundColor(Color::srgb(0.065, 0.08, 0.115))
        })
        .id();
    commands.spawn_scene(bsn! {
        ChildOf(floor_panel)
        FloorInspectorPart
        FloorSummary
        @ui_label("", 15.)
        Node {
            position_type: PositionType::Absolute,
            right: px(18.),
            top: px(INSPECTOR_TOP + 18.),
            width: px(INSPECTOR_WIDTH - 36.),
            display: Display::None,
        }
    });
    for (row, action) in FloorAction::ALL.into_iter().enumerate() {
        commands.spawn_scene(bsn! {
            ChildOf(floor_panel)
            FloorInspectorPart
            @floor_action_caption(action)
            Node {
                position_type: PositionType::Absolute,
                right: px(18.),
                top: px(INSPECTOR_TOP + FLOOR_ACTION_TOP + row as f32 * 36.),
                width: px(INSPECTOR_WIDTH - 36.),
                display: Display::None,
            }
        });
    }
}

#[derive(Component)]
pub(crate) struct EditorCamera;

#[allow(clippy::too_many_arguments)]
fn navigate(
    help: Option<Res<help_menu::HelpMenu>>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    motion: Res<bevy::input::mouse::AccumulatedMouseMotion>,
    time: Res<Time>,
    mut wheel: MessageReader<MouseWheel>,
    mut view: ResMut<View>,
    editor: Res<Editor>,
    play: Res<playtest::Playtest>,
    mut camera: Single<(&mut Transform, &mut Projection), With<EditorCamera>>,
) {
    if !help_menu::allows_input(help) || play.active || keys.pressed(KeyCode::Tab) {
        wheel.clear();
        return;
    }
    let (camera, projection) = &mut *camera;
    let dt = time.delta_secs();
    if keys.just_pressed(KeyCode::Home) {
        *view = View::default();
    }
    if keys.just_pressed(KeyCode::KeyF) {
        view.free = match view.free {
            Some(_) => None,
            None => Some(FreeCamera::from_transform(camera)),
        };
    }
    // The lens follows the free camera; the orbit always uses the default.
    let wanted = view.free.map_or(DEFAULT_FOV, |f| f.fov).to_radians();
    if !matches!(**projection, Projection::Perspective(ref p) if (p.fov - wanted).abs() < 1e-6) {
        **projection = Projection::Perspective(PerspectiveProjection {
            fov: wanted,
            ..default()
        });
    }
    if let Some(mut free) = view.free {
        // Fly: WASD along the view, Q/E down and up, arrows or right-drag to look.
        let mut movement = Vec3::ZERO;
        for (key, delta) in [
            (KeyCode::KeyW, -Vec3::Z),
            (KeyCode::KeyS, Vec3::Z),
            (KeyCode::KeyA, -Vec3::X),
            (KeyCode::KeyD, Vec3::X),
        ] {
            if keys.pressed(key) {
                movement += delta;
            }
        }
        let mut vertical = 0.;
        if keys.pressed(KeyCode::KeyQ) {
            vertical -= 1.;
        }
        if keys.pressed(KeyCode::KeyE) {
            vertical += 1.;
        }
        let speed = if keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight) {
            40.
        } else {
            14.
        };
        if !keys.pressed(KeyCode::ControlLeft) && !keys.pressed(KeyCode::SuperLeft) {
            free.position +=
                (free.rotation() * movement.normalize_or_zero() + Vec3::Y * vertical) * dt * speed;
        }
        let turn = 1.4 * dt;
        if keys.pressed(KeyCode::ArrowLeft) {
            free.yaw += turn;
        }
        if keys.pressed(KeyCode::ArrowRight) {
            free.yaw -= turn;
        }
        if keys.pressed(KeyCode::ArrowUp) {
            free.pitch += turn;
        }
        if keys.pressed(KeyCode::ArrowDown) {
            free.pitch -= turn;
        }
        if mouse.pressed(MouseButton::Right) {
            free.yaw -= motion.delta.x * 0.0025;
            free.pitch -= motion.delta.y * 0.0025;
        }
        free.pitch = free.pitch.clamp(-1.55, 1.55);
        wheel.clear();
        view.free = Some(free);
        **camera = free.transform();
        return;
    }
    let mut movement = Vec3::ZERO;
    if keys.pressed(KeyCode::KeyW) {
        movement.z -= 1.;
    }
    if keys.pressed(KeyCode::KeyS) {
        movement.z += 1.;
    }
    if keys.pressed(KeyCode::KeyA) {
        movement.x -= 1.;
    }
    if keys.pressed(KeyCode::KeyD) {
        movement.x += 1.;
    }
    if keys.pressed(KeyCode::KeyQ) {
        view.yaw -= dt;
    }
    if keys.pressed(KeyCode::KeyE) {
        view.yaw += dt;
    }
    if !keys.pressed(KeyCode::ControlLeft) && !keys.pressed(KeyCode::SuperLeft) {
        let direction = Quat::from_rotation_y(view.yaw) * movement.normalize_or_zero();
        view.target += direction * dt * 18.;
    }
    for event in wheel.read() {
        view.distance = (view.distance - event.y * 0.5).clamp(8., 150.);
    }
    view.target.y = editor.height as f32;
    let offset = Vec3::new(view.yaw.sin() * 0.75, 0.8, view.yaw.cos() * 0.75) * view.distance;
    **camera = Transform::from_translation(view.target + offset).looking_at(view.target, Vec3::Y);
}

/// Stack for each asset loading thread. Decoding a pack's large textures
/// overflows the default 2 MiB in unoptimised builds.
const IO_STACK_SIZE: usize = 8 << 20;

/// Creates Bevy's IO task pool (which `TaskPoolPlugin` then keeps) with its
/// default thread count but [`IO_STACK_SIZE`] stacks.
fn init_io_pool() {
    let threads = (bevy::tasks::available_parallelism() as f32 * 0.25).round() as usize;
    bevy::tasks::IoTaskPool::get_or_init(|| {
        bevy::tasks::TaskPoolBuilder::new()
            .num_threads(threads.clamp(1, 4))
            .thread_name("IO Task Pool".into())
            .stack_size(IO_STACK_SIZE)
            .build()
    });
}

/// Gives `entity` the scenes of `asset`: the model file's scene directly, or
/// one child scene per part of a kit entry.
pub(crate) fn insert_model(entity: &mut EntityCommands, server: &AssetServer, asset: &str) {
    let pack = pack::get();
    match pack.parts(asset).as_slice() {
        [part] if part.transform == Mat4::IDENTITY && part.materials.is_none() => {
            entity.insert(WorldAssetRoot(server.load(pack.scene_path(part.model))));
        }
        parts => {
            entity.insert_if_new(Visibility::default());
            let parent = entity.id();
            for part in parts {
                let mut child = entity.commands();
                let mut child = child.spawn((
                    WorldAssetRoot(server.load(pack.scene_path(part.model))),
                    Transform::from_matrix(part.transform),
                    ChildOf(parent),
                ));
                // Read through the installed pack for a 'static borrow.
                if part.materials.is_some()
                    && let Some(def) = pack.kit.get(asset).and_then(|parts| parts.get(part.source))
                {
                    child.insert(materials::PartMaterials(&def.materials));
                }
            }
        }
    }
}

fn spawn_placement(commands: &mut Commands, server: &AssetServer, placement: &Placement) {
    let entity = commands
        .spawn((
            Transform::from_translation(Vec3::from_array(placement.position))
                .with_rotation(Quat::from_rotation_y(
                    placement.rotation * std::f32::consts::FRAC_PI_2,
                ))
                .with_scale(Vec3::splat(placement.scale)),
            Placed(placement.floor),
        ))
        .id();
    insert_model(&mut commands.entity(entity), server, &placement.asset);
    if let Some(edge) = physics::door_edge(placement) {
        commands.entity(entity).insert(playtest::DoorRoot(edge));
    }
    if placement.role == Role::Ceiling {
        commands.entity(entity).insert(CeilingModel);
    }
    if let Role::Prop(kind) = placement.role
        && props::types()
            .get(kind)
            .is_some_and(|def| !def.poses.is_empty())
    {
        commands.entity(entity).insert(PosedProp(kind));
    }
    if let Role::Prop(kind) = placement.role
        && let Some(light) = props::types().get(kind).and_then(|def| def.light)
    {
        commands.spawn((
            ChildOf(entity),
            PointLight {
                color: Color::linear_rgb(light.color[0], light.color[1], light.color[2]),
                intensity: light.intensity,
                range: light.range,
                shadow_maps_enabled: light.shadows,
                ..default()
            },
            Transform::from_translation(Vec3::from_array(light.offset)),
        ));
    }
}

/// A ceiling model, hidden while the orbit camera looks down on the level.
#[derive(Component)]
struct CeilingModel;

/// Set when the level changed and the placed models must be regenerated.
#[derive(Resource, Default)]
struct Dirty(bool);

/// A spawned prop model whose pack entry poses some of its nodes.
#[derive(Component)]
pub(crate) struct PosedProp(pub usize);
/// A node that has received its pose.
#[derive(Component)]
struct Posed;

/// glTF scenes load asynchronously, so pose matching nodes as they appear.
fn pose_props(
    mut commands: Commands,
    roots: Query<(Entity, &PosedProp)>,
    children: Query<&Children>,
    mut nodes: Query<(&Name, &mut Transform), Without<Posed>>,
) {
    for (root, posed) in &roots {
        let Some(def) = props::types().get(posed.0) else {
            continue;
        };
        for entity in children.iter_descendants(root) {
            let Ok((name, mut transform)) = nodes.get_mut(entity) else {
                continue;
            };
            for pose in def
                .poses
                .iter()
                .filter(|p| name.as_str().ends_with(&p.suffix))
            {
                transform.rotation *= pose.rotation();
            }
            commands.entity(entity).insert(Posed);
        }
    }
}

/// Whether the grid, gizmos and help text are drawn; off for clean captures.
#[derive(Resource)]
struct Overlays(bool);
impl Default for Overlays {
    fn default() -> Self {
        Self(true)
    }
}

type OverlayNodes = Or<(With<EditorHelp>, With<playtest::PlayButton>)>;

fn overlay_visibility(overlays: Res<Overlays>, mut nodes: Query<&mut Visibility, OverlayNodes>) {
    if !overlays.is_changed() {
        return;
    }
    for mut visibility in &mut nodes {
        *visibility = if overlays.0 {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }
}

fn rebuild(
    mut commands: Commands,
    server: Res<AssetServer>,
    placed: Query<Entity, With<Placed>>,
    mut editor: ResMut<Editor>,
    mut dirty: ResMut<Dirty>,
) {
    if !dirty.0 {
        return;
    }
    dirty.0 = false;
    editor.sync();
    let cut = floors::open_edges(&editor.floors);
    let Editor {
        rooms,
        walls,
        stairs,
        regions,
        ..
    } = &mut *editor;
    rooms::prune_connections(rooms, walls, stairs, regions, &cut);
    for entity in &placed {
        commands.entity(entity).despawn();
    }
    for placement in &props::placements(&editor.snapshot()) {
        spawn_placement(&mut commands, &server, placement);
    }
}

#[allow(clippy::too_many_arguments)]
fn edit(
    help: Option<Res<help_menu::HelpMenu>>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    window: Single<&Window>,
    camera: Single<(&Camera, &GlobalTransform), With<EditorCamera>>,
    mut editor: ResMut<Editor>,
    mut room_tool: ResMut<RoomTool>,
    mut dirty: ResMut<Dirty>,
    play: Res<playtest::Playtest>,
    view: Res<View>,
    mut wheel: MessageReader<MouseWheel>,
) {
    if !help_menu::allows_input(help) || play.active {
        wheel.clear();
        return;
    }
    room_tool.prop_preview = None;
    room_tool.props_open = keys.pressed(KeyCode::Tab) && window.focused;
    if room_tool.props_open {
        room_tool.drag = None;
        room_tool.hovered_wall = None;
        let size = Vec2::new(window.width(), window.height());
        let scroll: f32 = wheel
            .read()
            .map(|event| {
                event.y
                    * match event.unit {
                        bevy::input::mouse::MouseScrollUnit::Line => 48.,
                        bevy::input::mouse::MouseScrollUnit::Pixel => 1.,
                    }
            })
            .sum();
        let mut offset = room_tool.gallery_scroll - scroll;
        if keys.just_pressed(KeyCode::PageDown) {
            offset += size.y - 100.;
        }
        if keys.just_pressed(KeyCode::PageUp) {
            offset -= size.y - 100.;
        }
        if keys.just_pressed(KeyCode::ArrowDown) || keys.just_pressed(KeyCode::ArrowRight) {
            offset += 48.;
        }
        if keys.just_pressed(KeyCode::ArrowUp) || keys.just_pressed(KeyCode::ArrowLeft) {
            offset -= 48.;
        }
        room_tool.gallery_scroll = offset.clamp(0., prop_picker::max_scroll(size));
        if mouse.just_pressed(MouseButton::Left)
            && let Some(cursor) = window.cursor_position()
        {
            prop_picker::choose(
                &mut room_tool,
                cursor,
                Vec2::new(window.width(), window.height()),
            );
        }
        return;
    }
    if !mouse.pressed(MouseButton::Left) || !window.focused {
        room_tool.prop_control_drag = None;
        room_tool.prop_control_recorded = false;
    }
    if let Some(y) = room_tool.prop_control_drag {
        if let Some(cursor) = window.cursor_position() {
            let x = cursor
                .x
                .clamp(window.width() - INSPECTOR_WIDTH + 48., window.width() - 48.);
            dirty.0 |= prop_picker::selected_click(
                &mut editor,
                &mut room_tool,
                Vec2::new(x, y),
                window.width(),
            );
        }
        return;
    }
    let ctrl = keys.pressed(KeyCode::ControlLeft)
        || keys.pressed(KeyCode::ControlRight)
        || keys.pressed(KeyCode::SuperLeft)
        || keys.pressed(KeyCode::SuperRight);
    if !ctrl && let Some(height) = number_floor(&keys) {
        editor.height = height;
        room_tool.drag = None;
        room_tool.selected_wall = None;
        room_tool.selected_floor = None;
        room_tool.cancel_props();
    }
    if keys.just_pressed(KeyCode::KeyH) {
        room_tool.show_all = !room_tool.show_all;
    }
    if keys.just_pressed(KeyCode::KeyV) {
        room_tool.show_ceilings = !room_tool.show_ceilings;
    }
    // Losing focus only drops an in-progress drag; selections survive so a remote
    // collaborator can keep working while this window is in the background.
    if !window.focused {
        room_tool.drag = None;
    }
    // In free-camera mode the right button looks around instead of deselecting.
    if (mouse.just_pressed(MouseButton::Right) && view.free.is_none())
        || keys.just_pressed(KeyCode::Escape)
    {
        room_tool.drag = None;
        room_tool.selected_wall = None;
        room_tool.selected_floor = None;
        room_tool.cancel_props();
        room_tool.props_open = false;
        room_tool.placing_prefab = None;
    }
    let mut rebuild = false;
    if ctrl
        && keys.just_pressed(KeyCode::KeyZ)
        && let Some(objects) = editor.undo.pop()
    {
        editor.restore(objects);
        room_tool.cancel_props();
        room_tool.drag = None;
        editor.status = "Undone".into();
        rebuild = true;
    }
    if !ctrl && keys.just_pressed(KeyCode::KeyC) {
        rebuild |= room_tool.apply_floor_action(&mut editor, FloorAction::Create);
    }
    if !ctrl && keys.just_pressed(KeyCode::KeyR) {
        let left = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
        if room_tool.placing_prefab.is_some() {
            room_tool.prefab_turns = (room_tool.prefab_turns + if left { 3 } else { 1 }) % 4;
        } else if room_tool.placing_prop.is_some() {
            room_tool.prop_rotation =
                (room_tool.prop_rotation + if left { -5. / 90. } else { 5. / 90. }).rem_euclid(4.);
        } else if let Some(i) = room_tool.selected_prop {
            if let Some(mut prop) = editor.props.get(i).cloned() {
                prop.rotation =
                    (prop.rotation + if left { -5. / 90. } else { 5. / 90. }).rem_euclid(4.);
                rebuild |= editor.place_prop(prop, Some(i));
            }
        } else {
            let action = if left {
                FloorAction::RotateLeft
            } else {
                FloorAction::RotateRight
            };
            if let Some(selection) = room_tool.selected_floor
                && editor.selected_stair(selection).is_some()
            {
                rebuild |= room_tool.apply_floor_action(&mut editor, action);
            }
        }
    }
    if !ctrl
        && keys.just_pressed(KeyCode::KeyX)
        && room_tool.placing_prop.is_none()
        && room_tool.selected_prop.is_none()
        && let Some(selection) = room_tool.selected_floor
        && selection.start == selection.end
        && editor.rooms.contains(&selection.start)
        && editor.selected_stair(selection).is_none()
    {
        let back = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
        if editor.cycle_corner(selection.start, back) {
            room_tool.cancel_props();
            rebuild = true;
        }
    }
    if !ctrl
        && keys.just_pressed(KeyCode::KeyI)
        && room_tool.placing_prop.is_none()
        && room_tool.selected_prop.is_none()
        && let Some(selection) = room_tool.selected_floor
    {
        let back = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
        if editor.cycle_ceiling(selection, back) {
            room_tool.cancel_props();
            rebuild = true;
        }
    }
    if !ctrl && keys.just_pressed(KeyCode::KeyP) && room_tool.selected_floor.is_some() {
        rebuild |= prefab_panel::run(&mut editor, &mut room_tool, prefab_panel::Action::Make);
    }
    if !ctrl
        && keys.just_pressed(KeyCode::KeyT)
        && room_tool.placing_prop.is_none()
        && room_tool.selected_prop.is_none()
        && let Some(selection) = room_tool.selected_floor
    {
        let back = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
        match cycle_stair_style(&editor, selection, if back { -1 } else { 1 }) {
            Some(style) => {
                if editor.set_stair_style(selection, style) {
                    room_tool.cancel_props();
                    rebuild = true;
                }
            }
            None if editor.selected_stair(selection).is_some() => {
                editor.status = "No other stair type fits here".into();
            }
            None => {}
        }
    }
    if keys.just_pressed(KeyCode::Backspace) || keys.just_pressed(KeyCode::Delete) {
        if let Some(i) = room_tool.selected_prop {
            rebuild |= editor.remove_prop(i);
            room_tool.cancel_props();
        } else if room_tool.placing_prop.is_none() {
            if keys.just_pressed(KeyCode::Backspace) {
                rebuild |= room_tool.apply_floor_action(&mut editor, FloorAction::Remove);
            }
            if let Some(edge) = room_tool.selected_wall {
                rebuild |= editor.convert_wall(edge, WallStyle::PLAIN);
            }
        }
    }
    let edges = editor.wall_edges();
    if room_tool
        .selected_wall
        .is_some_and(|edge| !edges.contains(&edge))
    {
        room_tool.selected_wall = None;
        room_tool.selected_floor = None;
        room_tool.cancel_props();
    }
    room_tool.hovered_wall = None;
    room_tool.prefab_hover = None;
    if let Some(cursor) = window
        .cursor_position()
        .filter(|cursor| cursor.x < window.width() - 200. || cursor.y < window.height() - 52.)
    {
        if prefab_panel::contains(&editor, &room_tool, cursor) {
            if mouse.just_pressed(MouseButton::Left) {
                rebuild |= prefab_panel::click(&mut editor, &mut room_tool, cursor);
            }
        } else if room_tool.selected_prop.is_some()
            && cursor.x >= window.width() - INSPECTOR_WIDTH
            && cursor.y < prop_picker::SELECTED_HEIGHT
        {
            if mouse.just_pressed(MouseButton::Left) {
                let x = cursor.x - (window.width() - INSPECTOR_WIDTH);
                if (48. ..=INSPECTOR_WIDTH - 48.).contains(&x)
                    && ((140. ..184.).contains(&cursor.y) || (188. ..240.).contains(&cursor.y))
                {
                    room_tool.prop_control_drag = Some(cursor.y);
                    room_tool.prop_control_recorded = false;
                }
                rebuild |= prop_picker::selected_click(
                    &mut editor,
                    &mut room_tool,
                    cursor,
                    window.width(),
                );
            }
        } else if room_tool.selected_floor.is_some()
            && cursor.x >= window.width() - INSPECTOR_WIDTH
            && cursor.y
                < INSPECTOR_TOP + floor_panel_height(&editor, room_tool.selected_floor.unwrap())
        {
            let actions = visible_floor_actions(&editor, room_tool.selected_floor.unwrap());
            if mouse.just_pressed(MouseButton::Left)
                && cursor.y >= INSPECTOR_TOP + FLOOR_ACTION_TOP - 8.
            {
                let selection = room_tool.selected_floor.unwrap();
                let top = floor_picker::top(&editor, selection);
                if cursor.y >= top {
                    // The floor and stair type lists share a spot; stair cells
                    // are never eligible for floor types.
                    if editor.selected_stair(selection).is_some() {
                        rebuild |= stair_picker::click(&mut editor, &mut room_tool, cursor);
                    } else {
                        rebuild |= floor_picker::click(&mut editor, &mut room_tool, cursor);
                    }
                } else {
                    let row = ((cursor.y - INSPECTOR_TOP - FLOOR_ACTION_TOP + 8.) / 36.) as usize;
                    if let Some(&action) = actions.get(row) {
                        rebuild |= room_tool.apply_floor_action(&mut editor, action);
                    }
                }
            }
        } else if room_tool.selected_wall.is_some()
            && cursor.x >= window.width() - INSPECTOR_WIDTH
            && cursor.y < INSPECTOR_TOP + 410.
        {
            if mouse.just_pressed(MouseButton::Left) {
                if (INSPECTOR_TOP + 58.0..INSPECTOR_TOP + 338.0).contains(&cursor.y) {
                    let row = ((cursor.y - INSPECTOR_TOP - 58.) / 28.) as usize;
                    if let Some(style) =
                        WallStyle::get(room_tool.wall_page * OPTIONS_PER_PAGE + row)
                    {
                        let edge = room_tool.selected_wall.unwrap();
                        rebuild |= editor.convert_wall(edge, style);
                    }
                }
                if (INSPECTOR_TOP + 352.0..INSPECTOR_TOP + 392.0).contains(&cursor.y) {
                    if cursor.x < window.width() - INSPECTOR_WIDTH / 2. {
                        room_tool.wall_page = room_tool.wall_page.saturating_sub(1);
                    } else {
                        room_tool.wall_page = (room_tool.wall_page + 1)
                            .min(WallStyle::count().div_ceil(OPTIONS_PER_PAGE) - 1);
                    }
                }
            }
        } else if let Ok(ray) = camera.0.viewport_to_world(camera.1, cursor)
            && let Some(point) = ray.plane_intersection_point(
                Vec3::Y * editor.height as f32,
                InfinitePlane3d::new(Vec3::Y),
            )
        {
            if room_tool.placing_prefab.is_some() {
                room_tool.prefab_hover = Some(Cell::from_point(point, editor.height));
                if mouse.just_pressed(MouseButton::Left) {
                    rebuild |= prefab_panel::place(&mut editor, &mut room_tool);
                }
            } else if let Some(kind) = room_tool.placing_prop {
                let mut prop = props::under_cursor(
                    &editor,
                    kind,
                    room_tool.prop_rotation,
                    ray.origin,
                    ray.direction.as_vec3(),
                    point,
                );
                prop.scale = if room_tool.prop_scale > 0. {
                    room_tool.prop_scale
                } else {
                    1.
                };
                room_tool.prop_preview = Some(prop.clone());
                if mouse.just_pressed(MouseButton::Left) {
                    let replacing = room_tool.moving_prop;
                    if editor.place_prop(prop, replacing) {
                        rebuild = true;
                        room_tool.moving_prop = None;
                        if replacing.is_some() {
                            room_tool.placing_prop = None;
                            room_tool.selected_prop = replacing;
                        }
                    }
                }
            } else if mouse.just_pressed(MouseButton::Left)
                && let Some(index) = props::pick(&editor, ray.origin, ray.direction.as_vec3())
            {
                room_tool.selected_prop = Some(index);
                room_tool.selected_wall = None;
                room_tool.selected_floor = None;
                room_tool.drag = None;
            } else {
                room_tool.hovered_wall =
                    walls::pick_edge(ray.origin, ray.direction.as_vec3(), &edges, editor.height);
                let mut cell = Cell::from_point(point, editor.height);
                if let Some((stair_tile, distance)) =
                    pick_stair_tile(ray.origin, ray.direction.as_vec3(), &editor)
                {
                    let wall_distance = room_tool
                        .hovered_wall
                        .and_then(|edge| {
                            walls::edge_distance(ray.origin, ray.direction.as_vec3(), edge)
                        })
                        .unwrap_or(f32::INFINITY);
                    if distance < wall_distance {
                        cell = stair_tile;
                        room_tool.hovered_wall = None;
                    }
                }
                if mouse.just_pressed(MouseButton::Left) {
                    let wall =
                        if keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight) {
                            None
                        } else {
                            room_tool.hovered_wall
                        };
                    room_tool.drag = Some(FloorDrag {
                        selection: FloorSelection {
                            start: cell,
                            end: cell,
                        },
                        pointer_start: cursor,
                        wall,
                    });
                    room_tool.selected_wall = None;
                    room_tool.selected_floor = None;
                    room_tool.cancel_props();
                    room_tool.props_open = false;
                }
                if let Some(mut drag) = room_tool.drag {
                    drag.selection.end = Cell([cell.0[0], drag.selection.start.0[1], cell.0[2]]);
                    room_tool.drag = Some(drag);
                    if mouse.just_released(MouseButton::Left) {
                        if cursor.distance(drag.pointer_start) < 6. && drag.wall.is_some() {
                            room_tool.selected_wall = drag.wall;
                            let current = drag
                                .wall
                                .and_then(|edge| editor.walls.get(&edge).copied())
                                .unwrap_or(WallStyle::PLAIN);
                            room_tool.wall_page = current.0 as usize / OPTIONS_PER_PAGE;
                        } else {
                            room_tool.selected_floor =
                                Some(if cursor.distance(drag.pointer_start) < 6. {
                                    FloorSelection {
                                        start: drag.selection.start,
                                        end: drag.selection.start,
                                    }
                                } else {
                                    drag.selection
                                });
                        }
                        room_tool.drag = None;
                    }
                }
            }
        }
    }
    // Releasing outside the canvas cancels the pending rectangle.
    if room_tool.drag.is_some() && !mouse.pressed(MouseButton::Left) {
        room_tool.drag = None;
    }
    if rebuild {
        dirty.0 = true;
    }
}

fn setup_wall_highlight(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.spawn((
        WallHighlight,
        Mesh3d(meshes.add(Cuboid::new(1., 1., 1.))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgba(1., 0.55, 0.08, 0.32),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            ..default()
        })),
        bevy::light::NotShadowCaster,
        Visibility::Hidden,
    ));
}

fn update_wall_highlight(
    tool: Res<RoomTool>,
    mut highlight: Single<(&mut Transform, &mut Visibility), With<WallHighlight>>,
) {
    let (transform, visibility) = &mut *highlight;
    if let Some(edge) = tool.selected_wall {
        // Enclose the wall's decorative details as well as its main faces.
        let pack = pack::get();
        let (along, up, depth) = (
            pack.grid.tile + 0.04,
            pack.walls.height + 0.04,
            pack.walls.highlight_depth,
        );
        **transform =
            Transform::from_translation(edge.center() + Vec3::Y * (pack.walls.height / 2.))
                .with_scale(if edge.axis == 0 {
                    Vec3::new(along, up, depth)
                } else {
                    Vec3::new(depth, up, along)
                });
        **visibility = Visibility::Visible;
    } else {
        **visibility = Visibility::Hidden;
    }
}

fn setup_floor_highlight(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.spawn((
        FloorHighlight,
        Mesh3d(meshes.add(Cuboid::new(1., 1., 1.))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgba(0.12, 0.6, 1., 0.3),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            ..default()
        })),
        bevy::light::NotShadowCaster,
        Visibility::Hidden,
    ));
}

fn update_floor_highlight(
    tool: Res<RoomTool>,
    mut highlight: Single<(&mut Transform, &mut Visibility), With<FloorHighlight>>,
) {
    let (transform, visibility) = &mut *highlight;
    if let Some(selection) = tool.drag.map(|drag| drag.selection).or(tool.selected_floor)
        && selection.cells().is_some()
    {
        let a = selection.start.center();
        let b = selection.end.center();
        **transform = Transform::from_translation(
            (a + b) / 2. + Vec3::Y * overlay_lift(FLOOR_HIGHLIGHT_LIFT),
        )
        .with_scale(Vec3::new(
            (a.x - b.x).abs() + tile(),
            0.04,
            (a.z - b.z).abs() + tile(),
        ));
        **visibility = Visibility::Visible;
    } else {
        **visibility = Visibility::Hidden;
    }
}

type FloorPanelFilter = (With<FloorInspectorPart>, Without<FloorActionLabel>);

fn update_floor_inspector(
    editor: Res<Editor>,
    tool: Res<RoomTool>,
    mut parts: Query<(&mut Node, Has<FloorPanelBackground>), FloorPanelFilter>,
    mut summary: Single<&mut Text, With<FloorSummary>>,
    mut actions: Query<(&FloorActionLabel, &mut TextColor, Option<&mut Node>)>,
    mut states: Query<(&mut TextSpan, &FloorActionLabel), With<ActionState>>,
) {
    let selection = tool.selected_floor;
    let visible = selection
        .map(|s| visible_floor_actions(&editor, s))
        .unwrap_or_default();
    for (mut node, background) in &mut parts {
        node.display = if selection.is_some() {
            Display::Flex
        } else {
            Display::None
        };
        if background {
            node.height = px(selection
                .map(|s| floor_panel_height(&editor, s))
                .unwrap_or(FLOOR_ACTION_TOP + 32.));
        }
    }
    let counts = selection.and_then(|s| s.counts(&editor.rooms));
    let stair = selection.and_then(|s| editor.selected_stair(s));
    summary.0 = match counts {
        Some((total, occupied)) => match stair {
            Some(stair) => format!(
                "SELECTED STAIRS\n{} degrees / floor {} to {}",
                stair.rotation as u32 * 90,
                stair.base.0[1] / pack::get().grid.floor_step + 1,
                stair.base.0[1] / pack::get().grid.floor_step + 2
            ),
            None => format!("SELECTED FLOOR\n{total} cells / {occupied} in rooms"),
        },
        None => "Selection too large\nMaximum 4096 cells".into(),
    };
    let corner = selection
        .filter(|s| s.start == s.end)
        .and_then(|s| editor.floors.get(&s.start))
        .and_then(|p| Some((p.corner?, floors::corner_def(p.style)?.open)));
    let ceiling = selection
        .and_then(|s| editor.floors.get(&s.start))
        .and_then(|p| floors::ceiling_styles().get(p.ceiling?));
    for (mut span, label) in &mut states {
        span.0 = match (label.0, corner, ceiling) {
            (FloorAction::Corner, Some((corner, open)), _) => format!(
                "{} ({})",
                corner.name().to_uppercase(),
                if open { "cut" } else { "edge" }
            ),
            (FloorAction::Ceiling, _, Some(def)) => def.label.clone(),
            _ => "none".into(),
        };
    }
    for (label, mut color, node) in &mut actions {
        let row = visible.iter().position(|a| *a == label.0);
        if let Some(mut node) = node {
            node.display = if row.is_some() {
                Display::Flex
            } else {
                Display::None
            };
            if let Some(row) = row {
                node.top = px(INSPECTOR_TOP + FLOOR_ACTION_TOP + row as f32 * 36.);
            }
        }
        let enabled = selection.is_some_and(|s| {
            matches!(
                label.0,
                FloorAction::Create
                    | FloorAction::Remove
                    | FloorAction::Spawn
                    | FloorAction::ClearSpawn
                    | FloorAction::Corner
                    | FloorAction::Ceiling
            ) || editor.plan_stair_action(s, label.0).is_ok()
        });
        color.0 = if enabled {
            Color::srgb(0.9, 0.8, 0.5)
        } else {
            Color::srgb(0.35, 0.4, 0.46)
        };
    }
}

fn floor_visibility(
    editor: Res<Editor>,
    tool: Res<RoomTool>,
    view: Res<View>,
    play: Res<playtest::Playtest>,
    mut placed: Query<(&Placed, &mut Visibility, Has<CeilingModel>)>,
) {
    // The orbit camera looks down through where ceilings would be.
    let inside = play.active || view.free.is_some() || tool.show_ceilings;
    for (placement, mut visibility, ceiling) in &mut placed {
        *visibility = if ceiling && !inside {
            Visibility::Hidden
        } else if play.active
            || view.free.is_some()
            || tool.show_all
            || placement.0 <= editor.height as f32
        {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
    }
}

fn draw_grid(
    mut gizmos: Gizmos,
    editor: Res<Editor>,
    view: Res<View>,
    tool: Res<RoomTool>,
    play: Res<playtest::Playtest>,
    overlays: Res<Overlays>,
) {
    if play.active || !overlays.0 {
        return;
    }
    if let Some(spawn) = editor.spawn
        && (tool.show_all || spawn.0[1] <= editor.height)
    {
        gizmos.circle(
            Isometry3d::new(
                spawn.center() + Vec3::Y * overlay_lift(CELL_MARK_LIFT),
                Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2),
            ),
            0.55,
            Color::srgb(0.3, 1., 0.6),
        );
        gizmos.arrow(
            spawn.center() + Vec3::Y * overlay_lift(ARROW_LIFT),
            spawn.center() + Vec3::Y * 1.8,
            Color::srgb(0.3, 1., 0.6),
        );
    }
    let snap = tile();
    let center = (view.target / snap).round() * snap
        + Vec3::new(pack::get().half_tile(), 0., pack::get().half_tile());
    let y = editor.height as f32 + overlay_lift(GRID_LIFT);
    for i in -25..=25 {
        let offset = i as f32 * snap;
        let extent = 25. * snap;
        // Gizmos pass through the scene's tonemapper, which darkens dim colours.
        let color = if i == 0 {
            Color::srgb(0.40, 0.56, 0.68)
        } else {
            Color::srgb(0.20, 0.27, 0.36)
        };
        gizmos.line(
            Vec3::new(center.x + offset, y, center.z - extent),
            Vec3::new(center.x + offset, y, center.z + extent),
            color,
        );
        gizmos.line(
            Vec3::new(center.x - extent, y, center.z + offset),
            Vec3::new(center.x + extent, y, center.z + offset),
            color,
        );
    }
    props::draw(&mut gizmos, &editor, &tool);
    prefab_panel::draw(&mut gizmos, &editor, &tool);
    if let Some(edge) = tool.hovered_wall {
        outline_wall(&mut gizmos, edge, Color::srgb(0.4, 0.8, 1.));
    }
    if let Some(edge) = tool.selected_wall {
        outline_wall(&mut gizmos, edge, Color::srgb(1., 0.72, 0.25));
    }
    if let Some(stair) = tool
        .selected_floor
        .and_then(|selection| editor.selected_stair(selection))
    {
        let footprint = stair.footprint();
        let low = footprint[footprint.len() - 1];
        gizmos.arrow(
            (low.center() + stair.lower_landing().center()) / 2.
                + Vec3::Y * overlay_lift(ARROW_LIFT),
            (stair.opening().center() + stair.upper_landing().center()) / 2.
                + Vec3::Y * overlay_lift(ARROW_LIFT),
            Color::srgb(1., 0.75, 0.25),
        );
    }
    if let Some(selection) = tool.drag.map(|drag| drag.selection).or(tool.selected_floor)
        && let Some(cells) = selection.cells()
    {
        let color = Color::srgb(0.4, 0.8, 1.);
        let h = pack::get().half_tile();
        let corners = [
            Vec3::new(-h, 0., -h),
            Vec3::new(h, 0., -h),
            Vec3::new(h, 0., h),
            Vec3::new(-h, 0., h),
        ];
        for Cell([x, y, z]) in cells {
            let center = Vec3::new(
                x as f32 * tile(),
                y as f32 + overlay_lift(CELL_MARK_LIFT),
                z as f32 * tile(),
            );
            for i in 0..4 {
                gizmos.line(center + corners[i], center + corners[(i + 1) % 4], color);
            }
            // A cut corner shows its diagonal.
            if let Some(corner) = floors::corner_of(&editor.floors, Cell([x, y, z])) {
                let (sx, sz) = corner.sign();
                let vertex = center + Vec3::new(sx * h, 0., sz * h);
                gizmos.line(vertex - Vec3::X * sx * h, vertex - Vec3::Z * sz * h, color);
            }
        }
    }
}

fn outline_wall(gizmos: &mut Gizmos, edge: Edge, color: Color) {
    let pack = pack::get();
    let half = if edge.axis == 0 {
        Vec3::X * pack.half_tile()
    } else {
        Vec3::Z * pack.half_tile()
    };
    let up = Vec3::Y * pack.walls.height;
    let a = edge.center() - half;
    let b = edge.center() + half;
    gizmos.line(a, b, color);
    gizmos.line(a, a + up, color);
    gizmos.line(b, b + up, color);
    gizmos.line(a + up, b + up, color);
}

fn update_inspector(
    editor: Res<Editor>,
    tool: Res<RoomTool>,
    mut parts: Query<&mut Node, With<InspectorPart>>,
    mut rows: Query<(&VariantRow, &mut Text, &mut TextColor), Without<VariantPager>>,
    mut pager: Single<&mut Text, With<VariantPager>>,
) {
    for mut node in &mut parts {
        node.display = if tool.selected_wall.is_some() {
            Display::Flex
        } else {
            Display::None
        };
    }
    let current = tool
        .selected_wall
        .and_then(|edge| editor.walls.get(&edge).copied())
        .unwrap_or(WallStyle::PLAIN);
    for (row, mut text, mut color) in &mut rows {
        if let Some(style) = WallStyle::get(tool.wall_page * OPTIONS_PER_PAGE + row.0) {
            text.0 = format!(
                "{} {}",
                if style == current { ">" } else { " " },
                style.label()
            );
            color.0 = if style == current {
                Color::srgb(0.98, 0.74, 0.35)
            } else {
                Color::srgb(0.75, 0.82, 0.9)
            };
        } else {
            text.0.clear();
        }
    }
    pager.0 = format!(
        "< Previous   {}/{}   Next >",
        tool.wall_page + 1,
        WallStyle::count().div_ceil(OPTIONS_PER_PAGE)
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn action_caption_scenes_preserve_shortcuts_and_live_corner_text() {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin::default(),
            bevy::scene::ScenePlugin,
        ));
        for (action, caption, shortcut) in [
            (FloorAction::Create, "Create room", "C"),
            (FloorAction::Remove, "Remove cells [Backspace]", "Backspace"),
            (FloorAction::Corner, "Cut corner [X]: none", "X"),
            (FloorAction::Ceiling, "Ceiling [I]: none", "I"),
        ] {
            let root = app
                .world_mut()
                .spawn_scene(floor_action_caption(action))
                .unwrap()
                .id();
            let world = app.world();
            let children = world.get::<Children>(root).unwrap();
            let text: String = children
                .iter()
                .map(|child| world.get::<TextSpan>(child).unwrap().0.as_str())
                .collect();
            assert_eq!(text, caption);
            let underlined: String = children
                .iter()
                .filter(|child| world.get::<bevy::text::Underline>(*child).is_some())
                .map(|child| world.get::<TextSpan>(child).unwrap().0.as_str())
                .collect();
            assert_eq!(underlined, shortcut);
            for child in children.iter() {
                assert!(world.get::<FloorActionLabel>(child).unwrap().0 == action);
            }
            let corners: Vec<_> = children
                .iter()
                .filter(|child| world.get::<ActionState>(*child).is_some())
                .collect();
            assert_eq!(
                corners.len(),
                usize::from(matches!(action, FloorAction::Corner | FloorAction::Ceiling))
            );
        }
    }

    fn empty_editor() -> Editor {
        Editor {
            layers: Default::default(),
            editing: None,
            height: 0,
            spawn: None,
            rooms: BTreeSet::new(),
            regions: vec![],
            walls: WallOverrides::new(),
            stairs: BTreeSet::new(),
            floors: crate::floors::Overrides::new(),
            props: vec![],
            undo: vec![],
            status: String::new(),
        }
    }

    #[test]
    fn spawn_placement_moves_and_is_removed_with_its_floor_and_undoable() {
        let mut editor = empty_editor();
        let a = Cell([0, 0, 0]);
        let b = Cell([1, 0, 0]);
        let selection = FloorSelection { start: a, end: b };
        editor.apply_floor_action(selection, FloorAction::Create);
        assert!(!editor.apply_floor_action(selection, FloorAction::Spawn));
        let first = FloorSelection { start: a, end: a };
        let second = FloorSelection { start: b, end: b };
        assert!(editor.apply_floor_action(first, FloorAction::Spawn));
        assert_eq!(editor.spawn, Some(a));
        assert!(editor.apply_floor_action(second, FloorAction::Spawn));
        assert_eq!(editor.spawn, Some(b));
        assert!(editor.apply_floor_action(second, FloorAction::Remove));
        assert_eq!(editor.spawn, None);
        let snapshot = editor.undo.pop().unwrap();
        editor.restore(snapshot);
        assert_eq!(editor.spawn, Some(b));
        assert!(editor.apply_floor_action(second, FloorAction::Stairs));
        assert_eq!(editor.spawn, None);
    }

    #[test]
    fn number_keys_select_only_floors_one_to_nine() {
        for (key, height) in [
            (KeyCode::Digit1, 0),
            (KeyCode::Digit2, 4),
            (KeyCode::Digit9, 32),
        ] {
            let mut keys = ButtonInput::default();
            keys.press(key);
            assert_eq!(number_floor(&keys), Some(height));
        }
        let mut keys = ButtonInput::default();
        keys.press(KeyCode::Digit0);
        assert_eq!(number_floor(&keys), None);
    }

    #[test]
    fn selected_tile_converts_rotates_and_reverts_without_losing_selection() {
        let mut editor = empty_editor();
        let cell = Cell([0, 0, 0]);
        let selection = FloorSelection {
            start: cell,
            end: cell,
        };
        editor.apply_floor_action(selection, FloorAction::Create);
        let mut tool = RoomTool {
            selected_floor: Some(selection),
            ..default()
        };
        assert!(tool.apply_floor_action(&mut editor, FloorAction::Stairs));
        assert_eq!(tool.selected_floor, Some(selection));
        assert!(visible_floor_actions(&editor, selection).contains(&FloorAction::RotateRight));
        assert_eq!(editor.selected_stair(selection).unwrap().rotation, 0);
        let before_rotation = editor.snapshot();
        assert!(tool.apply_floor_action(&mut editor, FloorAction::RotateRight));
        assert_eq!(editor.selected_stair(selection).unwrap().rotation, 1);
        assert_eq!(tool.selected_floor, Some(selection));
        let snapshot = editor.undo.pop().unwrap();
        editor.restore(snapshot);
        assert_eq!(editor.snapshot(), before_rotation);
        let upper = editor.selected_stair(selection).unwrap().opening();
        let upper_selection = FloorSelection {
            start: upper,
            end: upper,
        };
        assert!(editor.apply_floor_action(upper_selection, FloorAction::RotateLeft));
        assert_eq!(editor.selected_stair(selection).unwrap().rotation, 3);
        let cells = editor.rooms.clone();
        assert!(tool.apply_floor_action(&mut editor, FloorAction::Floor));
        assert!(editor.stairs.is_empty());
        assert_eq!(editor.rooms, cells);
        assert!(
            floors::placements(&editor.snapshot())
                .iter()
                .any(|p| p.role == Role::Floor
                    && Cell::from_point(Vec3::from_array(p.position), p.position[1] as i32)
                        == upper)
        );
    }

    #[test]
    fn blocked_stair_rotation_is_atomic_and_does_not_add_an_undo_step() {
        let mut editor = empty_editor();
        let base = Cell([0, 0, 0]);
        let selection = FloorSelection {
            start: base,
            end: base,
        };
        editor.apply_floor_action(selection, FloorAction::Create);
        editor.apply_floor_action(selection, FloorAction::Stairs);
        let other = Cell([-1, 0, 0]);
        editor.apply_floor_action(
            FloorSelection {
                start: other,
                end: other,
            },
            FloorAction::Create,
        );
        rooms::add_stair(
            &mut editor.rooms,
            &mut editor.stairs,
            Stair::new(other, 2),
            &mut editor.regions,
        )
        .unwrap();
        let before = editor.snapshot();
        let undo_count = editor.undo.len();
        assert!(!editor.apply_floor_action(selection, FloorAction::RotateRight));
        assert_eq!(editor.snapshot(), before);
        assert_eq!(editor.undo.len(), undo_count);
    }

    #[test]
    fn stair_inspector_shows_conversion_then_rotation_actions() {
        let mut editor = empty_editor();
        let cell = Cell([0, 0, 0]);
        let selection = FloorSelection {
            start: cell,
            end: cell,
        };
        editor.apply_floor_action(selection, FloorAction::Create);
        let mut app = App::new();
        app.insert_resource(editor);
        app.insert_resource(RoomTool {
            selected_floor: Some(selection),
            ..default()
        });
        app.add_systems(Update, update_floor_inspector);
        app.world_mut()
            .spawn((FloorInspectorPart, FloorPanelBackground, Node::default()));
        app.world_mut().spawn((FloorSummary, Text::new("")));
        let convert = app
            .world_mut()
            .spawn((
                FloorInspectorPart,
                FloorActionLabel(FloorAction::Stairs),
                Node::default(),
                TextColor::default(),
            ))
            .id();
        let rotate = app
            .world_mut()
            .spawn((
                FloorInspectorPart,
                FloorActionLabel(FloorAction::RotateRight),
                Node::default(),
                TextColor::default(),
            ))
            .id();
        app.update();
        assert_eq!(
            app.world().get::<Node>(convert).unwrap().display,
            Display::Flex
        );
        assert_eq!(
            app.world().get::<Node>(rotate).unwrap().display,
            Display::None
        );
        app.world_mut()
            .resource_mut::<Editor>()
            .apply_floor_action(selection, FloorAction::Stairs);
        app.update();
        assert_eq!(
            app.world().get::<Node>(convert).unwrap().display,
            Display::None
        );
        assert_eq!(
            app.world().get::<Node>(rotate).unwrap().display,
            Display::Flex
        );
    }

    #[test]
    fn cut_corners_open_two_walls_and_undo_restores_overrides_and_props() {
        let mut editor = empty_editor();
        editor.apply_floor_action(
            FloorSelection {
                start: Cell([0, 0, 0]),
                end: Cell([2, 0, 1]),
            },
            FloorAction::Create,
        );
        let cell = Cell([2, 0, 0]);
        let [north, east] = Corner::NE.edges(cell);
        assert!(editor.convert_wall(east, crate::walls::style("Door")));
        let banner = props::mounted(props::kind("banner_red"), north, cell, 0.).unwrap();
        assert!(editor.place_prop(banner, None));
        let before = editor.snapshot();
        let walls = editor.wall_edges();
        let undo = editor.undo.len();
        assert_eq!(editor.set_corner(cell, Some(Corner::NE)), Ok(true));
        assert_eq!(editor.undo.len(), undo + 1);
        let opened: BTreeSet<_> = walls.difference(&editor.wall_edges()).copied().collect();
        assert_eq!(opened, BTreeSet::from([north, east]));
        assert!(editor.wall_edges().is_subset(&walls));
        assert!(editor.walls.is_empty());
        assert!(editor.props.is_empty());
        assert_eq!(editor.status, "Corner: NE (cut)");
        // Opened edges cannot be given a wall style.
        assert!(!editor.convert_wall(east, crate::walls::style("Door")));
        let snapshot = editor.undo.pop().unwrap();
        editor.restore(snapshot);
        assert_eq!(editor.snapshot(), before);
        assert_eq!(editor.wall_edges(), walls);
    }

    #[test]
    fn blend_corners_keep_every_wall() {
        let mut editor = empty_editor();
        let cell = Cell([0, 0, 0]);
        editor.apply_floor_action(tile_at(cell), FloorAction::Create);
        let walls = editor.wall_edges();
        assert!(editor.paint_floor(tile_at(cell), 1));
        assert_eq!(editor.set_corner(cell, Some(Corner::SE)), Ok(true));
        assert_eq!(editor.status, "Corner: SE (edge)");
        assert_eq!(editor.wall_edges(), walls);
    }

    #[test]
    fn corner_action_cycles_allowed_corners_and_is_one_undo_step() {
        let mut editor = empty_editor();
        editor.apply_floor_action(
            FloorSelection {
                start: Cell([0, 0, 0]),
                end: Cell([2, 0, 2]),
            },
            FloorAction::Create,
        );
        let cell = Cell([0, 0, 0]);
        let selection = tile_at(cell);
        assert!(visible_floor_actions(&editor, selection).contains(&FloorAction::Corner));
        let undo = editor.undo.len();
        assert!(editor.apply_floor_action(selection, FloorAction::Corner));
        assert_eq!(floors::corner_of(&editor.floors, cell), Some(Corner::NW));
        assert_eq!(editor.undo.len(), undo + 1);
        assert!(editor.apply_floor_action(selection, FloorAction::Corner));
        assert_eq!(floors::corner_of(&editor.floors, cell), None);
        assert_eq!(editor.undo.len(), undo + 2);
        assert!(editor.floors.is_empty());
        // Backwards from none reaches the same single option.
        assert!(editor.cycle_corner(cell, true));
        assert_eq!(floors::corner_of(&editor.floors, cell), Some(Corner::NW));
        let snapshot = editor.undo.pop().unwrap();
        editor.restore(snapshot);
        assert!(editor.floors.is_empty());
        // The interior has no open corner, but a blend corner fits anywhere.
        let middle = tile_at(Cell([1, 0, 1]));
        assert!(!visible_floor_actions(&editor, middle).contains(&FloorAction::Corner));
        assert!(!editor.apply_floor_action(middle, FloorAction::Corner));
        assert_eq!(editor.status, "Cut corners need an outer room corner");
        assert!(editor.paint_floor(middle, 1));
        assert!(visible_floor_actions(&editor, middle).contains(&FloorAction::Corner));
        let order: Vec<_> = (0..5)
            .map(|_| {
                assert!(editor.apply_floor_action(middle, FloorAction::Corner));
                floors::corner_of(&editor.floors, middle.start)
            })
            .collect();
        assert_eq!(
            order,
            [
                Some(Corner::NE),
                Some(Corner::SE),
                Some(Corner::SW),
                Some(Corner::NW),
                None
            ]
        );
        // Rectangles never cycle a corner.
        let both = FloorSelection {
            start: Cell([0, 0, 0]),
            end: Cell([1, 0, 0]),
        };
        assert!(!visible_floor_actions(&editor, both).contains(&FloorAction::Corner));
        assert!(!editor.apply_floor_action(both, FloorAction::Corner));
    }

    #[test]
    fn floor_inspector_shows_the_selected_corner() {
        let mut editor = empty_editor();
        let cell = Cell([0, 0, 0]);
        editor.apply_floor_action(tile_at(cell), FloorAction::Create);
        let mut app = App::new();
        app.insert_resource(editor);
        app.insert_resource(RoomTool {
            selected_floor: Some(tile_at(cell)),
            ..default()
        });
        app.add_systems(Update, update_floor_inspector);
        app.world_mut()
            .spawn((FloorInspectorPart, FloorPanelBackground, Node::default()));
        app.world_mut().spawn((FloorSummary, Text::new("")));
        let row = app
            .world_mut()
            .spawn((
                FloorInspectorPart,
                FloorActionLabel(FloorAction::Corner),
                Node::default(),
                TextColor::default(),
            ))
            .id();
        let state = app
            .world_mut()
            .spawn((
                TextSpan::new(""),
                ActionState,
                FloorActionLabel(FloorAction::Corner),
            ))
            .id();
        app.update();
        assert_eq!(app.world().get::<Node>(row).unwrap().display, Display::Flex);
        assert_eq!(app.world().get::<TextSpan>(state).unwrap().0, "none");
        assert_eq!(
            app.world_mut()
                .resource_mut::<Editor>()
                .set_corner(cell, Some(Corner::NE)),
            Ok(true)
        );
        app.update();
        assert_eq!(app.world().get::<TextSpan>(state).unwrap().0, "NE (cut)");
    }

    fn tile_at(cell: Cell) -> FloorSelection {
        FloorSelection {
            start: cell,
            end: cell,
        }
    }

    #[test]
    fn stair_style_changes_keep_rotation_undo_and_select_from_every_cell() {
        let mut editor = empty_editor();
        editor.apply_floor_action(
            FloorSelection {
                start: Cell([-1, 0, 0]),
                end: Cell([1, 0, 3]),
            },
            FloorAction::Create,
        );
        let base = tile_at(Cell([0, 0, 1]));
        assert!(editor.apply_floor_action(base, FloorAction::Stairs));
        assert_eq!(
            editor
                .plan_stair_style(base, StairStyle::DEFAULT)
                .unwrap_err(),
            "Stairs already use that style"
        );
        assert_eq!(
            editor
                .plan_stair_style(tile_at(Cell([1, 0, 3])), StairStyle::DEFAULT)
                .unwrap_err(),
            "Select stairs"
        );
        let before = editor.snapshot();
        let long = rooms::stair_style("Long");
        assert!(editor.set_stair_style(base, long));
        assert_eq!(editor.status, "Stairs: Long stairs");
        let stair = editor.selected_stair(base).unwrap();
        assert_eq!(stair.style, long);
        // The second cell selects the stair too; the opening still does.
        assert_eq!(editor.selected_stair(tile_at(Cell([0, 0, 2]))), Some(stair));
        assert_eq!(editor.selected_stair(tile_at(stair.opening())), Some(stair));
        assert_eq!(editor.selected_stair(tile_at(Cell([0, 0, 3]))), None);
        assert!(!editor.valid_spawn(Cell([0, 0, 2])));
        // Rotating keeps the style; rotating from the second cell works too.
        assert!(editor.apply_floor_action(tile_at(Cell([0, 0, 2])), FloorAction::RotateRight));
        let rotated = editor.selected_stair(base).unwrap();
        assert_eq!((rotated.rotation, rotated.style), (1, long));
        let snapshot = editor.undo.pop().unwrap();
        editor.restore(snapshot);
        let snapshot = editor.undo.pop().unwrap();
        editor.restore(snapshot);
        assert_eq!(editor.snapshot(), before);
        // In a room three cells wide every style fits, so cycling takes the
        // neighbouring style in either direction.
        assert_eq!(
            cycle_stair_style(&editor, base, 1),
            Some(rooms::stair_style("Stone"))
        );
        assert_eq!(
            cycle_stair_style(&editor, base, -1),
            StairStyle::get(StairStyle::count() - 1)
        );
        // Beside the first stair a wide stair does not fit, so cycling passes over it.
        let edge = tile_at(Cell([1, 0, 1]));
        assert!(editor.apply_floor_action(edge, FloorAction::Stairs));
        let stone = rooms::stair_style("Stone");
        assert!(editor.set_stair_style(edge, stone));
        assert!(
            editor
                .plan_stair_style(edge, rooms::stair_style("Wide"))
                .is_err()
        );
        assert_ne!(
            cycle_stair_style(&editor, edge, 1),
            Some(rooms::stair_style("Wide"))
        );
        assert!(!editor.set_stair_style(edge, rooms::stair_style("Wide")));
        assert!(
            editor.status.starts_with("Wide stairs need") || editor.status.contains("overlaps")
        );
    }

    #[test]
    fn stair_type_list_shows_only_for_selected_stairs() {
        let mut editor = empty_editor();
        let cell = Cell([0, 0, 0]);
        let selection = tile_at(cell);
        editor.apply_floor_action(selection, FloorAction::Create);
        let mut app = App::new();
        app.insert_resource(editor);
        app.insert_resource(RoomTool {
            selected_floor: Some(selection),
            ..default()
        });
        app.add_systems(Update, stair_picker::update);
        let header = app
            .world_mut()
            .spawn((
                stair_picker::Picker(stair_picker::HEADER),
                Text::new(""),
                TextColor::default(),
                Node::default(),
            ))
            .id();
        let rows: Vec<_> = (0..StairStyle::count())
            .map(|i| {
                app.world_mut()
                    .spawn((
                        stair_picker::Picker(i),
                        Text::new(""),
                        TextColor::default(),
                        Node::default(),
                    ))
                    .id()
            })
            .collect();
        app.update();
        assert_eq!(
            app.world().get::<Node>(header).unwrap().display,
            Display::None
        );
        app.world_mut()
            .resource_mut::<Editor>()
            .apply_floor_action(selection, FloorAction::Stairs);
        app.update();
        assert_eq!(
            app.world().get::<Node>(header).unwrap().display,
            Display::Flex
        );
        assert_eq!(app.world().get::<Text>(header).unwrap().0, "STAIR TYPE");
        assert_eq!(
            app.world().get::<Text>(rows[0]).unwrap().0,
            "> Narrow stairs"
        );
        assert_eq!(
            app.world().get::<Text>(rows[1]).unwrap().0,
            "  Stone stairs"
        );
        // A lone cell has no room behind or beside it, so Long and Wide are greyed.
        let wide = rooms::stair_style("Wide").0 as usize;
        let grey = Color::srgb(0.35, 0.4, 0.46);
        assert_eq!(app.world().get::<TextColor>(rows[wide]).unwrap().0, grey);
        assert_ne!(app.world().get::<TextColor>(rows[1]).unwrap().0, grey);
        let editor = app.world().resource::<Editor>();
        assert!(floor_panel_height(editor, selection) >= FLOOR_ACTION_TOP + stair_picker::height());
        app.world_mut().resource_mut::<RoomTool>().selected_floor = None;
        app.update();
        assert_eq!(
            app.world().get::<Node>(rows[0]).unwrap().display,
            Display::None
        );
    }

    #[test]
    fn stairs_can_be_picked_from_either_connected_floor() {
        let mut editor = empty_editor();
        let base = Cell([0, 0, 0]);
        let selection = FloorSelection {
            start: base,
            end: base,
        };
        editor.apply_floor_action(selection, FloorAction::Create);
        editor.apply_floor_action(selection, FloorAction::Stairs);
        let origin = Vec3::new(0., 12., 0.);
        let direction = -Vec3::Y;
        assert_eq!(pick_stair_tile(origin, direction, &editor).unwrap().0, base);
        editor.height = 4;
        assert_eq!(
            pick_stair_tile(origin, direction, &editor).unwrap().0,
            Cell([0, 4, 0])
        );
    }

    #[test]
    fn floor_selection_waits_for_action_and_creation_is_one_undo_step() {
        let mut editor = empty_editor();
        let selection = FloorSelection {
            start: Cell([0, 0, 0]),
            end: Cell([2, 0, 1]),
        };
        let tool = RoomTool {
            selected_floor: Some(selection),
            ..default()
        };
        assert_eq!(
            tool.selected_floor.unwrap().counts(&editor.rooms),
            Some((6, 0))
        );
        assert!(editor.rooms.is_empty());
        assert!(editor.undo.is_empty());
        assert!(!editor.apply_floor_action(selection, FloorAction::Remove));
        assert!(editor.apply_floor_action(selection, FloorAction::Create));
        assert_eq!(editor.rooms.len(), 6);
        assert_eq!(editor.regions.len(), 1);
        assert_eq!(editor.undo.len(), 1);
        assert!(!editor.apply_floor_action(selection, FloorAction::Create));
        let snapshot = editor.undo.pop().unwrap();
        editor.restore(snapshot);
        assert!(editor.rooms.is_empty());
    }

    #[test]
    fn selected_cell_removal_prunes_connections_and_undo_restores_them() {
        let mut editor = empty_editor();
        let base = Cell([0, 0, 0]);
        editor.apply_floor_action(
            FloorSelection {
                start: base,
                end: base,
            },
            FloorAction::Create,
        );
        rooms::add_stair(
            &mut editor.rooms,
            &mut editor.stairs,
            Stair::new(base, 0),
            &mut editor.regions,
        )
        .unwrap();
        let wall = Edge::side(base, 1);
        editor.walls.insert(wall, walls::style("WindowOpen"));
        let before = editor.snapshot();
        let mixed = FloorSelection {
            start: Cell([-1, 0, 0]),
            end: Cell([0, 0, 1]),
        };
        assert_eq!(mixed.counts(&editor.rooms), Some((4, 2)));
        // Creating over a partly occupied rectangle extends the room into an L.
        assert!(editor.apply_floor_action(mixed, FloorAction::Create));
        assert_eq!(editor.rooms.len(), 6);
        let snapshot = editor.undo.pop().unwrap();
        editor.restore(snapshot);
        assert_eq!(editor.snapshot(), before);
        assert!(editor.apply_floor_action(mixed, FloorAction::Remove));
        assert_eq!(editor.rooms.len(), 2); // Upper floor remains.
        assert!(editor.stairs.is_empty());
        assert!(editor.walls.is_empty());
        let snapshot = editor.undo.pop().unwrap();
        editor.restore(snapshot);
        assert_eq!(editor.snapshot(), before);
    }

    #[test]
    fn selection_creation_keeps_adjacent_rooms_separate() {
        let mut editor = empty_editor();
        let a = Cell([0, 0, 0]);
        let b = Cell([1, 0, 0]);
        assert!(
            editor.apply_floor_action(FloorSelection { start: a, end: a }, FloorAction::Create)
        );
        assert!(
            editor.apply_floor_action(FloorSelection { start: b, end: b }, FloorAction::Create)
        );
        assert_eq!(editor.regions.len(), 2);
        assert!(rooms::boundary(&editor.rooms, &editor.regions).contains(&Edge::side(a, 1)));
    }

    #[test]
    fn selected_floor_stays_shaded_after_drag_and_clears_on_deselect() {
        let mut app = App::new();
        app.insert_resource(RoomTool {
            selected_floor: Some(FloorSelection {
                start: Cell([-1, 4, 0]),
                end: Cell([1, 4, 1]),
            }),
            ..default()
        });
        app.add_systems(Update, update_floor_highlight);
        let highlight = app
            .world_mut()
            .spawn((FloorHighlight, Transform::default(), Visibility::Hidden))
            .id();
        app.update();
        assert_eq!(
            *app.world().get::<Visibility>(highlight).unwrap(),
            Visibility::Visible
        );
        assert_eq!(
            app.world().get::<Transform>(highlight).unwrap().scale,
            Vec3::new(12., 0.04, 8.)
        );
        app.world_mut().resource_mut::<RoomTool>().selected_floor = None;
        app.update();
        assert_eq!(
            *app.world().get::<Visibility>(highlight).unwrap(),
            Visibility::Hidden
        );
    }

    #[test]
    fn converting_and_restoring_walls_supports_undo_without_duplicate_noop_steps() {
        let cell = Cell([0, 0, 0]);
        let edge = Edge::side(cell, 0);
        let mut editor = Editor {
            layers: Default::default(),
            editing: None,
            height: 0,
            spawn: None,
            rooms: BTreeSet::from([cell]),
            regions: vec![],
            walls: WallOverrides::new(),
            stairs: BTreeSet::new(),
            floors: crate::floors::Overrides::new(),
            props: vec![],
            undo: vec![],
            status: String::new(),
        };
        assert!(editor.convert_wall(edge, walls::style("Door")));
        assert!(editor.convert_wall(edge, walls::style("WindowOpen")));
        assert!(!editor.convert_wall(edge, walls::style("WindowOpen")));
        assert_eq!(editor.undo.len(), 2);
        let snapshot = editor.undo.pop().unwrap();
        editor.restore(snapshot);
        assert_eq!(editor.walls.get(&edge), Some(&walls::style("Door")));
        assert!(editor.convert_wall(edge, WallStyle::PLAIN));
        assert!(editor.walls.is_empty());
        let snapshot = editor.undo.pop().unwrap();
        editor.restore(snapshot);
        assert_eq!(editor.walls.get(&edge), Some(&walls::style("Door")));
    }

    #[test]
    fn inspector_opens_for_selection_and_shows_current_wall_type() {
        let cell = Cell([0, 0, 0]);
        let edge = Edge::side(cell, 0);
        let mut app = App::new();
        app.insert_resource(Editor {
            layers: Default::default(),
            editing: None,
            height: 0,
            spawn: None,
            rooms: BTreeSet::from([cell]),
            regions: vec![],
            walls: WallOverrides::from([(edge, walls::style("Door"))]),
            stairs: BTreeSet::new(),
            floors: crate::floors::Overrides::new(),
            props: vec![],
            undo: vec![],
            status: String::new(),
        });
        app.init_resource::<RoomTool>();
        app.add_systems(Update, update_inspector);
        let panel = app.world_mut().spawn((InspectorPart, Node::default())).id();
        let row = app
            .world_mut()
            .spawn((VariantRow(1), Text::new(""), TextColor::default()))
            .id();
        app.world_mut().spawn((VariantPager, Text::new("")));
        app.update();
        assert_eq!(
            app.world().get::<Node>(panel).unwrap().display,
            Display::None
        );
        app.world_mut().resource_mut::<RoomTool>().selected_wall = Some(edge);
        app.update();
        assert_eq!(
            app.world().get::<Node>(panel).unwrap().display,
            Display::Flex
        );
        assert_eq!(app.world().get::<Text>(row).unwrap().0, "> Door");
        app.world_mut().resource_mut::<RoomTool>().selected_wall = None;
        app.update();
        assert_eq!(
            app.world().get::<Node>(panel).unwrap().display,
            Display::None
        );
    }

    #[test]
    fn undo_restores_rooms_wall_types_and_stairs() {
        let base = Cell([0, 0, 0]);
        let mut editor = Editor {
            layers: Default::default(),
            editing: None,
            height: 0,
            spawn: None,
            rooms: BTreeSet::from([base]),
            regions: vec![],
            walls: WallOverrides::new(),
            stairs: BTreeSet::new(),
            floors: crate::floors::Overrides::new(),
            props: vec![],
            undo: vec![],
            status: String::new(),
        };
        let before = editor.snapshot();
        editor.remember();
        rooms::add_stair(
            &mut editor.rooms,
            &mut editor.stairs,
            Stair::new(base, 0),
            &mut editor.regions,
        )
        .unwrap();
        editor
            .walls
            .insert(Edge::side(base, 1), walls::style("Door"));
        let snapshot = editor.undo.pop().unwrap();
        editor.restore(snapshot);
        assert_eq!(editor.snapshot(), before);
    }
}
