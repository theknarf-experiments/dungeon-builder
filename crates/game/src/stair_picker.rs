//! Contextual stair style selection, in the stair inspector where the floor
//! type list appears for plain floor.
use crate::*;
#[derive(Component, Clone, Default)]
pub(crate) struct Picker(pub(crate) usize);
pub(crate) const HEADER: usize = usize::MAX;
pub fn height() -> f32 {
    48. + StairStyle::count() as f32 * 28.
}
pub fn setup(mut commands: Commands, panel: Single<Entity, With<FloorPanelBackground>>) {
    for row in (0..StairStyle::count()).chain([HEADER]) {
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
/// Applies the style of the row under `cursor`; true when the level changed.
pub fn click(editor: &mut Editor, tool: &mut RoomTool, cursor: Vec2) -> bool {
    let Some(selection) = tool.selected_floor else {
        return false;
    };
    let y = cursor.y - floor_picker::top(editor, selection);
    if !(32. ..32. + StairStyle::count() as f32 * 28.).contains(&y) {
        return false;
    }
    let Some(style) = StairStyle::get(((y - 32.) / 28.) as usize) else {
        return false;
    };
    let changed = editor.set_stair_style(selection, style);
    if changed {
        tool.cancel_props();
    }
    changed
}
pub fn update(
    editor: Res<Editor>,
    tool: Res<RoomTool>,
    mut rows: Query<(&Picker, &mut Text, &mut TextColor, &mut Node)>,
) {
    let selected = tool
        .selected_floor
        .and_then(|s| editor.selected_stair(s).map(|stair| (s, stair)));
    for (row, mut text, mut color, mut node) in &mut rows {
        let Some((selection, stair)) = selected else {
            node.display = Display::None;
            continue;
        };
        node.display = Display::Flex;
        let base = floor_picker::top(&editor, selection);
        if row.0 == HEADER {
            text.0 = "STAIR TYPE".into();
            color.0 = Color::srgb(0.9, 0.8, 0.5);
            node.top = px(base);
            continue;
        }
        let Some(style) = StairStyle::get(row.0) else {
            node.display = Display::None;
            continue;
        };
        let current = stair.style == style;
        text.0 = format!("{}{}", if current { "> " } else { "  " }, style.label());
        color.0 = if current {
            Color::srgb(0.5, 0.85, 1.)
        } else if editor.plan_stair_style(selection, style).is_ok() {
            Color::srgb(0.9, 0.8, 0.5)
        } else {
            Color::srgb(0.35, 0.4, 0.46)
        };
        node.top = px(base + 32. + row.0 as f32 * 28.);
    }
}
