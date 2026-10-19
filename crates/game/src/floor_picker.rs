//! Contextual floor type selection.
use crate::*;
#[derive(Component, Clone, Default)]
pub(crate) struct Picker(usize);
const HEADER: usize = usize::MAX;
pub fn height() -> f32 {
    48. + floors::styles().len() as f32 * 28.
}
pub fn top(editor: &Editor, selection: FloorSelection) -> f32 {
    FLOOR_ACTION_TOP + visible_floor_actions(editor, selection).len() as f32 * 36. + 16.
}
pub fn setup(mut commands: Commands, panel: Single<Entity, With<FloorPanelBackground>>) {
    for row in (0..floors::styles().len()).chain([HEADER]) {
        commands.spawn_scene(bsn! {
            ChildOf({*panel})
            Picker(row)
            @ui_label("", 15.)
            Node {
                position_type: PositionType::Absolute,
                right: px(18.),
                width: px(INSPECTOR_WIDTH - 36.),
                display: Display::None,
            }
        });
    }
}
pub fn click(editor: &mut Editor, tool: &mut RoomTool, cursor: Vec2) -> bool {
    let Some(selection) = tool.selected_floor else {
        return false;
    };
    let y = cursor.y - top(editor, selection);
    if (32. ..32. + floors::styles().len() as f32 * 28.).contains(&y) {
        let changed = editor.paint_floor(selection, ((y - 32.) / 28.) as usize);
        if changed {
            tool.cancel_props();
        }
        return changed;
    }
    false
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
        color.0 = Color::srgb(0.9, 0.8, 0.5);
        let base = top(&editor, selection);
        if row.0 == HEADER {
            text.0 = "FLOOR TYPE".into();
            node.top = px(base);
            continue;
        }
        let style = &floors::styles()[row.0];
        let selected = selection
            .cells()
            .unwrap()
            .iter()
            .all(|c| floors::at(&editor.floors, *c).map_or(0, |(_, p)| p.style) == row.0);
        text.0 = format!("{}{}", if selected { "> " } else { "  " }, style.label);
        if selected {
            color.0 = Color::srgb(0.5, 0.85, 1.);
        }
        node.top = px(base + 32. + row.0 as f32 * 28.);
    }
}
