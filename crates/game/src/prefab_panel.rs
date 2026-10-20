//! The prefab panel: the prefab library, making a prefab from the selected
//! rooms, and the selected copy's actions. Rows come from one list that both
//! the display and the click handling read, so they always agree.
use crate::prefabs::{Key, Layer, Place};
use crate::*;

pub const WIDTH: f32 = 300.;
const TOP: f32 = 14.;
const ROW: f32 = 26.;
const ROWS: usize = 28;

#[derive(Component, Clone, Default)]
pub(crate) struct Background;
#[derive(Component, Clone, Default)]
pub(crate) struct PanelRow(usize);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Make,
    /// Start or stop placing a prefab.
    Place(u32),
    Edit(u32),
    Done,
    Revert(u32),
    Apply(u32),
    /// Revert or apply only the selected item's overrides.
    RevertItem(u32),
    ApplyItem(u32),
    Unpack(u32),
    Remove(u32),
}

pub struct Row {
    pub text: String,
    pub action: Option<Action>,
    pub heading: bool,
    pub current: bool,
}
fn heading(text: impl Into<String>) -> Row {
    Row {
        text: text.into(),
        action: None,
        heading: true,
        current: false,
    }
}
fn note(text: impl Into<String>) -> Row {
    Row {
        text: text.into(),
        action: None,
        heading: false,
        current: false,
    }
}
fn button(text: impl Into<String>, action: Action) -> Row {
    Row {
        text: text.into(),
        action: Some(action),
        heading: false,
        current: false,
    }
}

/// Room cells of the selection that the level itself owns, which a new
/// prefab can be made from.
fn selected_level_cells(editor: &Editor, tool: &RoomTool) -> Vec<Cell> {
    tool.selected_floor
        .and_then(|s| s.cells())
        .unwrap_or_default()
        .into_iter()
        .filter(|c| editor.rooms.contains(c))
        .collect()
}

/// The instance the selection belongs to: the selected floor's first cell,
/// either cell beside the selected wall, or the selected prop's layer.
pub fn selected_instance(editor: &Editor, tool: &RoomTool) -> Option<u32> {
    if let Some(selection) = tool.selected_floor {
        return editor.instance_at(selection.start);
    }
    if let Some(edge) = tool.selected_wall {
        return edge.adjacent().iter().find_map(|c| editor.instance_at(*c));
    }
    let prop = tool.selected_prop.and_then(|i| editor.props.get(i))?;
    match prop.origin.0?.layer {
        Layer::Instance(id) => Some(id),
        Layer::Base => None,
    }
}

/// The keys of the selected wall, prop or single floor cell, for reverting
/// or applying just that item's overrides.
pub fn selected_keys(editor: &Editor, tool: &RoomTool) -> Vec<Key> {
    if let Some(edge) = tool.selected_wall {
        return vec![Key::Wall(edge)];
    }
    if let Some(prop) = tool.selected_prop.and_then(|i| editor.props.get(i)) {
        return prop
            .origin
            .0
            .map(|k| vec![Key::Prop(k.id)])
            .unwrap_or_default();
    }
    match tool.selected_floor {
        Some(s) if s.start == s.end => {
            vec![Key::Cell(s.start), Key::Floor(s.start), Key::Stair(s.start)]
        }
        _ => vec![],
    }
}

pub fn rows(editor: &Editor, tool: &RoomTool) -> Vec<Row> {
    let layers = &editor.layers;
    let mut rows = vec![];
    let editing = editor
        .editing
        .filter(|id| layers.instances.contains_key(id));
    if let Some(id) = editing {
        rows.push(heading(format!(
            "EDITING PREFAB: {}",
            editor.prefab_name(layers.instances[&id].prefab)
        )));
        rows.push(note("Its edits change every copy"));
        rows.push(button("Finish editing", Action::Done));
    }
    let level_cells = selected_level_cells(editor, tool);
    let can_make = !level_cells.is_empty() && editor.instances_in(&level_cells).is_empty();
    if layers.prefabs.is_empty() && !can_make && rows.is_empty() {
        return rows;
    }
    rows.push(heading("PREFABS"));
    if can_make {
        rows.push(button("Make prefab from selection [P]", Action::Make));
    }
    for (&id, prefab) in &layers.prefabs {
        let count = layers.instances.values().filter(|i| i.prefab == id).count();
        let placing = tool.placing_prefab == Some(id);
        rows.push(Row {
            current: placing,
            ..button(
                format!(
                    "{}{}  ({count} placed)",
                    if placing { "> " } else { "  " },
                    prefab.name
                ),
                Action::Place(id),
            )
        });
    }
    if tool.placing_prefab.is_some() {
        rows.push(note(format!(
            "Click: place  R: turn ({} deg)",
            tool.prefab_turns as u32 * 90
        )));
    }
    let Some(id) = selected_instance(editor, tool) else {
        return rows;
    };
    let instance = &layers.instances[&id];
    let overrides = instance.overlay.len();
    rows.push(heading(format!(
        "SELECTED COPY: {}",
        editor.prefab_name(instance.prefab)
    )));
    if editing != Some(id) {
        rows.push(button("Edit prefab (all copies)", Action::Edit(id)));
    }
    rows.push(note(format!("{overrides} local override(s)")));
    if overrides > 0 {
        rows.push(button("Revert all overrides", Action::Revert(id)));
        rows.push(button("Apply all overrides to prefab", Action::Apply(id)));
    }
    if let Some((owner, _)) = layers.overriding(&selected_keys(editor, tool))
        && owner == id
    {
        rows.push(note("The selection overrides the prefab:"));
        rows.push(button("  Revert to prefab", Action::RevertItem(id)));
        rows.push(button("  Apply to prefab", Action::ApplyItem(id)));
    }
    rows.push(button("Unpack into level", Action::Unpack(id)));
    rows.push(button("Remove copy", Action::Remove(id)));
    rows
}

pub fn height(rows: &[Row]) -> f32 {
    if rows.is_empty() {
        0.
    } else {
        TOP * 2. + rows.len() as f32 * ROW
    }
}

/// Whether `cursor` is over the panel.
pub fn contains(editor: &Editor, tool: &RoomTool, cursor: Vec2) -> bool {
    cursor.x < WIDTH && cursor.y < height(&rows(editor, tool))
}

/// Runs the action of the row under `cursor`; true when the level changed.
pub fn click(editor: &mut Editor, tool: &mut RoomTool, cursor: Vec2) -> bool {
    let rows = rows(editor, tool);
    let index = ((cursor.y - TOP) / ROW).floor();
    let Some(action) = (index >= 0.)
        .then(|| rows.get(index as usize))
        .flatten()
        .and_then(|r| r.action)
    else {
        return false;
    };
    run(editor, tool, action)
}

/// Runs a panel action as the UI does; true when the level changed.
pub fn run(editor: &mut Editor, tool: &mut RoomTool, action: Action) -> bool {
    let keys = selected_keys(editor, tool);
    let result = match action {
        Action::Make => {
            let cells = selected_level_cells(editor, tool);
            editor.make_prefab(&cells, None).map(|id| {
                editor.status = format!("Made prefab {}", editor.prefab_name(id));
            })
        }
        Action::Place(id) => {
            tool.cancel_props();
            tool.placing_prefab = (tool.placing_prefab != Some(id)).then_some(id);
            tool.prefab_turns = 0;
            tool.selected_floor = None;
            tool.selected_wall = None;
            tool.drag = None;
            return false;
        }
        Action::Edit(id) => editor.edit_prefab(Some(id)),
        Action::Done => editor.edit_prefab(None),
        Action::Revert(id) => editor.revert_overrides(id, &[]).map(drop),
        Action::Apply(id) => editor.apply_overrides(id, &[]).map(drop),
        Action::RevertItem(id) => editor.revert_overrides(id, &keys).map(drop),
        Action::ApplyItem(id) => editor.apply_overrides(id, &keys).map(drop),
        Action::Unpack(id) => editor.unpack_instance(id),
        Action::Remove(id) => editor.remove_instance(id).map(|()| {
            tool.selected_floor = None;
            tool.selected_wall = None;
            tool.cancel_props();
        }),
    };
    match result {
        Ok(()) => true,
        Err(message) => {
            editor.status = message;
            false
        }
    }
}

/// Places the prefab being placed at the hovered cell; true when it was.
pub fn place(editor: &mut Editor, tool: &mut RoomTool) -> bool {
    let (Some(prefab), Some(offset)) = (tool.placing_prefab, tool.prefab_hover) else {
        return false;
    };
    let place = Place {
        offset,
        turns: tool.prefab_turns,
    };
    match editor.place_prefab(prefab, place) {
        Ok(_) => {
            editor.status = format!("Placed {}", editor.prefab_name(prefab));
            true
        }
        Err(message) => {
            editor.status = message;
            false
        }
    }
}

pub fn setup(mut commands: Commands) {
    let panel = commands
        .spawn_scene(bsn! {
            Background
            GlobalZIndex(20)
            Node {
                position_type: PositionType::Absolute,
                left: px(0.),
                top: px(0.),
                width: px(WIDTH),
                height: px(0.),
                display: Display::None,
            }
            BackgroundColor(Color::srgb(0.065, 0.08, 0.115))
        })
        .id();
    for row in 0..ROWS {
        commands.spawn_scene(bsn! {
            ChildOf(panel)
            PanelRow(row)
            @ui_label("", 15.)
            Node {
                position_type: PositionType::Absolute,
                left: px(18.),
                top: px(TOP + row as f32 * ROW),
                width: px(WIDTH - 36.),
            }
        });
    }
}

pub fn update(
    editor: Res<Editor>,
    tool: Res<RoomTool>,
    play: Res<playtest::Playtest>,
    mut background: Single<&mut Node, With<Background>>,
    mut texts: Query<(&PanelRow, &mut Text, &mut TextColor)>,
) {
    let rows = if play.active {
        vec![]
    } else {
        rows(&editor, &tool)
    };
    background.display = if rows.is_empty() {
        Display::None
    } else {
        Display::Flex
    };
    background.height = px(height(&rows));
    for (row, mut text, mut color) in &mut texts {
        let Some(r) = rows.get(row.0) else {
            text.0.clear();
            continue;
        };
        text.0.clone_from(&r.text);
        color.0 = if r.heading {
            Color::srgb(0.45, 0.77, 1.)
        } else if r.current {
            Color::srgb(0.5, 0.85, 1.)
        } else if r.action.is_some() {
            Color::srgb(0.9, 0.8, 0.5)
        } else {
            Color::srgb(0.6, 0.66, 0.74)
        };
    }
}

/// Outlines every instance on the shown storeys, the one open for editing
/// brightest, and the prefab being placed under the cursor.
pub fn draw(gizmos: &mut Gizmos, editor: &Editor, tool: &RoomTool) {
    let lift = Vec3::Y * overlay_lift(CELL_MARK_LIFT);
    let selected = selected_instance(editor, tool);
    for &id in editor.layers.instances.keys() {
        let color = if editor.editing == Some(id) {
            Color::srgb(1., 0.6, 0.2)
        } else if selected == Some(id) {
            Color::srgb(0.85, 0.55, 1.)
        } else {
            Color::srgb(0.66, 0.46, 0.95)
        };
        outline(
            gizmos,
            &editor.instance_cells(id),
            editor,
            tool,
            lift,
            color,
        );
    }
    if let (Some(prefab), Some(offset)) = (tool.placing_prefab, tool.prefab_hover) {
        let (cells, fits) = editor.prefab_preview(
            prefab,
            Place {
                offset,
                turns: tool.prefab_turns,
            },
        );
        let color = if fits.is_ok() {
            Color::srgb(0.3, 1., 0.5)
        } else {
            Color::srgb(1., 0.2, 0.2)
        };
        outline(gizmos, &cells, editor, tool, lift * 1.5, color);
    }
}

/// Draws the outer edges of `cells` on the storeys being shown, inset so
/// walls standing on those edges do not hide them.
fn outline(
    gizmos: &mut Gizmos,
    cells: &BTreeSet<Cell>,
    editor: &Editor,
    tool: &RoomTool,
    lift: Vec3,
    color: Color,
) {
    let h = pack::get().half_tile();
    let inset = tile() * 0.15;
    for &cell in cells {
        if cell.0[1] != editor.height && !(tool.show_all && cell.0[1] < editor.height) {
            continue;
        }
        for side in 0..4 {
            let edge = rooms::Edge::side(cell, side);
            if edge.adjacent().iter().all(|c| cells.contains(c)) {
                continue;
            }
            let along = if edge.axis == 0 { Vec3::X } else { Vec3::Z } * h;
            let inward = (cell.center() - edge.center()).normalize_or_zero() * inset;
            let middle = edge.center() + inward + lift;
            gizmos.line(middle - along, middle + along, color);
        }
    }
}
