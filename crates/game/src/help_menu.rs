//! F1 reference menu shared by the editor and playtest.
use crate::{Overlays, RoomTool, playtest::Playtest, ui_label};
use bevy::{
    feathers::{controls::FeathersButton, theme::ThemedText},
    input::{
        InputSystems,
        mouse::{MouseScrollUnit, MouseWheel},
    },
    prelude::*,
    ui_widgets::Activate,
    window::{CursorGrabMode, CursorOptions},
};

pub struct HelpPlugin;
impl Plugin for HelpPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<HelpMenu>()
            .add_systems(Startup, setup)
            .add_systems(PreUpdate, control.after(InputSystems))
            .add_systems(Update, update);
    }
}

#[derive(Resource, Default)]
pub(crate) struct HelpMenu {
    open: bool,
    // Also block the closing click, so it cannot edit the scene underneath.
    block_input: bool,
}
pub(crate) fn allows_input(help: Option<Res<HelpMenu>>) -> bool {
    help.is_none_or(|help| !help.block_input)
}
#[derive(Component, Clone, Default)]
struct Backdrop;
#[derive(Component, Clone, Default)]
struct Dialog;
#[derive(Component, Clone, Default)]
struct Body;
#[derive(Component, Clone, Default)]
struct Section;
#[derive(Component, Clone, Default)]
struct Notice;

fn dialog_rect(size: Vec2) -> Rect {
    let extent = (size - Vec2::splat(40.))
        .max(Vec2::splat(1.))
        .min(Vec2::new(960., 660.));
    Rect::from_center_size(size * 0.5, extent)
}

#[allow(clippy::too_many_arguments)]
fn control(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    windows: Query<&Window>,
    mut cursors: Query<&mut CursorOptions>,
    mut help: ResMut<HelpMenu>,
    overlays: Option<Res<Overlays>>,
    mut tool: Option<ResMut<RoomTool>>,
) {
    let was_open = help.open;
    let visible = overlays.is_none_or(|o| o.0);
    if !visible {
        help.open = false;
    }
    if let Ok(window) = windows.single() {
        if visible && keys.just_pressed(KeyCode::F1) {
            help.open = !help.open;
        }
        if help.open && keys.just_pressed(KeyCode::Escape) {
            help.open = false;
        }
        if visible
            && window.focused
            && mouse.just_pressed(MouseButton::Left)
            && let Some(point) = window.cursor_position()
        {
            let size = Vec2::new(window.width(), window.height());
            let rect = dialog_rect(size);
            if was_open {
                if !rect.contains(point) {
                    help.open = false;
                }
            } else if point.x < 160. && point.y >= size.y - 52. {
                help.open = true;
            }
        }
    }
    help.block_input = was_open || help.open;
    if help.open {
        for mut cursor in &mut cursors {
            cursor.grab_mode = CursorGrabMode::None;
            cursor.visible = true;
        }
        if let Some(tool) = tool.as_mut() {
            tool.props_open = false;
            tool.prop_preview = None;
            tool.prop_control_drag = None;
            tool.drag = None;
        }
    }
}

fn setup(mut commands: Commands) {
    let backdrop = commands
        .spawn_scene(bsn! {
            Backdrop
            GlobalZIndex(200)
            Node {
                position_type: PositionType::Absolute,
                width: percent(100.),
                height: percent(100.),
                display: Display::None,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
            }
            BackgroundColor(Color::srgba(0.015, 0.02, 0.035, 0.88))
        })
        .id();
    let dialog = commands
        .spawn_scene(bsn! {
            ChildOf(backdrop)
            Dialog
            Node {
                width: px(960.),
                height: px(660.),
                flex_direction: FlexDirection::Column,
                border: UiRect::all(px(1.)),
                border_radius: BorderRadius::all(px(12.)),
                overflow: Overflow::clip(),
            }
            BorderColor::all(Color::srgb(0.23, 0.31, 0.43))
            BackgroundColor(Color::srgb(0.045, 0.06, 0.085))
        })
        .id();
    let header = commands
        .spawn_scene(bsn! {
            ChildOf(dialog)
            Node {
                padding: UiRect::axes(px(24.), px(20.)),
                flex_shrink: 0.,
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
            }
            Children [ @ui_label("HELP", 23.) ]
        })
        .id();
    // Feathers resolves its embedded font asynchronously.
    commands.queue_spawn_scene(bsn! {
        ChildOf(header)
        @FeathersButton {
            @caption: bsn! { Text("Close [F1 / Esc]") ThemedText }
        }
        on(close_help)
    });
    let body = commands
        .spawn_scene(bsn! {
            ChildOf(dialog)
            Body
            ScrollPosition::default()
            Node {
                flex_grow: 1.,
                min_height: px(0.),
                padding: UiRect::axes(px(24.), px(4.)),
                flex_wrap: FlexWrap::Wrap,
                align_content: AlignContent::Start,
                column_gap: px(20.),
                row_gap: px(16.),
                overflow: Overflow::scroll_y(),
            }
        })
        .id();
    for (title, rows) in [
        (
            "EDITING",
            vec![
                ("Drag", "Select floor cells"),
                ("Click wall", "Select a wall"),
                ("RMB / Esc", "Deselect / cancel"),
                ("1-9 / H", "Switch floor / show all"),
                ("C / Delete", "Create / remove selection"),
                ("T / X", "Stair type / cut corner"),
                ("I / V", "Ceiling type / show ceilings"),
                ("Ctrl/Cmd+Z", "Undo"),
            ],
        ),
        (
            "PROPS",
            vec![
                ("Hold Tab", "Browse props; scroll to see more"),
                ("Click", "Place the selected prop"),
                ("R / Shift+R", "Rotate right / left by 5 deg"),
                ("Select prop", "Adjust rotation and scale"),
                ("Sliders / +/-", "Free adjustment / fine steps"),
                ("Move", "Reposition selected prop"),
                ("Backspace", "Remove selected prop"),
            ],
        ),
        (
            "PREFABS",
            vec![
                ("P", "Make a prefab from the selected rooms"),
                ("Click prefab", "Place copies; R turns, Esc stops"),
                ("Select copy", "Copy actions in the left panel"),
                ("Edit prefab", "Edits then change every copy"),
                ("Revert / Apply", "Drop local changes / share them"),
            ],
        ),
        (
            "CAMERA",
            vec![
                ("WASD", "Pan the view"),
                ("Q / E", "Orbit left / right"),
                ("Wheel", "Zoom"),
                ("Home", "Reset the camera"),
                ("F", "Toggle free camera"),
                ("Free camera", "WASD fly; Q/E down/up"),
                ("Arrows / RMB", "Look in free camera"),
            ],
        ),
        (
            "PLAYTEST",
            vec![
                ("F5", "Start / stop playtest"),
                ("WASD / Mouse", "Move / look"),
                ("Space", "Jump"),
                ("Shift", "Sprint"),
                ("E", "Open / close a door"),
                ("R", "Respawn"),
                ("Esc", "Return to the editor"),
            ],
        ),
    ] {
        let section = commands
            .spawn_scene(bsn! {
                ChildOf(body)
                Section
                Node {
                    width: percent(48.),
                    flex_shrink: 0.,
                    padding: UiRect::all(px(16.)),
                    flex_direction: FlexDirection::Column,
                    row_gap: px(8.),
                    border_radius: BorderRadius::all(px(8.)),
                }
                BackgroundColor(Color::srgb(0.065, 0.085, 0.12))
                Children [
                    Text(title)
                    TextFont { font_size: bevy::text::FontSize::Px(15.) }
                    TextColor(Color::srgb(0.45, 0.77, 1.))
                    Node { margin: UiRect::bottom(px(4.)) }
                ]
            })
            .id();
        for (key, action) in rows {
            commands.spawn_scene(bsn! {
                ChildOf(section)
                Node { column_gap: px(12.) }
                Children [
                    @ui_label(key, 12.)
                    Node { width: px(112.), flex_shrink: 0. }
                    --
                    @ui_label(action, 12.)
                    Node { flex_grow: 1., min_width: px(0.) }
                ]
            });
        }
    }
    commands.spawn_scene(bsn! {
        ChildOf(dialog)
        Notice
        @ui_label("F1 or Esc to close  /  Scroll for more", 12.)
        Node {
            padding: UiRect::axes(px(24.), px(16.)),
            flex_shrink: 0.,
        }
    });
}

fn close_help(_: On<Activate>, mut help: ResMut<HelpMenu>) {
    help.open = false;
    help.block_input = true;
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn update(
    help: Res<HelpMenu>,
    windows: Query<&Window>,
    play: Option<Res<Playtest>>,
    mut backdrop: Single<&mut Node, (With<Backdrop>, Without<Dialog>, Without<Section>)>,
    mut dialog: Single<&mut Node, (With<Dialog>, Without<Backdrop>, Without<Section>)>,
    mut sections: Query<&mut Node, (With<Section>, Without<Backdrop>, Without<Dialog>)>,
    mut body: Single<(&ComputedNode, &mut ScrollPosition), With<Body>>,
    mut notice: Single<&mut Text, With<Notice>>,
    mut wheel: MessageReader<MouseWheel>,
) {
    backdrop.display = if help.open {
        Display::Flex
    } else {
        Display::None
    };
    if let Ok(window) = windows.single() {
        let rect = dialog_rect(Vec2::new(window.width(), window.height()));
        dialog.width = px(rect.width());
        dialog.height = px(rect.height());
        for mut node in &mut sections {
            node.width = percent(if rect.width() < 720. { 100. } else { 48. });
        }
    }
    if !help.open {
        wheel.clear();
        return;
    }
    let scroll: f32 = wheel
        .read()
        .map(|event| {
            event.y
                * match event.unit {
                    MouseScrollUnit::Line => 40.,
                    MouseScrollUnit::Pixel => 1.,
                }
        })
        .sum();
    let (computed, position) = &mut *body;
    let maximum =
        ((computed.content_size.y - computed.size.y) * computed.inverse_scale_factor).max(0.);
    position.0.y = (position.0.y - scroll).clamp(0., maximum);
    notice.0 = play.filter(|p| !p.notice.is_empty()).map_or_else(
        || "F1 or Esc to close  /  Scroll for more".into(),
        |p| p.notice.clone(),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Resource, Default)]
    struct Edits(usize);
    fn edit_scene(mut edits: ResMut<Edits>) {
        edits.0 += 1;
    }

    #[test]
    fn close_button_blocks_input_until_the_next_control_update() {
        let mut app = App::new();
        app.insert_resource(HelpMenu {
            open: true,
            block_input: false,
        });
        let button = app.world_mut().spawn_empty().observe(close_help).id();
        app.world_mut().trigger(Activate { entity: button });
        let help = app.world().resource::<HelpMenu>();
        assert!(!help.open);
        assert!(help.block_input);
    }

    #[test]
    fn help_toggles_and_consumes_closing_input_without_editing_the_scene() {
        let mut app = App::new();
        app.init_resource::<HelpMenu>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<Edits>()
            .add_systems(Update, (control, edit_scene.run_if(allows_input)).chain());
        let window = app
            .world_mut()
            .spawn((Window::default(), CursorOptions::default()))
            .id();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::F1);
        app.update();
        assert!(app.world().resource::<HelpMenu>().open);
        assert_eq!(app.world().resource::<Edits>().0, 0);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Escape);
        app.update();
        assert!(!app.world().resource::<HelpMenu>().open);
        assert_eq!(app.world().resource::<Edits>().0, 0);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        app.update();
        assert_eq!(app.world().resource::<Edits>().0, 1);
        let height = app.world().get::<Window>(window).unwrap().height();
        app.world_mut()
            .get_mut::<Window>(window)
            .unwrap()
            .set_cursor_position(Some(Vec2::new(50., height - 25.)));
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Left);
        app.update();
        assert!(app.world().resource::<HelpMenu>().open);
        assert_eq!(app.world().resource::<Edits>().0, 1);
        // A click outside the dialog closes it without reaching the editor.
        app.world_mut()
            .get_mut::<Window>(window)
            .unwrap()
            .set_cursor_position(Some(Vec2::ZERO));
        app.update();
        assert!(!app.world().resource::<HelpMenu>().open);
        assert_eq!(app.world().resource::<Edits>().0, 1);
    }
}
