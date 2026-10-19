//! Hold-Tab model gallery. Preview scenes render into images on an isolated layer.
use crate::*;
use bevy::{
    camera::{RenderTarget, ScalingMode, visibility::RenderLayers},
    render::render_resource::TextureFormat,
    window::{CursorIcon, SystemCursorIcon},
};
#[derive(Component)]
pub(crate) struct Panel;
#[derive(Component)]
pub(crate) struct Card(pub usize);
#[derive(Component)]
pub(crate) struct ThumbnailCamera(usize);
#[derive(Component)]
pub(crate) struct ScrollLabel;
#[derive(Component)]
pub(crate) struct ThumbnailImage(usize);
#[derive(Component)]
pub(crate) struct ThumbnailModel;
#[derive(Component)]
pub(crate) struct SelectedPanel;
#[derive(Component)]
pub(crate) struct SelectedName;
#[derive(Component)]
pub(crate) struct ControlLabel(bool);
#[derive(Component)]
pub(crate) struct ControlThumb(bool);
pub const SELECTED_HEIGHT: f32 = 292.;

const PADDING: f32 = 24.;
const GAP: f32 = 16.;
const TOP: f32 = 76.;

/// Columns and rows of cards on the gallery viewport for a window size.
fn grid(size: Vec2) -> (usize, usize) {
    let cols = (((size.x - 2. * PADDING + GAP) / (200. * 5. / 6.)) as usize).clamp(1, 6);
    let rows = (((size.y - TOP - PADDING + GAP) / (230. * 3. / 4.)) as usize).clamp(1, 4);
    (cols, rows)
}
/// Fully visible cards at the top of the gallery.
#[cfg(test)]
pub fn visible_capacity(size: Vec2) -> usize {
    let (cols, rows) = grid(size);
    cols * rows
}
pub fn max_scroll(size: Vec2) -> f32 {
    props::types().len().checked_sub(1).map_or(0., |last| {
        (card_rect(last, size).max.y - (size.y - PADDING)).max(0.)
    })
}
fn scroll_offset(tool: &RoomTool, size: Vec2) -> f32 {
    tool.gallery_scroll.clamp(0., max_scroll(size))
}
fn scrolled_rect(kind: usize, size: Vec2, scroll: f32) -> Rect {
    let rect = card_rect(kind, size);
    Rect::from_corners(rect.min - Vec2::Y * scroll, rect.max - Vec2::Y * scroll)
}
fn in_view(kind: usize, size: Vec2, scroll: f32) -> bool {
    let rect = scrolled_rect(kind, size, scroll);
    rect.max.y > TOP && rect.min.y < size.y - PADDING
}
/// Same rectangles drive drawing and hit testing, including resizing and narrow
/// windows. `slot` is a card's position in the full gallery.
pub fn card_rect(slot: usize, size: Vec2) -> Rect {
    let (cols, rows) = grid(size);
    let width = ((size.x - 2. * PADDING - GAP * (cols - 1) as f32) / cols as f32).max(1.);
    let height = ((size.y - TOP - PADDING - GAP * (rows - 1) as f32) / rows as f32).max(1.);
    let min = Vec2::new(
        PADDING + (slot % cols) as f32 * (width + GAP),
        TOP + (slot / cols) as f32 * (height + GAP),
    );
    Rect::from_corners(min, min + Vec2::new(width, height))
}
/// The card slot under `cursor`, if any.
fn slot_at(cursor: Vec2, size: Vec2, scroll: f32) -> Option<usize> {
    if cursor.y < TOP || cursor.y >= size.y - PADDING {
        return None;
    }
    (0..props::types().len()).find(|kind| scrolled_rect(*kind, size, scroll).contains(cursor))
}
pub fn choose(tool: &mut RoomTool, cursor: Vec2, size: Vec2) {
    if let Some(kind) = slot_at(cursor, size, scroll_offset(tool, size)) {
        tool.cancel_props();
        tool.placing_prop = Some(kind);
        tool.prop_rotation = 0.;
        tool.prop_scale = 1.;
        tool.selected_floor = None;
        tool.selected_wall = None;
        tool.drag = None;
    }
}
pub fn selected_click(editor: &mut Editor, tool: &mut RoomTool, cursor: Vec2, width: f32) -> bool {
    let Some(i) = tool.selected_prop else {
        return false;
    };
    if (56. ..88.).contains(&cursor.y) {
        if let Some(mut prop) = editor.props.get(i).cloned() {
            if cursor.x < width - INSPECTOR_WIDTH / 2. {
                tool.placing_prop = Some(prop.kind);
                tool.prop_rotation = prop.rotation;
                tool.prop_scale = prop.scale;
                tool.moving_prop = Some(i);
            } else {
                prop.rotation = (prop.rotation
                    + if prop.mount().is_some() { 1. } else { 5. / 90. })
                .rem_euclid(4.);
                return editor.place_prop(prop, Some(i));
            }
        }
    } else if (96. ..128.).contains(&cursor.y) {
        tool.cancel_props();
        return editor.remove_prop(i);
    }
    if let Some(mut prop) = editor.props.get(i).cloned() {
        let x = cursor.x - (width - INSPECTOR_WIDTH);
        if (140. ..184.).contains(&cursor.y) {
            prop.rotation = if x < 48. {
                (prop.rotation - 5. / 90.).rem_euclid(4.)
            } else if x > INSPECTOR_WIDTH - 48. {
                (prop.rotation + 5. / 90.).rem_euclid(4.)
            } else {
                (((x - 48.) / (INSPECTOR_WIDTH - 96.)).clamp(0., 1.) * 4.).rem_euclid(4.)
            };
            let changed = editor.place_prop_with_undo(prop, Some(i), !tool.prop_control_recorded);
            tool.prop_control_recorded |= changed && tool.prop_control_drag.is_some();
            return changed;
        }
        if (188. ..240.).contains(&cursor.y) {
            prop.scale = if x < 48. {
                (prop.scale - 0.1).max(0.01)
            } else if x > INSPECTOR_WIDTH - 48. {
                prop.scale + 0.1
            } else {
                0.1 + ((x - 48.) / (INSPECTOR_WIDTH - 96.)).clamp(0., 1.) * 2.9
            };
            let changed = editor.place_prop_with_undo(prop, Some(i), !tool.prop_control_recorded);
            tool.prop_control_recorded |= changed && tool.prop_control_drag.is_some();
            return changed;
        }
    }
    false
}
pub fn setup(mut commands: Commands, server: Res<AssetServer>, mut images: ResMut<Assets<Image>>) {
    let panel = commands
        .spawn((
            Panel,
            GlobalZIndex(100),
            Node {
                position_type: PositionType::Absolute,
                left: px(0.),
                top: px(0.),
                width: percent(100.),
                height: percent(100.),
                display: Display::None,
                ..default()
            },
            BackgroundColor(Color::srgb(0.035, 0.045, 0.065)),
        ))
        .id();
    commands.spawn((
        ChildOf(panel),
        label("PROPS", 24.),
        Node {
            position_type: PositionType::Absolute,
            left: px(24.),
            top: px(24.),
            ..default()
        },
    ));
    commands.spawn((
        ChildOf(panel),
        ScrollLabel,
        label("", 16.),
        Node {
            position_type: PositionType::Absolute,
            right: px(24.),
            top: px(30.),
            ..default()
        },
    ));
    let viewport = commands
        .spawn((
            ChildOf(panel),
            Node {
                position_type: PositionType::Absolute,
                top: px(TOP),
                bottom: px(PADDING),
                width: percent(100.),
                overflow: Overflow::clip(),
                ..default()
            },
        ))
        .id();
    for (kind, def) in props::types().iter().enumerate() {
        let anchor = Vec3::new(10000. + kind as f32 * 40., 10000., 0.);
        let prop = props::Prop {
            scale: 1.,
            kind,
            position: anchor.to_array(),
            rotation: 0.,
        };
        // A prop whose model cannot be read still gets its card, marked missing,
        // without a thumbnail.
        let image = if let (Some(placement), Some((min, max))) = (prop.placement(), prop.bounds()) {
            let image = images.add(Image::new_target_texture(
                384,
                384,
                TextureFormat::Bgra8UnormSrgb,
                None,
            ));
            let center = (min + max) * 0.5;
            let diagonal = (max - min).length();
            let model = commands
                .spawn((
                    ThumbnailModel,
                    WorldAssetRoot(server.load(crate::pack::get().scene_path(&placement.asset))),
                    Transform::from_translation(Vec3::from_array(placement.position)),
                    RenderLayers::layer(1),
                ))
                .id();
            if !def.poses.is_empty() {
                commands.entity(model).insert(crate::PosedProp(kind));
            }
            commands.spawn((
                ThumbnailCamera(kind),
                Camera3d::default(),
                crate::lighting::thumbnail_components(&crate::pack::get().lighting),
                Camera {
                    order: -1,
                    is_active: false,
                    clear_color: Color::srgb(0.065, 0.08, 0.115).into(),
                    ..default()
                },
                RenderTarget::Image(image.clone().into()),
                Projection::Orthographic(OrthographicProjection {
                    scaling_mode: ScalingMode::FixedVertical {
                        viewport_height: diagonal * 1.2,
                    },
                    near: 0.1,
                    far: 30.,
                    ..OrthographicProjection::default_3d()
                }),
                Transform::from_translation(center + Vec3::new(1.2, 0.9, 1.7).normalize() * 10.)
                    .looking_at(center, Vec3::Y),
                RenderLayers::layer(1),
            ));
            commands.spawn((
                PointLight {
                    intensity: 1_500_000.
                        * crate::lighting::thumbnail_light_scale(&crate::pack::get().lighting),
                    shadow_maps_enabled: false,
                    ..default()
                },
                Transform::from_translation(center + Vec3::new(3., 5., 4.)),
                RenderLayers::layer(1),
            ));
            Some(image)
        } else {
            None
        };
        let name = if image.is_some() {
            def.label.clone()
        } else {
            format!("{} (missing)", def.label)
        };
        let card = commands
            .spawn((
                ChildOf(viewport),
                Card(kind),
                Node {
                    position_type: PositionType::Absolute,
                    border: UiRect::all(px(2.)),
                    ..default()
                },
                BorderColor::all(Color::srgb(0.18, 0.23, 0.3)),
                BackgroundColor(Color::srgb(0.065, 0.08, 0.115)),
            ))
            .id();
        if let Some(image) = image {
            commands.spawn((
                ChildOf(card),
                ThumbnailImage(kind),
                ImageNode::new(image),
                Node {
                    position_type: PositionType::Absolute,
                    width: px(1.),
                    height: px(1.),
                    ..default()
                },
            ));
        }
        commands.spawn((
            ChildOf(card),
            label(&name, 17.),
            Node {
                position_type: PositionType::Absolute,
                left: px(12.),
                bottom: px(12.),
                ..default()
            },
        ));
    }
    let selected = commands
        .spawn((
            SelectedPanel,
            GlobalZIndex(20),
            Node {
                position_type: PositionType::Absolute,
                right: px(0.),
                top: px(0.),
                width: px(INSPECTOR_WIDTH),
                height: px(SELECTED_HEIGHT),
                display: Display::None,
                ..default()
            },
            BackgroundColor(Color::srgb(0.065, 0.08, 0.115)),
        ))
        .id();
    for (text, y, marker) in [
        ("", 18., true),
        ("Move           Rotate [R]", 60., false),
        ("Drag sliders; +/- to adjust", 260., false),
        ("Remove prop [Backspace]", 100., false),
    ] {
        let mut row = commands.spawn((
            ChildOf(selected),
            label(text, 15.),
            Node {
                position_type: PositionType::Absolute,
                left: px(18.),
                top: px(y),
                ..default()
            },
        ));
        if marker {
            row.insert(SelectedName);
        }
    }
    for (rotation, y) in [(true, 148.), (false, 196.)] {
        for (text, x) in [("-", 18.), ("+", INSPECTOR_WIDTH - 30.)] {
            commands.spawn((
                ChildOf(selected),
                label(text, 18.),
                Node {
                    position_type: PositionType::Absolute,
                    left: px(x),
                    top: px(y),
                    ..default()
                },
            ));
        }
        commands.spawn((
            ChildOf(selected),
            ControlLabel(rotation),
            label("", 15.),
            Node {
                position_type: PositionType::Absolute,
                left: px(58.),
                top: px(y),
                ..default()
            },
        ));
        commands.spawn((
            ChildOf(selected),
            Node {
                position_type: PositionType::Absolute,
                left: px(48.),
                top: px(y + 28.),
                width: px(INSPECTOR_WIDTH - 96.),
                height: px(4.),
                ..default()
            },
            BackgroundColor(Color::srgb(0.22, 0.28, 0.36)),
        ));
        commands.spawn((
            ChildOf(selected),
            ControlThumb(rotation),
            Node {
                position_type: PositionType::Absolute,
                left: px(48.),
                top: px(y + 24.),
                width: px(8.),
                height: px(12.),
                ..default()
            },
            BackgroundColor(Color::srgb(0.4, 0.8, 1.)),
        ));
    }
}
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn update(
    mut commands: Commands,
    tool: Res<RoomTool>,
    editor: Res<Editor>,
    play: Res<playtest::Playtest>,
    window: Single<(Entity, &Window, Option<&CursorIcon>)>,
    mut panel: Single<&mut Node, (With<Panel>, Without<Card>, Without<SelectedPanel>)>,
    mut selected: Single<&mut Node, (With<SelectedPanel>, Without<Panel>, Without<Card>)>,
    mut cards: Query<
        (&Card, &mut Node, &mut BorderColor),
        (Without<Panel>, Without<SelectedPanel>),
    >,
    mut name: Single<&mut Text, (With<SelectedName>, Without<ScrollLabel>)>,
    mut scroll_label: Single<&mut Text, (With<ScrollLabel>, Without<SelectedName>)>,
    mut cameras: Query<(&ThumbnailCamera, &mut Camera)>,
    mut thumbnails: Query<
        (&ThumbnailImage, &mut Node),
        (Without<Card>, Without<Panel>, Without<SelectedPanel>),
    >,
) {
    let (window_entity, window, cursor_icon) = *window;
    let visible = tool.props_open && !play.active;
    let size = Vec2::new(window.width(), window.height());
    let scroll = scroll_offset(&tool, size);
    let on_screen = |kind: usize| in_view(kind, size, scroll);
    let hovering = visible
        && window.focused
        && window
            .cursor_position()
            .and_then(|position| slot_at(position, size, scroll))
            .is_some();
    let pointer = CursorIcon::System(SystemCursorIcon::Pointer);
    if hovering {
        if cursor_icon != Some(&pointer) {
            commands.entity(window_entity).insert(pointer);
        }
    } else if cursor_icon == Some(&pointer) {
        commands.entity(window_entity).remove::<CursorIcon>();
    }
    panel.display = if visible {
        Display::Flex
    } else {
        Display::None
    };
    selected.display = if !visible
        && !play.active
        && tool
            .selected_prop
            .and_then(|i| editor.props.get(i))
            .is_some()
    {
        Display::Flex
    } else {
        Display::None
    };
    if let Some(p) = tool.selected_prop.and_then(|i| editor.props.get(i)) {
        name.0 = props::types()[p.kind].label.clone();
    }
    scroll_label.0 = if max_scroll(size) > 0. {
        "Scroll to browse props".into()
    } else {
        String::new()
    };
    for (camera_kind, mut camera) in &mut cameras {
        camera.is_active = visible && on_screen(camera_kind.0);
    }
    for (thumbnail, mut node) in &mut thumbnails {
        let rect = card_rect(thumbnail.0, size);
        let side = (rect.width() - 16.).min(rect.height() - 48.).max(1.);
        node.width = px(side);
        node.height = px(side);
        node.left = px((rect.width() - side) / 2.);
        node.top = px((rect.height() - 40. - side) / 2.);
    }
    for (card, mut node, mut border) in &mut cards {
        node.display = if on_screen(card.0) {
            Display::Flex
        } else {
            Display::None
        };
        let rect = scrolled_rect(card.0, size, scroll);
        node.left = px(rect.min.x);
        node.top = px(rect.min.y - TOP);
        node.width = px(rect.width());
        node.height = px(rect.height());
        let highlighted = tool.placing_prop == Some(card.0)
            || visible && window.cursor_position().is_some_and(|p| rect.contains(p));
        *border = BorderColor::all(if highlighted {
            Color::srgb(0.4, 0.8, 1.)
        } else {
            Color::srgb(0.18, 0.23, 0.3)
        });
    }
}
/// Keep slider values and handles aligned with the selected prop.
pub fn selected_controls(
    editor: Res<Editor>,
    tool: Res<RoomTool>,
    mut labels: Query<(&ControlLabel, &mut Text)>,
    mut thumbs: Query<(&ControlThumb, &mut Node)>,
) {
    let Some(prop) = tool.selected_prop.and_then(|i| editor.props.get(i)) else {
        return;
    };
    for (control, mut text) in &mut labels {
        text.0 = if control.0 {
            format!("Rotation: {:.1} deg", prop.rotation * 90.)
        } else {
            format!("Scale: {:.2}x", prop.scale)
        };
    }
    for (control, mut node) in &mut thumbs {
        let fraction = if control.0 {
            prop.rotation.rem_euclid(4.) / 4.
        } else {
            ((prop.scale - 0.1) / 2.9).clamp(0., 1.)
        };
        node.left = px(44. + fraction * (INSPECTOR_WIDTH - 96.));
    }
}

/// Render layers are per entity, so newly loaded glTF descendants need the gallery layer too.
pub fn model_layers(
    mut commands: Commands,
    roots: Query<Entity, With<ThumbnailModel>>,
    children: Query<&Children>,
    layers: Query<&RenderLayers>,
) {
    for root in &roots {
        for entity in children.iter_descendants(root) {
            if layers.get(entity).is_err() {
                commands.entity(entity).insert(RenderLayers::layer(1));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gallery_layout_and_selection_match_at_different_window_sizes() {
        for size in [
            Vec2::new(1440., 960.),
            Vec2::new(800., 600.),
            Vec2::new(360., 800.),
        ] {
            for kind in 0..props::types().len() {
                let rect = card_rect(kind, size);
                let scroll = (rect.min.y - TOP).clamp(0., max_scroll(size));
                let mut tool = RoomTool {
                    gallery_scroll: scroll,
                    ..default()
                };
                let point = scrolled_rect(kind, size, scroll).center();
                choose(&mut tool, point, size);
                assert_eq!(tool.placing_prop, Some(kind));
                choose(&mut tool, Vec2::new(point.x, TOP - 1.), size);
                assert_eq!(tool.placing_prop, Some(kind));
            }
        }
        let mut tool = RoomTool {
            placing_prop: Some(2),
            ..default()
        };
        choose(&mut tool, Vec2::new(2., 2.), Vec2::new(1440., 960.));
        assert_eq!(tool.placing_prop, Some(2));
    }
    #[test]
    fn each_prop_has_an_isolated_render_target_and_named_card_and_cameras_pause_when_closed() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<WorldAsset>()
            .init_resource::<Assets<Image>>()
            .insert_resource(Editor {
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
            })
            .insert_resource(RoomTool {
                props_open: true,
                ..default()
            })
            .init_resource::<playtest::Playtest>()
            .add_systems(Startup, setup)
            .add_systems(Update, (update, model_layers).chain());
        app.world_mut().spawn(Window::default());
        app.update();
        let mut cameras = app
            .world_mut()
            .query::<(&ThumbnailCamera, &Camera, &RenderTarget, &RenderLayers)>();
        let available = |kind: usize| crate::pack::get().prop_bounds(kind).is_some();
        assert_eq!(
            cameras.iter(app.world()).count(),
            (0..props::types().len()).filter(|k| available(*k)).count()
        );
        let per_page = visible_capacity(Vec2::new(1280., 720.));
        let mut targets = BTreeSet::new();
        for (thumbnail, camera, target, layer) in cameras.iter(app.world()) {
            assert_eq!(camera.is_active, thumbnail.0 < per_page);
            assert_eq!(*layer, RenderLayers::layer(1));
            let RenderTarget::Image(image) = target else {
                panic!("thumbnail must render to an image")
            };
            assert!(targets.insert(image.handle.id()));
        }
        let mut cards = app.world_mut().query::<(Entity, &Card, &ChildOf, &Node)>();
        let mut labels = app.world_mut().query::<(&ChildOf, &Text)>();
        let mut images = app.world_mut().query::<(&ChildOf, &ImageNode)>();
        assert_eq!(cards.iter(app.world()).count(), props::types().len());
        for (entity, card, _, node) in cards.iter(app.world()) {
            assert_eq!(
                node.left,
                px(card_rect(card.0, Vec2::new(1280., 720.)).min.x)
            );
            assert_eq!(
                node.display,
                if card.0 < per_page {
                    Display::Flex
                } else {
                    Display::None
                }
            );
            assert!(
                labels
                    .iter(app.world())
                    .any(|(p, t)| p.parent() == entity && t.0 == props::types()[card.0].label)
                    == available(card.0)
            );
            assert_eq!(
                images
                    .iter(app.world())
                    .any(|(p, i)| p.parent() == entity && targets.contains(&i.image.id())),
                available(card.0)
            );
        }
        let size = Vec2::new(1280., 720.);
        let scroll = max_scroll(size);
        app.world_mut().resource_mut::<RoomTool>().gallery_scroll = scroll;
        app.update();
        for (thumbnail, camera, _, _) in cameras.iter(app.world()) {
            assert_eq!(camera.is_active, in_view(thumbnail.0, size, scroll));
        }
        for (_, card, _, node) in cards.iter(app.world()) {
            assert_eq!(
                node.top,
                px(scrolled_rect(card.0, size, scroll).min.y - TOP)
            );
            assert_eq!(node.display == Display::Flex, in_view(card.0, size, scroll));
        }
        let root = app.world_mut().spawn(ThumbnailModel).id();
        let child = app.world_mut().spawn(ChildOf(root)).id();
        app.update();
        assert_eq!(
            *app.world().get::<RenderLayers>(child).unwrap(),
            RenderLayers::layer(1)
        );
        app.world_mut().resource_mut::<RoomTool>().props_open = false;
        app.update();
        assert!(cameras.iter(app.world()).all(|(_, c, _, _)| !c.is_active));
    }
}
