use crate::{
    Editor, EditorHelp, RoomTool, View, label,
    physics::{Character, CollisionWorld, EYE_HEIGHT},
    rooms::Edge,
    walls,
};
use bevy::{
    input::mouse::AccumulatedMouseMotion,
    prelude::*,
    window::{CursorGrabMode, CursorOptions},
};
use std::collections::BTreeSet;

pub struct PlaytestPlugin;
impl Plugin for PlaytestPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Playtest>()
            .init_non_send::<PhysicsEngine>()
            .insert_resource(Time::<Fixed>::from_hz(60.))
            .add_systems(Startup, setup_ui)
            .add_systems(
                Update,
                (control_mode, look, camera_follow, door_visuals, update_help)
                    .chain()
                    .before(crate::navigate),
            )
            .add_systems(FixedUpdate, step_player);
    }
}

#[derive(Resource)]
pub struct Playtest {
    pub active: bool,
    pub open_doors: BTreeSet<Edge>,
    pub character: Character,
    pub spawn_feet: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    jump: bool,
    just_entered: bool,
    pub notice: String,
}
impl Default for Playtest {
    fn default() -> Self {
        Self {
            active: false,
            open_doors: BTreeSet::new(),
            character: Character::at(Vec3::ZERO),
            spawn_feet: Vec3::ZERO,
            yaw: 0.,
            pitch: 0.,
            jump: false,
            just_entered: false,
            notice: String::new(),
        }
    }
}
#[derive(Default)]
pub(crate) struct PhysicsEngine {
    scene: Option<CollisionWorld>,
}

/// Enter playtesting from the current spawn point. Shared by the F5 key, the
/// Playtest button and the remote `play.start` method.
pub fn start(
    editor: &Editor,
    view: &View,
    tool: &mut RoomTool,
    play: &mut Playtest,
    engine: &mut PhysicsEngine,
    cursor: &mut CursorOptions,
) -> Result<(), String> {
    let Some(spawn) = editor.spawn else {
        play.notice = "Select a floor tile and choose Set spawn point before playtesting.".into();
        return Err(play.notice.clone());
    };
    if !editor.valid_spawn(spawn) {
        play.notice = "The spawn tile is no longer a walkable floor.".into();
        return Err(play.notice.clone());
    }
    match CollisionWorld::from_level(&editor.snapshot(), &BTreeSet::new()).and_then(|scene| {
        let feet = scene.spawn_position(spawn)?;
        Ok((scene, feet))
    }) {
        Ok((scene, feet)) => {
            play.spawn_feet = feet;
            engine.scene = Some(scene);
            play.active = true;
            play.open_doors.clear();
            play.character = Character::at(play.spawn_feet);
            play.yaw = view.yaw;
            play.pitch = 0.;
            play.jump = false;
            play.just_entered = true;
            play.notice.clear();
            tool.selected_floor = None;
            tool.cancel_props();
            tool.props_open = false;
            tool.selected_wall = None;
            tool.drag = None;
            cursor.grab_mode = CursorGrabMode::Locked;
            cursor.visible = false;
            Ok(())
        }
        Err(error) => {
            play.notice = format!("Playtest could not start: {error}");
            Err(play.notice.clone())
        }
    }
}

/// Return to the editor, releasing the cursor.
pub fn stop(play: &mut Playtest, engine: &mut PhysicsEngine, cursor: &mut CursorOptions) {
    play.active = false;
    play.open_doors.clear();
    play.jump = false;
    engine.scene = None;
    cursor.grab_mode = CursorGrabMode::None;
    cursor.visible = true;
}

/// Put the character back on the spawn tile.
pub fn respawn(play: &mut Playtest) {
    play.character = Character::at(play.spawn_feet);
    play.jump = false;
}

/// Queue a jump for the next physics step.
pub fn jump(play: &mut Playtest) {
    play.jump = true;
}

/// Farthest distance at which the character can toggle a door it looks at.
const DOOR_REACH: f32 = 3.0;

/// Open or close the door the character is looking at. Returns the toggled edge.
pub fn toggle_door(
    editor: &Editor,
    play: &mut Playtest,
    engine: &mut PhysicsEngine,
) -> Option<Edge> {
    let origin = play.character.feet + Vec3::Y * EYE_HEIGHT;
    let forward = Quat::from_euler(EulerRot::YXZ, play.yaw, play.pitch, 0.) * -Vec3::Z;
    let edge = editor
        .walls
        .iter()
        .filter(|(_, style)| style.is_door())
        .filter_map(|(edge, _)| {
            walls::edge_distance(origin, forward, *edge)
                .filter(|d| *d < DOOR_REACH)
                .map(|d| (*edge, d))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(edge, _)| edge)?;
    let mut open = play.open_doors.clone();
    if !open.remove(&edge) {
        open.insert(edge);
    }
    // Do not close a leaf on the player standing in the doorway.
    let center = edge.center();
    if !open.contains(&edge)
        && (play.character.feet - center).with_y(0.).length() < crate::pack::get().doors.clearance
    {
        return None;
    }
    let scene = CollisionWorld::from_level(&editor.snapshot(), &open).ok()?;
    engine.scene = Some(scene);
    play.open_doors = open;
    Some(edge)
}
#[derive(Component)]
pub(crate) struct PlayButton;
#[derive(Component)]
struct Crosshair;
#[derive(Component)]
pub struct DoorRoot(pub Edge);
#[derive(Component)]
struct DoorLeaf {
    closed: Transform,
}

fn setup_ui(mut commands: Commands) {
    commands.spawn((
        PlayButton,
        label("Playtest [F5]", 17.),
        Node {
            position_type: PositionType::Absolute,
            right: px(18.),
            bottom: px(20.),
            ..default()
        },
        GlobalZIndex(10),
    ));
    commands.spawn((
        Crosshair,
        label("+", 23.),
        Node {
            position_type: PositionType::Absolute,
            left: percent(50),
            top: percent(50),
            display: Display::None,
            ..default()
        },
    ));
}

#[allow(clippy::too_many_arguments)]
fn control_mode(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut window: Single<(&Window, &mut CursorOptions)>,
    editor: Res<Editor>,
    view: Res<View>,
    mut tool: ResMut<RoomTool>,
    mut play: ResMut<Playtest>,
    mut engine: NonSendMut<PhysicsEngine>,
) {
    let (window, cursor) = &mut *window;
    if !play.active && keys.pressed(KeyCode::Tab) {
        return;
    }
    let clicked_button = !play.active
        && mouse.just_pressed(MouseButton::Left)
        && window
            .cursor_position()
            .is_some_and(|p| p.x >= window.width() - 200. && p.y >= window.height() - 52.);
    if play.active && (keys.just_pressed(KeyCode::Escape) || keys.just_pressed(KeyCode::F5)) {
        stop(&mut play, &mut engine, cursor);
        return;
    }
    if !play.active && (keys.just_pressed(KeyCode::F5) || clicked_button) {
        let _ = start(&editor, &view, &mut tool, &mut play, &mut engine, cursor);
    }
    if !play.active {
        return;
    }
    // The cursor is only captured while this window has focus, so a remote-driven
    // playtest keeps running while the user works in another window.
    let wanted = if window.focused {
        CursorGrabMode::Locked
    } else {
        CursorGrabMode::None
    };
    if cursor.grab_mode != wanted {
        cursor.grab_mode = wanted;
        cursor.visible = !window.focused;
        play.just_entered = true;
    }
    if keys.just_pressed(KeyCode::KeyR) && editor.spawn.is_some() {
        respawn(&mut play);
    }
    if keys.just_pressed(KeyCode::KeyE) {
        toggle_door(&editor, &mut play, &mut engine);
    }
}

fn look(
    keys: Res<ButtonInput<KeyCode>>,
    motion: Res<AccumulatedMouseMotion>,
    mut play: ResMut<Playtest>,
) {
    if !play.active {
        return;
    }
    if play.just_entered {
        play.just_entered = false;
        return;
    }
    play.yaw -= motion.delta.x * 0.0025;
    play.pitch = (play.pitch - motion.delta.y * 0.0025).clamp(-1.5, 1.5);
    if keys.just_pressed(KeyCode::Space) {
        play.jump = true;
    }
}

fn step_player(
    time: Res<Time<Fixed>>,
    keys: Res<ButtonInput<KeyCode>>,
    editor: Res<Editor>,
    mut play: ResMut<Playtest>,
    engine: NonSend<PhysicsEngine>,
) {
    if !play.active {
        return;
    }
    let Some(scene) = &engine.scene else {
        return;
    };
    let mut input = Vec3::ZERO;
    if keys.pressed(KeyCode::KeyW) {
        input.z -= 1.;
    }
    if keys.pressed(KeyCode::KeyS) {
        input.z += 1.;
    }
    if keys.pressed(KeyCode::KeyA) {
        input.x -= 1.;
    }
    if keys.pressed(KeyCode::KeyD) {
        input.x += 1.;
    }
    let speed = if keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight) {
        7.
    } else {
        4.5
    };
    let wish = Quat::from_rotation_y(play.yaw) * input.normalize_or_zero() * speed;
    let jump = play.jump;
    play.jump = false;
    play.character.step(scene, wish, jump, time.delta_secs());
    if let Some(spawn) = editor.spawn
        && (play.character.feet.y < spawn.center().y - 30. || !play.character.feet.is_finite())
    {
        play.character = Character::at(play.spawn_feet);
    }
}

fn camera_follow(
    play: Res<Playtest>,
    mut camera: Single<&mut Transform, With<crate::EditorCamera>>,
) {
    if play.active {
        **camera = Transform::from_translation(play.character.feet + Vec3::Y * EYE_HEIGHT)
            .with_rotation(Quat::from_euler(EulerRot::YXZ, play.yaw, play.pitch, 0.));
    }
}

fn door_visuals(
    mut commands: Commands,
    play: Res<Playtest>,
    mut leaves: Query<(Entity, &Name, &ChildOf, &mut Transform, Option<&DoorLeaf>)>,
    parents: Query<&ChildOf>,
    roots: Query<&DoorRoot>,
) {
    for (entity, name, parent, mut transform, saved) in &mut leaves {
        if !crate::pack::get().is_door_leaf(name.as_str()) {
            continue;
        }
        let mut ancestor = parent.parent();
        let mut edge = None;
        for _ in 0..32 {
            if let Ok(root) = roots.get(ancestor) {
                edge = Some(root.0);
                break;
            }
            let Ok(parent) = parents.get(ancestor) else {
                break;
            };
            ancestor = parent.parent();
        }
        let Some(edge) = edge else {
            continue;
        };
        let closed = saved.map(|s| s.closed).unwrap_or(*transform);
        if saved.is_none() {
            commands.entity(entity).insert(DoorLeaf { closed });
        }
        *transform = closed;
        if play.active && play.open_doors.contains(&edge) {
            transform.rotation =
                closed.rotation * Quat::from_rotation_y(crate::pack::get().door_open_angle());
        }
    }
}

fn update_help(
    play: Res<Playtest>,
    mut help: Single<&mut Text, (With<EditorHelp>, Without<PlayButton>)>,
    mut button: Single<&mut Text, With<PlayButton>>,
    mut crosshair: Single<&mut Node, With<Crosshair>>,
) {
    if play.active {
        help.0="WASD move / Mouse look / Space jump / Shift sprint\nE open / close door / R respawn / Esc return to editor".into();
        button.0 = "Return to editor [Esc]".into();
        crosshair.display = Display::Flex;
    } else {
        help.0="Drag to select floor / Click wall / Right-click deselect\n1-9 switch floor / T stair type / X cut corner\nH show all floors\nWASD pan / Q E orbit / wheel zoom / Ctrl+Z undo\nF free camera: WASD fly / Q E down up / arrows or right-drag look".into();
        if !play.notice.is_empty() {
            help.0.push('\n');
            help.0.push_str(&play.notice);
        }
        button.0 = "Playtest [F5]".into();
        crosshair.display = Display::None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FloorAction, FloorSelection, rooms::Cell};
    #[test]
    fn editor_and_playtest_systems_start_and_switch_together() {
        let mut editor = Editor {
            spawn: None,
            height: 0,
            undo: vec![],
            rooms: BTreeSet::new(),
            regions: vec![],
            walls: default(),
            stairs: default(),
            floors: default(),
            props: vec![],
            status: String::new(),
        };
        let cell = Cell([0, 0, 0]);
        let selection = FloorSelection {
            start: cell,
            end: cell,
        };
        editor.apply_floor_action(selection, FloorAction::Create);
        editor.apply_floor_action(selection, FloorAction::Spawn);
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::asset::AssetPlugin::default()));
        app.add_message::<bevy::input::mouse::MouseWheel>();
        app.insert_resource(editor)
            .init_resource::<View>()
            .init_resource::<RoomTool>()
            .init_resource::<crate::Dirty>();
        app.init_asset::<WorldAsset>();
        app.init_resource::<Assets<Image>>();
        app.init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<StandardMaterial>>();
        app.init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<AccumulatedMouseMotion>();
        app.add_plugins(PlaytestPlugin);
        app.world_mut()
            .spawn((Window::default(), CursorOptions::default()));
        app.add_systems(
            Startup,
            (
                crate::setup,
                crate::setup_wall_highlight,
                crate::setup_floor_highlight,
                crate::floor_picker::setup.after(crate::setup),
                crate::prop_picker::setup,
            ),
        );
        app.add_systems(
            Update,
            (
                crate::navigate,
                crate::edit,
                crate::rebuild,
                crate::floor_visibility,
                crate::update_wall_highlight,
                crate::update_floor_highlight,
                crate::update_inspector,
                crate::update_floor_inspector,
                crate::floor_picker::update,
                crate::prop_picker::update,
                crate::prop_picker::model_layers,
                crate::props::preview,
            )
                .chain(),
        );
        app.update();
        let mut floor_panels = app
            .world_mut()
            .query_filtered::<Entity, With<crate::FloorPanelBackground>>();
        let floor_panel = floor_panels.single(app.world()).unwrap();
        let mut floor_labels=app.world_mut().query_filtered::<&ChildOf,Or<(With<crate::FloorSummary>,With<crate::floor_picker::Picker>)>>();
        assert_eq!(
            floor_labels.iter(app.world()).count(),
            crate::floors::styles().len() + 2
        );
        assert!(
            floor_labels
                .iter(app.world())
                .all(|p| p.parent() == floor_panel)
        );
        let before_props = app.world().resource::<Editor>().snapshot();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Tab);
        app.update();
        assert!(app.world().resource::<RoomTool>().props_open);
        assert!(app.world().resource::<RoomTool>().selected_floor.is_none());
        let mut panel = app
            .world_mut()
            .query_filtered::<&Node, With<crate::prop_picker::Panel>>();
        assert_eq!(panel.single(app.world()).unwrap().display, Display::Flex);
        assert_eq!(app.world().resource::<Editor>().snapshot(), before_props);
        let mut thumbnail_cameras = app
            .world_mut()
            .query_filtered::<&Camera, With<crate::prop_picker::ThumbnailCamera>>();
        assert_eq!(
            thumbnail_cameras.iter(app.world()).count(),
            (0..crate::props::types().len())
                .filter(|k| crate::pack::get().prop_bounds(*k).is_some())
                .count()
        );
        // Only visible gallery cards render thumbnails.
        let size = Vec2::new(1280., 720.);
        let first_page = crate::prop_picker::visible_capacity(size);
        assert_eq!(
            thumbnail_cameras
                .iter(app.world())
                .filter(|c| c.is_active)
                .count(),
            first_page.min(crate::props::types().len())
        );
        let point = crate::prop_picker::card_rect(2, size).center();
        crate::prop_picker::choose(
            &mut app.world_mut().resource_mut::<RoomTool>(),
            point,
            Vec2::new(1280., 720.),
        );
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        app.update();
        assert!(!app.world().resource::<RoomTool>().props_open);
        assert_eq!(panel.single(app.world()).unwrap().display, Display::None);
        assert_eq!(app.world().resource::<RoomTool>().placing_prop, Some(2));
        assert!(thumbnail_cameras.iter(app.world()).all(|c| !c.is_active));
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::F5);
        app.update();
        assert!(app.world().resource::<Playtest>().active);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .clear();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Escape);
        app.update();
        assert!(!app.world().resource::<Playtest>().active);
    }

    #[test]
    fn opening_door_rotates_only_its_leaf_and_exit_restores_it() {
        let edge = Edge::side(Cell([0, 0, 0]), 0);
        let mut app = App::new();
        app.insert_resource(Playtest {
            active: true,
            open_doors: BTreeSet::from([edge]),
            ..default()
        });
        app.add_systems(Update, door_visuals);
        let root = app.world_mut().spawn(DoorRoot(edge)).id();
        let closed = Transform::from_xyz(-0.82, 0., 0.);
        let leaf = app
            .world_mut()
            .spawn((
                Name::new(format!(
                    "wall_doorway{}",
                    crate::pack::get().doors.leaf_suffix
                )),
                closed,
                ChildOf(root),
            ))
            .id();
        app.update();
        let transform = app.world().get::<Transform>(leaf).unwrap();
        assert_eq!(transform.translation, closed.translation);
        assert!(
            transform
                .rotation
                .angle_between(Quat::from_rotation_y(-std::f32::consts::FRAC_PI_2))
                < 0.001
        );
        app.world_mut().resource_mut::<Playtest>().active = false;
        app.update();
        assert_eq!(*app.world().get::<Transform>(leaf).unwrap(), closed);
    }

    #[test]
    fn playtest_entry_and_exit_lock_cursor_and_preserve_editor() {
        let mut editor = Editor {
            spawn: None,
            height: 0,
            undo: vec![],
            rooms: BTreeSet::new(),
            regions: vec![],
            walls: default(),
            stairs: default(),
            floors: default(),
            props: vec![],
            status: String::new(),
        };
        let cell = Cell([0, 0, 0]);
        let selection = FloorSelection {
            start: cell,
            end: cell,
        };
        editor.apply_floor_action(selection, FloorAction::Create);
        editor.apply_floor_action(selection, FloorAction::Spawn);
        let snapshot = editor.snapshot();
        let mut app = App::new();
        app.insert_resource(editor);
        app.init_resource::<View>();
        app.init_resource::<RoomTool>();
        app.init_resource::<Playtest>();
        app.init_non_send::<PhysicsEngine>();
        app.init_resource::<ButtonInput<KeyCode>>();
        app.init_resource::<ButtonInput<MouseButton>>();
        let window = app
            .world_mut()
            .spawn((Window::default(), CursorOptions::default()))
            .id();
        app.add_systems(Update, control_mode);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::F5);
        app.update();
        assert!(app.world().resource::<Playtest>().active);
        assert_eq!(
            app.world().get::<CursorOptions>(window).unwrap().grab_mode,
            CursorGrabMode::Locked
        );
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .clear();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Escape);
        app.update();
        assert!(!app.world().resource::<Playtest>().active);
        assert!(app.world().get::<CursorOptions>(window).unwrap().visible);
        assert_eq!(app.world().resource::<Editor>().snapshot(), snapshot);
    }
}
