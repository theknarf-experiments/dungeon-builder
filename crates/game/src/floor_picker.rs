//! Contextual finish selection, shown only for existing room floors.
use crate::*;
#[derive(Component)]
pub(crate) struct Picker(usize);
const HEADER: usize = usize::MAX;
pub fn height() -> f32 {
    48. + floors::STYLES.len() as f32 * 28.
}
pub fn top(editor: &Editor, selection: FloorSelection) -> f32 {
    88. + visible_floor_actions(editor, selection).len() as f32 * 36. + 16.
}
pub fn setup(mut commands: Commands) {
    for row in (0..floors::STYLES.len()).chain([HEADER]) {
        commands.spawn((
            Picker(row),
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
pub fn update(
    editor: Res<Editor>,
    tool: Res<RoomTool>,
    mut rows: Query<(&Picker, &mut Text, &mut TextColor, &mut Node)>,
) {
    let level = editor.snapshot();
    let selection = tool.selected_floor.filter(|s| floors::eligible(&level, *s));
    for (row, mut text, mut color, mut node) in &mut rows {
        let Some(selection) = selection else {
            node.display = Display::None;
            continue;
        };
        node.display = Display::Flex;
        let base = top(&editor, selection);
        if row.0 == HEADER {
            text.0 = "FLOOR TYPE".into();
            node.top = px(base);
        } else {
            let index = row.0;
            let Some(style) = floors::STYLES.get(index) else {
                node.display = Display::None;
                continue;
            };
            let selected = selection
                .cells()
                .unwrap()
                .iter()
                .all(|c| floors::at(&editor.floors, *c).map_or(0, |(_, p)| p.style) == index);
            text.0 = format!("{}{}", if selected { "● " } else { "  " }, style.label);
            color.0 = if floors::paint(&level, selection, index).is_err() {
                Color::srgb(0.35, 0.4, 0.46)
            } else if selected {
                Color::srgb(0.5, 0.85, 1.)
            } else {
                Color::srgb(0.9, 0.8, 0.5)
            };
            node.top = px(base + 32. + row.0 as f32 * 28.);
        }
    }
}
