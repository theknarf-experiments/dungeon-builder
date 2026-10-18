//! Dedicated prop placement panel, toggled with P.
use crate::*;
#[derive(Component)]
pub(crate) struct Row(usize);
#[derive(Component)]
pub(crate) struct Panel;
const HEADER: usize = usize::MAX;
const INFO: usize = usize::MAX - 1;
const ROTATE: usize = usize::MAX - 2;
const REMOVE: usize = usize::MAX - 3;
const PAGER: usize = usize::MAX - 4;
pub const HEIGHT: f32 = 360.;
pub fn setup(mut commands: Commands) {
    let panel = commands
        .spawn((
            Panel,
            GlobalZIndex(20),
            Node {
                position_type: PositionType::Absolute,
                right: px(0.),
                top: px(INSPECTOR_TOP),
                width: px(INSPECTOR_WIDTH),
                height: px(HEIGHT),
                display: Display::None,
                ..default()
            },
            BackgroundColor(Color::srgb(0.065, 0.08, 0.115)),
        ))
        .id();
    for row in (0..props::PAGE_SIZE).chain([HEADER, INFO, ROTATE, REMOVE, PAGER]) {
        commands.spawn((
            ChildOf(panel),
            Row(row),
            label("", 15.),
            Node {
                position_type: PositionType::Absolute,
                right: px(18.),
                width: px(INSPECTOR_WIDTH - 36.),
                display: Display::None,
                ..default()
            },
        ));
    }
}
pub fn click(editor: &mut Editor, tool: &mut RoomTool, cursor: Vec2, width: f32) -> bool {
    let y = cursor.y - INSPECTOR_TOP - 16.;
    if (64. ..64. + props::PAGE_SIZE as f32 * 28.).contains(&y) {
        let kind = tool.prop_page * props::PAGE_SIZE + ((y - 64.) / 28.) as usize;
        if kind < props::TYPES.len() {
            tool.placing_prop = Some(kind);
            tool.moving_prop = None;
            tool.selected_prop = None;
            tool.prop_rotation = 0;
        }
    } else if (240. ..268.).contains(&y) {
        if let Some(i) = tool.selected_prop
            && let Some(prop) = editor.props.get(i).cloned()
        {
            if cursor.x < width - INSPECTOR_WIDTH / 2. {
                tool.placing_prop = Some(prop.kind);
                tool.prop_rotation = prop.rotation;
                tool.moving_prop = Some(i);
            } else {
                let mut prop = prop;
                prop.rotation = (prop.rotation + 1) % 4;
                return editor.place_prop(prop, Some(i));
            }
        } else if tool.placing_prop.is_some() {
            tool.prop_rotation = (tool.prop_rotation + 1) % 4;
        }
    } else if (272. ..300.).contains(&y) {
        if let Some(i) = tool.selected_prop {
            tool.cancel_props();
            return editor.remove_prop(i);
        }
        tool.cancel_props();
    } else if (304. ..336.).contains(&y) {
        if cursor.x < width - INSPECTOR_WIDTH / 2. {
            tool.prop_page = tool.prop_page.saturating_sub(1);
        } else {
            tool.prop_page =
                (tool.prop_page + 1).min(props::TYPES.len().div_ceil(props::PAGE_SIZE) - 1);
        }
    }
    false
}
pub fn update(
    editor: Res<Editor>,
    tool: Res<RoomTool>,
    play: Res<playtest::Playtest>,
    mut background: Single<&mut Node, (With<Panel>, Without<Row>)>,
    mut rows: Query<(&Row, &mut Text, &mut TextColor, &mut Node), Without<Panel>>,
) {
    let visible = tool.props_open && !play.active;
    background.display = if visible {
        Display::Flex
    } else {
        Display::None
    };
    let level = editor.snapshot();
    for (row, mut text, mut color, mut node) in &mut rows {
        node.display = if visible {
            Display::Flex
        } else {
            Display::None
        };
        if !visible {
            continue;
        }
        color.0 = Color::srgb(0.9, 0.8, 0.5);
        let base = 16.;
        if row.0 == HEADER {
            text.0 = "PROPS [P] / Esc to close".into();
            node.top = px(base);
            continue;
        }
        match row.0 {
            INFO => {
                text.0 = if let Some(kind) = tool.placing_prop {
                    if let Some(message) = tool
                        .prop_preview
                        .as_ref()
                        .and_then(|p| props::validate(&level, p, tool.moving_prop).err())
                    {
                        message.into()
                    } else {
                        format!("Place {} / R rotates", props::TYPES[kind].1)
                    }
                } else if let Some(p) = tool.selected_prop.and_then(|i| editor.props.get(i)) {
                    format!(
                        "{} / {} degrees",
                        props::TYPES[p.kind].1,
                        p.rotation as u32 * 90
                    )
                } else {
                    String::new()
                };
                node.top = px(base + 32.);
            }
            ROTATE => {
                text.0 = if tool.selected_prop.is_some() {
                    "Move                  Rotate [R]"
                } else {
                    "Rotate placement [R]"
                }
                .into();
                node.top = px(base + 244.);
                if tool.selected_prop.is_none() && tool.placing_prop.is_none() {
                    node.display = Display::None;
                }
            }
            REMOVE => {
                text.0 = if tool.selected_prop.is_some() {
                    "Remove prop [Backspace]"
                } else {
                    "Cancel placement [Right-click]"
                }
                .into();
                node.top = px(base + 276.);
                if tool.selected_prop.is_none() && tool.placing_prop.is_none() {
                    node.display = Display::None;
                }
            }
            PAGER => {
                text.0 = format!(
                    "< Previous   {}/{}   Next >",
                    tool.prop_page + 1,
                    props::TYPES.len().div_ceil(props::PAGE_SIZE)
                );
                node.top = px(base + 308.);
            }
            index => {
                let kind = tool.prop_page * props::PAGE_SIZE + index;
                if index >= props::PAGE_SIZE || kind >= props::TYPES.len() {
                    node.display = Display::None;
                    continue;
                }
                text.0 = format!(
                    "{}{}",
                    if tool.placing_prop == Some(kind) {
                        "> "
                    } else {
                        "  "
                    },
                    props::TYPES[kind].1
                );
                node.top = px(base + 64. + index as f32 * 28.);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn menu_labels_share_the_panel_tree_and_remain_visible_on_both_pages() {
        let mut app = App::new();
        app.insert_resource(Editor {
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
        .add_systems(Update, update);
        app.update();
        let mut panels = app
            .world_mut()
            .query_filtered::<(Entity, &Node, &GlobalZIndex), With<Panel>>();
        let (panel, node, z) = panels.single(app.world()).unwrap();
        assert_eq!(node.display, Display::Flex);
        assert_eq!(z.0, 20);
        let mut labels = app.world_mut().query::<(&Row, &ChildOf, &Node, &Text)>();
        assert_eq!(labels.iter(app.world()).count(), props::PAGE_SIZE + 5);
        for (_, parent, node, _) in labels.iter(app.world()) {
            assert_eq!(
                parent.parent(),
                panel,
                "separate roots can render beneath the background"
            );
            if node.display != Display::None {
                assert!(matches!(node.top,Val::Px(y) if (0. ..HEIGHT).contains(&y)));
            }
        }
        for page in 0..props::TYPES.len().div_ceil(props::PAGE_SIZE) {
            app.world_mut().resource_mut::<RoomTool>().prop_page = page;
            app.update();
            let visible: Vec<_> = labels
                .iter(app.world())
                .filter(|(_, _, n, _)| n.display != Display::None)
                .map(|(r, _, _, t)| (r.0, t.0.clone()))
                .collect();
            assert!(
                visible
                    .iter()
                    .any(|(r, t)| *r == HEADER && t.starts_with("PROPS"))
            );
            assert!(visible.iter().any(|(r, _)| *r == INFO));
            assert!(visible.iter().any(|(r, _)| *r == PAGER));
            for index in 0..props::PAGE_SIZE {
                if let Some((_, name)) = props::TYPES.get(page * props::PAGE_SIZE + index) {
                    assert!(visible.iter().any(|(r, t)| *r == index && t.contains(name)));
                }
            }
        }
    }
}
