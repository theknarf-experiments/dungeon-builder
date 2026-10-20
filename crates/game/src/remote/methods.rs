//! `editor.*`, `view.*` and `play.*` remote methods. Each one calls the same
//! `Editor`, `RoomTool` and `playtest` code the mouse and keyboard use, so the
//! remote path can do exactly what the UI can, no more and no less.
use super::{
    Mode, f32_param, hold_keys, i32_param, internal, invalid, normalize, rejected, u32_param,
    window_json,
};
use crate::*;
use bevy::{
    diagnostic::FrameCount,
    remote::{BrpError, BrpResult, RemotePlugin},
    window::{CursorOptions, PrimaryWindow},
};
use playtest::{PhysicsEngine, Playtest};
use props::Prop;
use serde_json::{Map, Value, json};

pub(super) fn register(plugin: RemotePlugin) -> RemotePlugin {
    plugin
        .with_method_main("editor.state", state)
        .with_method_main("editor.catalog", catalog)
        .with_method_main("editor.room.create", room_create)
        .with_method_main("editor.room.remove", room_remove)
        .with_method_main("editor.stairs.add", stairs_add)
        .with_method_main("editor.stairs.remove", stairs_remove)
        .with_method_main("editor.stairs.rotate", stairs_rotate)
        .with_method_main("editor.stairs.style", stairs_style)
        .with_method_main("editor.spawn.set", spawn_set)
        .with_method_main("editor.spawn.clear", spawn_clear)
        .with_method_main("editor.floor.paint", floor_paint)
        .with_method_main("editor.floor.corner", floor_corner)
        .with_method_main("editor.ceiling.paint", ceiling_paint)
        .with_method_main("editor.wall.set", wall_set)
        .with_method_main("editor.prop.place", prop_place)
        .with_method_main("editor.prop.move", prop_move)
        .with_method_main("editor.prop.rotate", prop_rotate)
        .with_method_main("editor.prop.remove", prop_remove)
        .with_method_main("editor.prop.check", prop_check)
        .with_method_main("editor.prop.pick", prop_pick)
        .with_method_main("editor.prop.cancel", prop_cancel)
        .with_method_main("editor.undo", undo)
        .with_method_main("editor.height.set", height_set)
        .with_method_main("editor.show_all", show_all)
        .with_method_main("editor.show_ceilings", show_ceilings)
        .with_method_main("editor.lighting", lighting)
        .with_method_main("editor.overlays", overlays)
        .with_method_main("editor.select", select)
        .with_method_main("editor.level.import", level_import)
        .with_method_main("editor.level.clear", level_clear)
        .with_method_main("editor.prefab.list", prefab_list)
        .with_method_main("editor.prefab.create", prefab_create)
        .with_method_main("editor.prefab.place", prefab_place)
        .with_method_main("editor.prefab.check", prefab_check)
        .with_method_main("editor.prefab.pick", prefab_pick)
        .with_method_main("editor.prefab.rename", prefab_rename)
        .with_method_main("editor.prefab.delete", prefab_delete)
        .with_method_main("editor.instance.edit", instance_edit)
        .with_method_main("editor.instance.done", instance_done)
        .with_method_main("editor.instance.revert", instance_revert)
        .with_method_main("editor.instance.apply", instance_apply)
        .with_method_main("editor.instance.move", instance_move)
        .with_method_main("editor.instance.unpack", instance_unpack)
        .with_method_main("editor.instance.remove", instance_remove)
        .with_method_main("view.get", view_get)
        .with_method_main("view.set", view_set)
        .with_method_main("view.reset", view_reset)
        .with_method_main("play.start", play_start)
        .with_method_main("play.stop", play_stop)
        .with_method_main("play.state", play_state)
        .with_method_main("play.look", play_look)
        .with_method_main("play.move", play_move)
        .with_method_main("play.jump", play_jump)
        .with_method_main("play.respawn", play_respawn)
        .with_method_main("play.interact", play_interact)
}

// ---------------------------------------------------------------------------
// JSON encoding
// ---------------------------------------------------------------------------

fn cell_json(cell: Cell) -> Value {
    json!(cell.0)
}

/// Style reported for an open door: the style the level gives its edge.
fn door_json(editor: &Editor, edge: Edge) -> Value {
    edge_json(
        edge,
        editor.walls.get(&edge).copied().unwrap_or(WallStyle::PLAIN),
    )
}

fn style_name(style: WallStyle) -> String {
    style.id().to_string()
}

/// Every wall edge is reported both as its canonical vertex/axis and as the
/// cell/side pair that produces it through `Edge::side`.
fn edge_json(edge: Edge, style: WallStyle) -> Value {
    let side = if edge.axis == 0 { 0 } else { 3 };
    json!({
        "vertex": cell_json(edge.vertex),
        "axis": edge.axis,
        "cell": cell_json(edge.vertex),
        "side": side,
        "style": style_name(style),
        "label": style.label(),
        "center": edge.center().to_array(),
    })
}

fn stair_json(stair: &Stair) -> Value {
    json!({
        "base": cell_json(stair.base),
        "rotation": stair.rotation,
        "style": stair.style.id(),
        "opening": cell_json(stair.opening()),
        "required_cells": stair.required_cells().iter().map(|c| cell_json(*c)).collect::<Vec<_>>(),
        "reserved_cells": stair.reserved_cells().iter().map(|c| cell_json(*c)).collect::<Vec<_>>(),
    })
}

fn mount_json(mount: Option<crate::pack::WallMount>) -> Value {
    json!(mount.map(|m| json!({ "height": m.height, "inset": m.inset })))
}

fn prop_json(index: Option<usize>, prop: &Prop) -> Value {
    let def = &props::types()[prop.kind];
    let mut json = json!({
        "index": index,
        "kind": def.id,
        "label": def.label,
        "position": prop.position,
        "rotation": prop.rotation,
        "rotation_degrees": prop.rotation * 90.,
        "scale": prop.scale,
        "floor": prop.floor(),
        "mount": mount_json(def.mount),
        "facing": def.mount.map(|_| prop.facing().to_array()),
        "bounds": prop.bounds().map(|(min, max)| json!({ "min": min.to_array(), "max": max.to_array() })),
    });
    if prop.free {
        json["free"] = json!(true);
    }
    json
}

/// An optional boolean parameter.
fn bool_param(p: &Value, key: &str) -> Result<Option<bool>, BrpError> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_bool()
            .map(Some)
            .ok_or_else(|| invalid(format!("{key} must be a boolean"))),
    }
}

/// The room cell a wall prop on `edge` faces: `hint` when it is a room beside the
/// edge, otherwise whichever adjacent cell is room floor.
fn wall_room(level: &Snapshot, edge: Edge, hint: Option<Cell>) -> Result<Cell, BrpError> {
    let adjacent = edge.adjacent();
    if let Some(cell) = hint.filter(|c| adjacent.contains(c) && level.rooms.contains(c)) {
        return Ok(cell);
    }
    adjacent
        .into_iter()
        .find(|c| level.rooms.contains(c))
        .ok_or_else(|| rejected("No room beside that wall"))
}

/// Decode a prop from `kind` plus either `position` (with optional `on`, the
/// index of the prop it rests on), or `wall` (plus `along`) for mounted props.
/// `base` supplies defaults when repositioning an existing prop.
fn prop_from_params(
    p: &Value,
    editor: &Editor,
    kind: usize,
    base: Option<&Prop>,
) -> Result<Prop, BrpError> {
    let height = height_param(p, editor)?;
    let level = editor.snapshot();
    let mount = props::types()[kind].mount;
    if let Some(wall) = p.get("wall").filter(|v| !v.is_null()) {
        if mount.is_none() {
            return Err(invalid("wall is only for wall-mounted prop kinds"));
        }
        let edge = edge_param(wall, height)?;
        let hint = cell_param(wall, "cell", height)?;
        let room = wall_room(&level, edge, hint)?;
        let along = f32_param(p, "along")?.unwrap_or(0.);
        let mut prop = props::mounted(kind, edge, room, along)
            .ok_or_else(|| rejected("Prop model unavailable"))?;
        prop.scale = f32_param(p, "scale")?.unwrap_or_else(|| base.map_or(1., |b| b.scale));
        return Ok(prop);
    }
    let rotation = match (prop_rotation_param(p)?, direction_param(p)?) {
        (Some(absolute), _) => absolute,
        (None, Some(turn)) => (base.map_or(0., |b| b.rotation) + turn as f32).rem_euclid(4.),
        (None, None) => base.map_or(0., |b| b.rotation),
    };
    let mut position = match position_param(p, "position", height)? {
        Some(position) => position,
        None => base
            .map(|b| b.position)
            .ok_or_else(|| invalid("position or wall is required"))?,
    };
    let flat = p
        .get("position")
        .and_then(Value::as_array)
        .is_some_and(|a| a.len() == 2);
    if let Some(on) = p.get("on").filter(|v| !v.is_null()) {
        let support = prop_index(&json!({ "index": on }), editor)?;
        let (_, max) = editor.props[support]
            .bounds()
            .ok_or_else(|| rejected("Supporting prop model unavailable"))?;
        position[1] = max.y;
    } else if mount.is_none() && flat && props::hang_of(kind).is_none() {
        // A flat position over another prop stands on top of it, as the cursor does.
        if let Some(top) = props::support_at(&level, position[0], position[2], height as f32) {
            position[1] = top;
        }
    } else if mount.is_some() && flat {
        return Err(invalid(
            "wall-mounted props take wall: {cell, side} (and along), or a full [x, y, z] position",
        ));
    }
    Ok(Prop {
        origin: Default::default(),
        free: bool_param(p, "free")?.unwrap_or_else(|| base.is_some_and(|b| b.free)),
        scale: f32_param(p, "scale")?.unwrap_or_else(|| base.map_or(1., |b| b.scale)),
        kind,
        position,
        rotation,
    })
}

fn selection_json(selection: FloorSelection) -> Value {
    json!({ "start": cell_json(selection.start), "end": cell_json(selection.end) })
}

/// `level` with the lighting preset it uses, which is saved with the level.
fn with_lighting(mut level: Value, preset: &crate::lighting::Preset) -> Value {
    level["lighting"] = json!(preset.0);
    level
}

fn level_json(editor: &Editor) -> Value {
    let edges = editor.wall_edges();
    json!({
        "height": editor.height,
        "status": editor.status,
        "undo_depth": editor.undo.len(),
        "spawn": editor.spawn.map(cell_json),
        "rooms": editor.rooms.iter().map(|c| cell_json(*c)).collect::<Vec<_>>(),
        "regions": editor
            .regions
            .iter()
            .map(|r| r.iter().map(|c| cell_json(*c)).collect::<Vec<_>>())
            .collect::<Vec<_>>(),
        "stairs": editor.stairs.iter().map(stair_json).collect::<Vec<_>>(),
        "floors": editor
            .floors
            .iter()
            .map(|(cell, patch)| {
                let mut entry = json!({ "cell": cell_json(*cell), "style": floors::styles()[patch.style].label });
                if let Some(corner) = patch.corner {
                    entry["corner"] = json!(corner.name());
                }
                if let Some(ceiling) = patch.ceiling {
                    entry["ceiling"] = json!(floors::ceiling_styles()[ceiling].label);
                }
                entry
            })
            .collect::<Vec<_>>(),
        "walls": edges
            .iter()
            .map(|e| edge_json(*e, editor.walls.get(e).copied().unwrap_or(WallStyle::PLAIN)))
            .collect::<Vec<_>>(),
        "props": editor
            .props
            .iter()
            .enumerate()
            .map(|(i, p)| prop_json(Some(i), p))
            .collect::<Vec<_>>(),
    })
}

fn tool_json(tool: &RoomTool, editor: &Editor) -> Value {
    json!({
        "floor": tool.selected_floor.map(selection_json),
        "wall": tool.selected_wall.map(|e| {
            edge_json(e, editor.walls.get(&e).copied().unwrap_or(WallStyle::PLAIN))
        }),
        "hovered_wall": tool.hovered_wall.map(|e| {
            edge_json(e, editor.walls.get(&e).copied().unwrap_or(WallStyle::PLAIN))
        }),
        "prop": tool.selected_prop,
        "placing": tool.placing_prop.map(|k| props::types()[k].id.as_str()),
        "placing_prefab": tool.placing_prefab,
        "prefab_rotation": tool.prefab_turns,
        "placing_rotation": tool.prop_rotation,
        "moving": tool.moving_prop,
        "preview": tool.prop_preview.as_ref().map(|p| prop_json(None, p)),
        "dragging": tool.drag.map(|d| selection_json(d.selection)),
        "gallery_open": tool.props_open,
        "show_all": tool.show_all,
        "show_ceilings": tool.show_ceilings,
        "wall_page": tool.wall_page,
    })
}

fn view_json(view: &View) -> Value {
    json!({
        "mode": if view.free.is_some() { "free" } else { "orbit" },
        "target": view.target.to_array(),
        "yaw": view.yaw,
        "distance": view.distance,
        "free": view.free.map(|f| json!({
            "position": f.position.to_array(), "yaw": f.yaw, "pitch": f.pitch, "fov": f.fov,
        })),
    })
}

fn play_json(editor: &Editor, play: &Playtest) -> Value {
    json!({
        "active": play.active,
        "feet": play.character.feet.to_array(),
        "yaw": play.yaw,
        "pitch": play.pitch,
        "open_doors": play
            .open_doors
            .iter()
            .map(|e| door_json(editor, *e))
            .collect::<Vec<_>>(),
        "notice": play.notice,
    })
}

/// Standard reply for a successful mutation, merged with method specific fields.
fn done(editor: &Editor, extra: Value) -> BrpResult {
    let mut out = Map::new();
    out.insert("changed".into(), json!(true));
    out.insert("status".into(), json!(editor.status));
    out.insert("undo_depth".into(), json!(editor.undo.len()));
    if let Value::Object(extra) = extra {
        out.extend(extra);
    }
    Ok(Value::Object(out))
}

/// Drop tool state that no longer points at anything after a remote edit, without
/// disturbing a selection the user still has.
fn settle_tool(tool: &mut RoomTool, editor: &Editor) {
    if tool.selected_prop.is_some_and(|i| i >= editor.props.len()) {
        tool.selected_prop = None;
    }
    if tool.moving_prop.is_some_and(|i| i >= editor.props.len()) {
        tool.cancel_props();
    }
}

// ---------------------------------------------------------------------------
// Parameter decoding
// ---------------------------------------------------------------------------

fn params(params: Option<Value>) -> Value {
    match params {
        Some(Value::Object(map)) => Value::Object(map),
        _ => json!({}),
    }
}

fn number(v: &Value, what: &str) -> Result<f64, BrpError> {
    v.as_f64()
        .ok_or_else(|| invalid(format!("{what} must be a number")))
}

fn integer(v: &Value, what: &str) -> Result<i32, BrpError> {
    let n = number(v, what)?;
    if n.fract() != 0. || n.abs() > i32::MAX as f64 {
        return Err(invalid(format!("{what} must be an integer")));
    }
    Ok(n as i32)
}

/// A cell is `[x, z]` on the given floor, `[x, y, z]`, or `{x, y?, z}`.
fn cell_value(v: &Value, height: i32) -> Result<Cell, BrpError> {
    let cell = match v {
        Value::Array(items) if items.len() == 2 => Cell([
            integer(&items[0], "cell x")?,
            height,
            integer(&items[1], "cell z")?,
        ]),
        Value::Array(items) if items.len() == 3 => Cell([
            integer(&items[0], "cell x")?,
            integer(&items[1], "cell y")?,
            integer(&items[2], "cell z")?,
        ]),
        Value::Object(map) => Cell([
            integer(
                map.get("x").ok_or_else(|| invalid("cell needs x"))?,
                "cell x",
            )?,
            match map.get("y") {
                Some(y) => integer(y, "cell y")?,
                None => height,
            },
            integer(
                map.get("z").ok_or_else(|| invalid("cell needs z"))?,
                "cell z",
            )?,
        ]),
        _ => return Err(invalid("cell must be [x, z], [x, y, z] or {x, y, z}")),
    };
    if !cell.in_bounds() {
        return Err(invalid(format!(
            "cell {:?} is outside level bounds",
            cell.0
        )));
    }
    Ok(cell)
}

fn cell_param(p: &Value, key: &str, height: i32) -> Result<Option<Cell>, BrpError> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => cell_value(v, height).map(Some),
    }
}

fn required_cell(p: &Value, key: &str, height: i32) -> Result<Cell, BrpError> {
    cell_param(p, key, height)?.ok_or_else(|| invalid(format!("{key} is required")))
}

/// Height between floors, from the installed pack.
fn floor_step() -> i32 {
    crate::pack::get().grid.floor_step
}

/// Whether `h` is the elevation of a floor.
fn valid_height(h: i32) -> bool {
    h.rem_euclid(floor_step()) == 0
}

/// Default floor for 2-component cells: an explicit `height`, else the editor's.
fn height_param(p: &Value, editor: &Editor) -> Result<i32, BrpError> {
    let height = i32_param(p, "height")?.unwrap_or(editor.height);
    if !valid_height(height) {
        return Err(invalid(format!(
            "height must be a multiple of {}",
            floor_step()
        )));
    }
    Ok(height)
}

/// `{cell}` for one tile or `{start, end}` for a rectangle (`end` defaults to `start`).
fn selection_param(p: &Value, height: i32) -> Result<FloorSelection, BrpError> {
    let start = match cell_param(p, "cell", height)? {
        Some(cell) => cell,
        None => required_cell(p, "start", height)?,
    };
    let end = cell_param(p, "end", height)?.unwrap_or(start);
    let selection = FloorSelection { start, end };
    if selection.cells().is_none() {
        return Err(invalid(
            "rectangle must stay on one floor and cover at most 4096 cells",
        ));
    }
    Ok(selection)
}

fn side_value(v: &Value) -> Result<u8, BrpError> {
    if let Some(n) = v.as_u64() {
        return u8::try_from(n)
            .ok()
            .filter(|s| *s < 4)
            .ok_or_else(|| invalid("side must be 0 (-Z), 1 (+X), 2 (+Z) or 3 (-X)"));
    }
    match v.as_str().map(normalize).as_deref() {
        Some("0" | "n" | "north" | "z" | "minusz") => Ok(0),
        Some("1" | "e" | "east" | "plusx") => Ok(1),
        Some("2" | "s" | "south" | "plusz") => Ok(2),
        Some("3" | "w" | "west" | "minusx") => Ok(3),
        _ => Err(invalid(
            "side must be 0-3 or north/east/south/west (0 = -Z, 1 = +X, 2 = +Z, 3 = -X)",
        )),
    }
}

/// `{edge: {vertex, axis}}`, `{vertex, axis}` or `{cell, side}`.
fn edge_param(p: &Value, height: i32) -> Result<Edge, BrpError> {
    let source = p.get("edge").unwrap_or(p);
    if let Some(vertex) = source.get("vertex") {
        let axis = source
            .get("axis")
            .and_then(Value::as_u64)
            .filter(|a| *a < 2)
            .ok_or_else(|| invalid("axis must be 0 (along X) or 1 (along Z)"))?;
        return Ok(Edge {
            vertex: cell_value(vertex, height)?,
            axis: axis as u8,
        });
    }
    let cell = required_cell(source, "cell", height)?;
    let side = side_value(
        source
            .get("side")
            .ok_or_else(|| invalid("side is required"))?,
    )?;
    Ok(Edge::side(cell, side))
}

/// `[x, z]` on the given floor or `[x, y, z]`, in world units.
fn position_param(p: &Value, key: &str, height: i32) -> Result<Option<[f32; 3]>, BrpError> {
    let Some(v) = p.get(key).filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    let position = match v {
        Value::Array(items) if items.len() == 2 => [
            number(&items[0], "position x")? as f32,
            height as f32,
            number(&items[1], "position z")? as f32,
        ],
        Value::Array(items) if items.len() == 3 => [
            number(&items[0], "position x")? as f32,
            number(&items[1], "position y")? as f32,
            number(&items[2], "position z")? as f32,
        ],
        _ => return Err(invalid(format!("{key} must be [x, z] or [x, y, z]"))),
    };
    if !Vec3::from_array(position).is_finite() {
        return Err(invalid(format!("{key} must be finite")));
    }
    Ok(Some(position))
}

/// Quarter turns 0-3; 90, 180 and 270 degrees are accepted too.
fn rotation_param(p: &Value, key: &str) -> Result<Option<u8>, BrpError> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => {
            let n = integer(v, key)?;
            match n {
                0..=3 => Ok(Some(n as u8)),
                90 | 180 | 270 => Ok(Some((n / 90) as u8)),
                _ => Err(invalid(format!("{key} must be 0-3 quarter turns"))),
            }
        }
    }
}

/// Prop angles retain legacy quarter-turn units; degrees are explicit.
fn prop_rotation_param(p: &Value) -> Result<Option<f32>, BrpError> {
    if let Some(degrees) = f32_param(p, "rotation_degrees")? {
        return Ok(Some(degrees.rem_euclid(360.) / 90.));
    }
    if let Some(turns) = f32_param(p, "rotation")? {
        if (0. ..4.).contains(&turns) {
            return Ok(Some(turns));
        }
        return rotation_param(p, "rotation").map(|r| r.map(|r| r as f32));
    }
    Ok(None)
}

/// `direction: left|right` as a signed quarter turn.
fn direction_param(p: &Value) -> Result<Option<u8>, BrpError> {
    match p.get("direction").and_then(Value::as_str).map(normalize) {
        None => Ok(None),
        Some(d) if matches!(d.as_str(), "right" | "cw" | "clockwise") => Ok(Some(1)),
        Some(d) if matches!(d.as_str(), "left" | "ccw" | "counterclockwise") => Ok(Some(3)),
        Some(other) => Err(invalid(format!(
            "direction must be left or right, not {other}"
        ))),
    }
}

fn wall_style_value(v: &Value) -> Result<WallStyle, BrpError> {
    if let Some(i) = v.as_u64() {
        return WallStyle::get(i as usize).ok_or_else(|| invalid("wall style index out of range"));
    }
    let name = v
        .as_str()
        .ok_or_else(|| invalid("style must be a name or index"))?;
    let styles: Vec<WallStyle> = WallStyle::all().collect();
    lookup_name(name, &styles, |s| {
        [style_name(*s), s.label().to_string(), s.asset().to_string()]
    })
    .map(|i| styles[i])
    .ok_or_else(|| invalid(format!("Unknown wall style {name}; see editor.catalog")))
}

/// Index of the entry named `name`. Each entry's names are its id, then its
/// aliases. An exact id wins, then a normalized id (pack validation keeps those
/// unique), then the first entry with a matching normalized alias, so a later
/// entry's id is never shadowed by an earlier entry's label or model.
fn lookup_name<T>(name: &str, entries: &[T], names: impl Fn(&T) -> [String; 3]) -> Option<usize> {
    let names: Vec<_> = entries.iter().map(names).collect();
    let wanted = normalize(name);
    names
        .iter()
        .position(|n| n[0] == name)
        .or_else(|| names.iter().position(|n| normalize(&n[0]) == wanted))
        .or_else(|| {
            names
                .iter()
                .position(|n| n[1..].iter().any(|alias| normalize(alias) == wanted))
        })
}

fn stair_style_value(v: &Value) -> Result<StairStyle, BrpError> {
    if let Some(i) = v.as_u64() {
        return StairStyle::get(i as usize)
            .ok_or_else(|| invalid("stair style index out of range"));
    }
    let name = v
        .as_str()
        .ok_or_else(|| invalid("style must be a name or index"))?;
    let styles: Vec<StairStyle> = StairStyle::all().collect();
    lookup_name(name, &styles, |s| {
        let def = s.def();
        [def.id.clone(), def.label.clone(), def.asset.clone()]
    })
    .map(|i| styles[i])
    .ok_or_else(|| invalid(format!("Unknown stair style {name}; see editor.catalog")))
}

fn floor_style_value(v: &Value) -> Result<usize, BrpError> {
    if let Some(i) = v.as_u64() {
        return ((i as usize) < floors::styles().len())
            .then_some(i as usize)
            .ok_or_else(|| invalid("floor style index out of range"));
    }
    let name = v
        .as_str()
        .ok_or_else(|| invalid("style must be a name or index"))?;
    let wanted = normalize(name);
    floors::styles()
        .iter()
        .position(|s| normalize(&s.label) == wanted)
        .ok_or_else(|| invalid(format!("Unknown floor style {name}; see editor.catalog")))
}

/// A ceiling style label or index, or `none` / null for no ceiling.
fn ceiling_style_value(v: &Value) -> Result<Option<usize>, BrpError> {
    if v.is_null() {
        return Ok(None);
    }
    if let Some(i) = v.as_u64() {
        return ((i as usize) < floors::ceiling_styles().len())
            .then_some(Some(i as usize))
            .ok_or_else(|| invalid("ceiling style index out of range"));
    }
    let name = v
        .as_str()
        .ok_or_else(|| invalid("ceiling must be a name, an index or none"))?;
    let wanted = normalize(name);
    if wanted == "none" {
        return Ok(None);
    }
    floors::ceiling_styles()
        .iter()
        .position(|s| normalize(&s.label) == wanted)
        .map(Some)
        .ok_or_else(|| invalid(format!("Unknown ceiling style {name}; see editor.catalog")))
}

/// A corner name (`ne`, `se`, `sw`, `nw`, `none`) or index 0-3 (NE, SE, SW, NW).
fn corner_value(v: &Value) -> Result<Option<Corner>, BrpError> {
    if let Some(i) = v.as_u64() {
        return Corner::ALL
            .get(i as usize)
            .map(|c| Some(*c))
            .ok_or_else(|| invalid("corner index must be 0 (NE), 1 (SE), 2 (SW) or 3 (NW)"));
    }
    v.as_str()
        .and_then(Corner::parse)
        .ok_or_else(|| invalid("corner must be ne, se, sw, nw or none (north is -Z, east is +X)"))
}

fn prop_kind_value(v: &Value) -> Result<usize, BrpError> {
    if let Some(i) = v.as_u64() {
        return ((i as usize) < props::types().len())
            .then_some(i as usize)
            .ok_or_else(|| invalid("prop kind index out of range"));
    }
    let name = v
        .as_str()
        .ok_or_else(|| invalid("kind must be a name or index"))?;
    lookup_name(name, props::types(), |t| {
        [t.id.clone(), t.label.clone(), t.model().to_string()]
    })
    .ok_or_else(|| invalid(format!("Unknown prop kind {name}; see editor.catalog")))
}

fn required<'a>(p: &'a Value, key: &str) -> Result<&'a Value, BrpError> {
    p.get(key)
        .filter(|v| !v.is_null())
        .ok_or_else(|| invalid(format!("{key} is required")))
}

fn prop_index(p: &Value, editor: &Editor) -> Result<usize, BrpError> {
    let index = required(p, "index")?
        .as_u64()
        .ok_or_else(|| invalid("index must be a non-negative integer"))? as usize;
    if index >= editor.props.len() {
        return Err(invalid(format!(
            "index {index} out of range; the level has {} props",
            editor.props.len()
        )));
    }
    Ok(index)
}

// ---------------------------------------------------------------------------
// Inspection
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn state(
    _: In<Option<Value>>,
    editor: Res<Editor>,
    preset: Res<crate::lighting::Preset>,
    tool: Res<RoomTool>,
    view: Res<View>,
    play: Res<Playtest>,
    mode: Res<Mode>,
    frame: Res<FrameCount>,
    window: Query<&Window, With<PrimaryWindow>>,
) -> BrpResult {
    Ok(json!({
        "frame": frame.0,
        "headless": mode.headless,
        "window": window.single().ok().map(window_json),
        "editor": with_lighting(level_json(&editor), &preset),
        "selection": tool_json(&tool, &editor),
        "prefabs": prefabs_json(&editor),
        "view": view_json(&view),
        "playtest": play_json(&editor, &play),
    }))
}

fn catalog(_: In<Option<Value>>) -> BrpResult {
    let (t, s) = (rooms::tile(), floor_step());
    Ok(json!({
        "tile_size": t,
        "floor_step": s,
        "max_cells_per_edit": rooms::MAX_DRAG_CELLS,
        "coordinates": format!(
            "Cells are [x, z] integers on the current floor or [x, y, z]; cell [x, y, z] is centred at world ({t}x, y, {t}z). Floors are y = 0, {s}, {}, ... Rotation is 0-3 quarter turns about Y.",
            s * 2
        ),
        "sides": { "0": "-Z (north)", "1": "+X (east)", "2": "+Z (south)", "3": "-X (west)" },
        "props": props::types().iter().enumerate().map(|(i, def)| {
            let prop = Prop { free: false, scale: 1., kind: i, position: [0., 0., 0.], rotation: 0., origin: Default::default() };
            let mut entry = json!({
                "index": i,
                "kind": def.id,
                "label": def.label,
                "size": prop.bounds().map(|(min, max)| (max - min).to_array()),
                "mount": mount_json(def.mount),
            });
            if let Some(hang) = def.hang {
                entry["hang"] = json!(hang);
            }
            entry
        }).collect::<Vec<_>>(),
        "wall_styles": WallStyle::all().enumerate().map(|(i, s)| json!({
            "index": i, "name": style_name(s), "label": s.label(), "asset": s.asset(),
            "open": s.is_open(), "door": s.is_door(),
        })).collect::<Vec<_>>(),
        "floor_styles": floors::styles().iter().enumerate().map(|(i, s)| json!({
            "index": i, "label": s.label, "safe_spawn": s.safe_spawn,
            "corner": s.corner.as_ref().map(|c| json!({
                "asset": c.asset, "cuts": c.cuts.name(), "open": c.open,
            })),
        })).collect::<Vec<_>>(),
        "lighting_presets": std::iter::once("default")
            .chain(crate::pack::get().lighting_presets.keys().map(String::as_str))
            .collect::<Vec<_>>(),
        "ceiling_styles": floors::ceiling_styles().iter().enumerate().map(|(i, s)| json!({
            "index": i, "label": s.label, "asset": s.asset,
        })).collect::<Vec<_>>(),
        "corners": { "ne": "+X/-Z", "se": "+X/+Z", "sw": "-X/+Z", "nw": "-X/-Z" },
        "stair_styles": StairStyle::all().enumerate().map(|(i, s)| {
            let def = s.def();
            json!({
                "index": i, "name": def.id, "label": def.label, "asset": def.asset,
                "length": def.length, "width": def.width, "clear_sides": def.clear_sides,
                "ramp": def.ramp.is_some(),
            })
        }).collect::<Vec<_>>(),
    }))
}

// ---------------------------------------------------------------------------
// Rooms, stairs, spawn, floors, walls
// ---------------------------------------------------------------------------

fn room_create(
    In(params_in): In<Option<Value>>,
    mut editor: ResMut<Editor>,
    mut tool: ResMut<RoomTool>,
    mut dirty: ResMut<Dirty>,
) -> BrpResult {
    let p = params(params_in);
    let selection = selection_param(&p, height_param(&p, &editor)?)?;
    let (total, occupied) = selection
        .counts(&editor.rooms)
        .ok_or_else(|| rejected("Rectangle is too large or outside level bounds"))?;
    if occupied == total {
        return Err(rejected(format!(
            "All {total} cells are already room floor"
        )));
    }
    let mut cells = editor.rooms.clone();
    let mut regions = editor.regions.clone();
    rooms::edit_room(
        &mut cells,
        &mut regions,
        selection.start,
        selection.end,
        false,
    )
    .map_err(rejected)?;
    if !editor.apply_floor_action(selection, FloorAction::Create) {
        return Err(rejected("Room could not be created"));
    }
    editor.status = format!("Created room: {total} cells");
    settle_tool(&mut tool, &editor);
    dirty.0 = true;
    done(
        &editor,
        json!({ "cells": total, "selection": selection_json(selection) }),
    )
}

fn room_remove(
    In(params_in): In<Option<Value>>,
    mut editor: ResMut<Editor>,
    mut tool: ResMut<RoomTool>,
    mut dirty: ResMut<Dirty>,
) -> BrpResult {
    let p = params(params_in);
    let selection = selection_param(&p, height_param(&p, &editor)?)?;
    let (_, occupied) = selection
        .counts(&editor.rooms)
        .ok_or_else(|| rejected("Rectangle is too large or outside level bounds"))?;
    if occupied == 0 {
        return Err(rejected("No room cells inside that rectangle"));
    }
    if !editor.apply_floor_action(selection, FloorAction::Remove) {
        return Err(rejected("Cells could not be removed"));
    }
    editor.status = format!("Removed {occupied} cells");
    settle_tool(&mut tool, &editor);
    dirty.0 = true;
    done(&editor, json!({ "cells": occupied }))
}

fn stairs_add(
    In(params_in): In<Option<Value>>,
    mut editor: ResMut<Editor>,
    mut tool: ResMut<RoomTool>,
    mut dirty: ResMut<Dirty>,
) -> BrpResult {
    let p = params(params_in);
    let cell = required_cell(&p, "cell", height_param(&p, &editor)?)?;
    let rotation = rotation_param(&p, "rotation")?.unwrap_or(0);
    let style = match p.get("style").filter(|v| !v.is_null()) {
        Some(v) => stair_style_value(v)?,
        None => StairStyle::DEFAULT,
    };
    let selection = FloorSelection {
        start: cell,
        end: cell,
    };
    if editor.selected_stair(selection).is_some() {
        return Err(rejected(
            "Stairs already exist here; use stairs.rotate, stairs.style or stairs.remove",
        ));
    }
    let stair = Stair {
        style,
        ..Stair::new(cell, rotation)
    };
    let plan = editor
        .plan_stair_change(selection, Some(stair))
        .map_err(rejected)?;
    editor.remember();
    editor.restore(plan);
    editor.status = format!("Stairs added at {:?}", cell.0);
    settle_tool(&mut tool, &editor);
    dirty.0 = true;
    done(&editor, json!({ "stair": stair_json(&stair) }))
}

fn stairs_remove(
    In(params_in): In<Option<Value>>,
    mut editor: ResMut<Editor>,
    mut tool: ResMut<RoomTool>,
    mut dirty: ResMut<Dirty>,
) -> BrpResult {
    let p = params(params_in);
    let cell = required_cell(&p, "cell", height_param(&p, &editor)?)?;
    let selection = FloorSelection {
        start: cell,
        end: cell,
    };
    if editor.selected_stair(selection).is_none() {
        return Err(rejected("No stairs at that cell"));
    }
    editor
        .plan_stair_action(selection, FloorAction::Floor)
        .map_err(rejected)?;
    if !editor.apply_floor_action(selection, FloorAction::Floor) {
        return Err(rejected("Stairs could not be removed"));
    }
    editor.status = "Stairs turned back into floor".into();
    settle_tool(&mut tool, &editor);
    dirty.0 = true;
    done(&editor, json!({}))
}

fn stairs_rotate(
    In(params_in): In<Option<Value>>,
    mut editor: ResMut<Editor>,
    mut tool: ResMut<RoomTool>,
    mut dirty: ResMut<Dirty>,
) -> BrpResult {
    let p = params(params_in);
    let cell = required_cell(&p, "cell", height_param(&p, &editor)?)?;
    let selection = FloorSelection {
        start: cell,
        end: cell,
    };
    let current = editor
        .selected_stair(selection)
        .ok_or_else(|| rejected("No stairs at that cell"))?;
    let rotation = match (rotation_param(&p, "rotation")?, direction_param(&p)?) {
        (Some(absolute), _) => absolute,
        (None, Some(turn)) => (current.rotation + turn) % 4,
        (None, None) => (current.rotation + 1) % 4,
    };
    if rotation == current.rotation {
        return Err(rejected("Stairs already face that way"));
    }
    let stair = Stair {
        rotation,
        ..current
    };
    let plan = editor
        .plan_stair_change(selection, Some(stair))
        .map_err(rejected)?;
    editor.remember();
    editor.restore(plan);
    editor.status = format!("Stairs rotated to {} degrees", rotation as u32 * 90);
    settle_tool(&mut tool, &editor);
    dirty.0 = true;
    done(&editor, json!({ "stair": stair_json(&stair) }))
}

/// Change the style of the stairs on `cell`, keeping their base and rotation.
fn stairs_style(
    In(params_in): In<Option<Value>>,
    mut editor: ResMut<Editor>,
    mut tool: ResMut<RoomTool>,
    mut dirty: ResMut<Dirty>,
) -> BrpResult {
    let p = params(params_in);
    let cell = required_cell(&p, "cell", height_param(&p, &editor)?)?;
    let style = stair_style_value(required(&p, "style")?)?;
    let selection = FloorSelection {
        start: cell,
        end: cell,
    };
    let current = editor
        .selected_stair(selection)
        .ok_or_else(|| rejected("No stairs at that cell"))?;
    let plan = editor
        .plan_stair_style(selection, style)
        .map_err(rejected)?;
    editor.remember();
    editor.restore(plan);
    editor.status = format!("Stairs: {}", style.label());
    settle_tool(&mut tool, &editor);
    dirty.0 = true;
    done(
        &editor,
        json!({ "stair": stair_json(&Stair { style, ..current }) }),
    )
}

fn spawn_set(
    In(params_in): In<Option<Value>>,
    mut editor: ResMut<Editor>,
    mut dirty: ResMut<Dirty>,
) -> BrpResult {
    let p = params(params_in);
    let cell = required_cell(&p, "cell", height_param(&p, &editor)?)?;
    if !editor.rooms.contains(&cell) {
        return Err(rejected("Not a room cell"));
    }
    if !editor.valid_spawn(cell) {
        return Err(rejected(
            "Cell is not a safe spawn point: it has stairs, a prop or an unsafe floor type",
        ));
    }
    if editor.spawn == Some(cell) {
        return Err(rejected("Spawn point is already there"));
    }
    let selection = FloorSelection {
        start: cell,
        end: cell,
    };
    if !editor.apply_floor_action(selection, FloorAction::Spawn) {
        return Err(rejected("Spawn point could not be set"));
    }
    editor.status = format!("Spawn point set at {:?}", cell.0);
    dirty.0 = true;
    done(&editor, json!({ "spawn": cell_json(cell) }))
}

fn spawn_clear(
    _: In<Option<Value>>,
    mut editor: ResMut<Editor>,
    mut dirty: ResMut<Dirty>,
) -> BrpResult {
    let spawn = editor
        .spawn
        .ok_or_else(|| rejected("No spawn point is set"))?;
    let selection = FloorSelection {
        start: spawn,
        end: spawn,
    };
    if !editor.apply_floor_action(selection, FloorAction::ClearSpawn) {
        return Err(rejected("Spawn point could not be cleared"));
    }
    editor.status = "Spawn point removed".into();
    dirty.0 = true;
    done(&editor, json!({}))
}

fn floor_paint(
    In(params_in): In<Option<Value>>,
    mut editor: ResMut<Editor>,
    mut tool: ResMut<RoomTool>,
    mut dirty: ResMut<Dirty>,
) -> BrpResult {
    let p = params(params_in);
    let selection = selection_param(&p, height_param(&p, &editor)?)?;
    let style = floor_style_value(required(&p, "style")?)?;
    floors::paint(&editor.snapshot(), selection, style).map_err(rejected)?;
    if !editor.paint_floor(selection, style) {
        return Err(rejected("Floor already has that type"));
    }
    settle_tool(&mut tool, &editor);
    dirty.0 = true;
    done(
        &editor,
        json!({ "style": floors::styles()[style].label, "selection": selection_json(selection) }),
    )
}

/// Give the selected room cells a ceiling style (`style`), or none (`style:
/// "none"` or null).
fn ceiling_paint(
    In(params_in): In<Option<Value>>,
    mut editor: ResMut<Editor>,
    mut tool: ResMut<RoomTool>,
    mut dirty: ResMut<Dirty>,
) -> BrpResult {
    let p = params(params_in);
    let selection = selection_param(&p, height_param(&p, &editor)?)?;
    let style = ceiling_style_value(required(&p, "style")?)?;
    floors::paint_ceiling(&editor.snapshot(), selection, style).map_err(rejected)?;
    if !editor.paint_ceiling(selection, style) {
        return Err(rejected("Those cells already have that ceiling"));
    }
    settle_tool(&mut tool, &editor);
    dirty.0 = true;
    done(
        &editor,
        json!({
            "style": style.map(|c| floors::ceiling_styles()[c].label.as_str()),
            "selection": selection_json(selection),
        }),
    )
}

/// Set (`corner`), clear (`corner: "none"`) or cycle (no `corner`; `direction:
/// left` cycles backwards) the diagonally cut corner of one room cell.
fn floor_corner(
    In(params_in): In<Option<Value>>,
    mut editor: ResMut<Editor>,
    mut tool: ResMut<RoomTool>,
    mut dirty: ResMut<Dirty>,
) -> BrpResult {
    let p = params(params_in);
    let cell = required_cell(&p, "cell", height_param(&p, &editor)?)?;
    let backwards = direction_param(&p)? == Some(3);
    let changed = match p.get("corner").filter(|v| !v.is_null()) {
        Some(v) => {
            let corner = corner_value(v)?;
            let changed = editor.set_corner(cell, corner).map_err(rejected)?;
            if !changed {
                return Err(rejected(if corner.is_some() {
                    "Corner already set"
                } else {
                    "Cell has no cut corner"
                }));
            }
            changed
        }
        None => {
            if editor
                .stairs
                .iter()
                .any(|s| s.reserved_cells().contains(&cell))
            {
                return Err(rejected("Keep stairs and landings uncut"));
            }
            if !editor.rooms.contains(&cell) {
                return Err(rejected("Select a room cell"));
            }
            editor.cycle_corner(cell, backwards)
        }
    };
    if !changed {
        return Err(rejected(editor.status.clone()));
    }
    settle_tool(&mut tool, &editor);
    dirty.0 = true;
    let patch = editor.floors.get(&cell).copied();
    let corner = patch.and_then(|p| p.corner);
    let open = patch
        .and_then(|p| floors::corner_def(p.style))
        .is_some_and(|d| d.open && corner.is_some());
    let options: Vec<_> = floors::corner_options(&editor.snapshot(), cell)
        .into_iter()
        .map(Corner::name)
        .collect();
    done(
        &editor,
        json!({
            "cell": cell_json(cell),
            "corner": corner.map(Corner::name),
            "open": open,
            "options": options,
        }),
    )
}

fn wall_set(
    In(params_in): In<Option<Value>>,
    mut editor: ResMut<Editor>,
    mut dirty: ResMut<Dirty>,
) -> BrpResult {
    let p = params(params_in);
    let edge = edge_param(&p, height_param(&p, &editor)?)?;
    let style = wall_style_value(required(&p, "style")?)?;
    if !editor.wall_edges().contains(&edge) {
        return Err(rejected(
            "No wall at that edge; editor.state lists every wall edge",
        ));
    }
    if !editor.convert_wall(edge, style) {
        return Err(rejected("Wall already has that style"));
    }
    dirty.0 = true;
    done(&editor, json!({ "wall": edge_json(edge, style) }))
}

// ---------------------------------------------------------------------------
// Props
// ---------------------------------------------------------------------------

fn prop_place(
    In(params_in): In<Option<Value>>,
    mut editor: ResMut<Editor>,
    mut dirty: ResMut<Dirty>,
) -> BrpResult {
    let p = params(params_in);
    let kind = prop_kind_value(required(&p, "kind")?)?;
    let prop = prop_from_params(&p, &editor, kind, None)?;
    props::validate(&editor.snapshot(), &prop, None).map_err(rejected)?;
    if !editor.place_prop(prop.clone(), None) {
        return Err(rejected("Prop could not be placed"));
    }
    let index = editor.props.len() - 1;
    editor.status = format!("Placed {}", props::types()[prop.kind].label);
    dirty.0 = true;
    done(
        &editor,
        json!({ "index": index, "prop": prop_json(Some(index), &prop) }),
    )
}

fn reposition(
    p: &Value,
    editor: &mut Editor,
    tool: &mut RoomTool,
    dirty: &mut Dirty,
    default_turn: Option<u8>,
) -> BrpResult {
    let index = prop_index(p, editor)?;
    let current = editor.props[index].clone();
    let mut prop = prop_from_params(p, editor, current.kind, Some(&current))?;
    if let Some(turn) = default_turn
        && prop_rotation_param(p)?.is_none()
        && direction_param(p)?.is_none()
        && p.get("wall").is_none_or(Value::is_null)
    {
        prop.rotation = (prop.rotation + turn as f32).rem_euclid(4.);
    }
    if prop == current {
        return Err(rejected("Prop is already there"));
    }
    props::validate(&editor.snapshot(), &prop, Some(index)).map_err(rejected)?;
    if !editor.place_prop(prop.clone(), Some(index)) {
        return Err(rejected("Prop could not be moved"));
    }
    editor.status = format!("Moved {}", props::types()[prop.kind].label);
    settle_tool(tool, editor);
    dirty.0 = true;
    done(
        editor,
        json!({ "index": index, "prop": prop_json(Some(index), &prop) }),
    )
}

fn prop_move(
    In(params_in): In<Option<Value>>,
    mut editor: ResMut<Editor>,
    mut tool: ResMut<RoomTool>,
    mut dirty: ResMut<Dirty>,
) -> BrpResult {
    reposition(&params(params_in), &mut editor, &mut tool, &mut dirty, None)
}

fn prop_rotate(
    In(params_in): In<Option<Value>>,
    mut editor: ResMut<Editor>,
    mut tool: ResMut<RoomTool>,
    mut dirty: ResMut<Dirty>,
) -> BrpResult {
    reposition(
        &params(params_in),
        &mut editor,
        &mut tool,
        &mut dirty,
        Some(1),
    )
}

fn prop_remove(
    In(params_in): In<Option<Value>>,
    mut editor: ResMut<Editor>,
    mut tool: ResMut<RoomTool>,
    mut dirty: ResMut<Dirty>,
) -> BrpResult {
    let p = params(params_in);
    let index = prop_index(&p, &editor)?;
    let label = &props::types()[editor.props[index].kind].label;
    if !editor.remove_prop(index) {
        return Err(rejected("Prop could not be removed"));
    }
    editor.status = format!("Removed {label}");
    if tool.selected_prop == Some(index) || tool.moving_prop == Some(index) {
        tool.cancel_props();
    }
    settle_tool(&mut tool, &editor);
    dirty.0 = true;
    done(&editor, json!({ "index": index }))
}

/// Dry run: would this prop be accepted, and if not, why?
fn prop_check(In(params_in): In<Option<Value>>, editor: Res<Editor>) -> BrpResult {
    let p = params(params_in);
    let kind = prop_kind_value(required(&p, "kind")?)?;
    let prop = prop_from_params(&p, &editor, kind, None)?;
    let ignore = match p.get("ignore") {
        None | Some(Value::Null) => None,
        Some(_) => Some(prop_index(&json!({ "index": p["ignore"] }), &editor)?),
    };
    let result = props::validate(&editor.snapshot(), &prop, ignore);
    Ok(json!({
        "valid": result.is_ok(),
        "reason": result.err(),
        "prop": prop_json(None, &prop),
    }))
}

/// Arm free placement exactly as choosing a gallery card does.
fn prop_pick(
    In(params_in): In<Option<Value>>,
    editor: Res<Editor>,
    mut tool: ResMut<RoomTool>,
) -> BrpResult {
    let p = params(params_in);
    let kind = prop_kind_value(required(&p, "kind")?)?;
    tool.cancel_props();
    tool.placing_prop = Some(kind);
    tool.prop_rotation = prop_rotation_param(&p)?.unwrap_or(0.);
    tool.prop_scale = f32_param(&p, "scale")?.unwrap_or(1.);
    tool.selected_floor = None;
    tool.selected_wall = None;
    tool.drag = None;
    Ok(tool_json(&tool, &editor))
}

fn prop_cancel(_: In<Option<Value>>, editor: Res<Editor>, mut tool: ResMut<RoomTool>) -> BrpResult {
    tool.cancel_props();
    Ok(tool_json(&tool, &editor))
}

// ---------------------------------------------------------------------------
// Editor state
// ---------------------------------------------------------------------------

fn undo(
    _: In<Option<Value>>,
    mut editor: ResMut<Editor>,
    mut tool: ResMut<RoomTool>,
    mut dirty: ResMut<Dirty>,
) -> BrpResult {
    let snapshot = editor
        .undo
        .pop()
        .ok_or_else(|| rejected("Nothing to undo"))?;
    editor.restore(snapshot);
    tool.cancel_props();
    tool.drag = None;
    editor.status = "Undone".into();
    dirty.0 = true;
    done(&editor, json!({}))
}

fn height_set(
    In(params_in): In<Option<Value>>,
    mut editor: ResMut<Editor>,
    mut tool: ResMut<RoomTool>,
) -> BrpResult {
    let p = params(params_in);
    let height = match (i32_param(&p, "height")?, i32_param(&p, "level")?) {
        (Some(height), _) => height,
        (None, Some(level)) if (1..=9).contains(&level) => (level - 1) * floor_step(),
        (None, Some(_)) => return Err(invalid("level must be 1-9")),
        (None, None) => return Err(invalid("height or level is required")),
    };
    if !valid_height(height) || height.abs() > 2000 {
        return Err(invalid(format!(
            "height must be a multiple of {} within level bounds",
            floor_step()
        )));
    }
    editor.height = height;
    tool.drag = None;
    tool.selected_wall = None;
    tool.selected_floor = None;
    tool.cancel_props();
    Ok(json!({ "height": height, "level": height / floor_step() + 1 }))
}

fn show_all(
    In(params_in): In<Option<Value>>,
    editor: Res<Editor>,
    mut tool: ResMut<RoomTool>,
) -> BrpResult {
    let p = params(params_in);
    tool.show_all = match p.get("enabled") {
        None | Some(Value::Null) => !tool.show_all,
        Some(v) => v
            .as_bool()
            .ok_or_else(|| invalid("enabled must be a boolean"))?,
    };
    Ok(tool_json(&tool, &editor))
}

/// Show ceilings in the orbit camera too (`enabled`), or toggle them.
fn show_ceilings(
    In(params_in): In<Option<Value>>,
    editor: Res<Editor>,
    mut tool: ResMut<RoomTool>,
) -> BrpResult {
    let p = params(params_in);
    tool.show_ceilings = match p.get("enabled") {
        None | Some(Value::Null) => !tool.show_ceilings,
        Some(v) => v
            .as_bool()
            .ok_or_else(|| invalid("enabled must be a boolean"))?,
    };
    Ok(tool_json(&tool, &editor))
}

/// Use the pack's lighting preset `preset` ("default" or null for its own
/// `lighting`).
fn lighting(
    In(params_in): In<Option<Value>>,
    mut preset: ResMut<crate::lighting::Preset>,
) -> BrpResult {
    let p = params(params_in);
    let next = lighting_value(p.get("preset").unwrap_or(&Value::Null))?;
    preset.set_if_neq(crate::lighting::Preset(next));
    Ok(json!({ "lighting": preset.0 }))
}

/// A lighting preset name; "default" or null is the pack's own `lighting`.
fn lighting_value(v: &Value) -> Result<Option<String>, BrpError> {
    if v.is_null() {
        return Ok(None);
    }
    let name = v
        .as_str()
        .ok_or_else(|| invalid("preset must be a name or null"))?;
    if normalize(name) == "default" {
        return Ok(None);
    }
    crate::pack::get()
        .lighting_name(name)
        .map(|n| Some(n.to_string()))
        .ok_or_else(|| {
            invalid(format!(
                "Unknown lighting preset {name}; see editor.catalog"
            ))
        })
}

/// Show or hide the editor overlays (grid, gizmos, help text) for clean captures.
fn overlays(In(params_in): In<Option<Value>>, mut overlays: ResMut<Overlays>) -> BrpResult {
    let p = params(params_in);
    overlays.0 = match p.get("enabled") {
        None | Some(Value::Null) => !overlays.0,
        Some(v) => v
            .as_bool()
            .ok_or_else(|| invalid("enabled must be a boolean"))?,
    };
    Ok(json!({ "enabled": overlays.0 }))
}

/// Mirror a click: select a floor rectangle, a wall edge or a prop, or clear.
fn select(
    In(params_in): In<Option<Value>>,
    editor: Res<Editor>,
    mut tool: ResMut<RoomTool>,
) -> BrpResult {
    let p = params(params_in);
    let height = height_param(&p, &editor)?;
    if let Some(floor) = p.get("floor").filter(|v| !v.is_null()) {
        let selection = selection_param(floor, height)?;
        tool.drag = None;
        tool.selected_wall = None;
        tool.cancel_props();
        tool.selected_floor = Some(selection);
    } else if let Some(wall) = p.get("wall").filter(|v| !v.is_null()) {
        let edge = edge_param(wall, height)?;
        if !editor.wall_edges().contains(&edge) {
            return Err(rejected("No wall at that edge"));
        }
        let current = editor.walls.get(&edge).copied().unwrap_or(WallStyle::PLAIN);
        tool.drag = None;
        tool.selected_floor = None;
        tool.cancel_props();
        tool.selected_wall = Some(edge);
        tool.wall_page = current.0 as usize / OPTIONS_PER_PAGE;
    } else if let Some(prop) = p.get("prop").filter(|v| !v.is_null()) {
        let index = prop_index(&json!({ "index": prop }), &editor)?;
        tool.drag = None;
        tool.selected_floor = None;
        tool.selected_wall = None;
        tool.cancel_props();
        tool.selected_prop = Some(index);
    } else {
        tool.drag = None;
        tool.selected_wall = None;
        tool.selected_floor = None;
        tool.cancel_props();
    }
    Ok(tool_json(&tool, &editor))
}

/// Decode and validate a whole level in the `editor.state` format.
fn parse_level(v: &Value) -> Result<Snapshot, BrpError> {
    let list = |key: &str| -> Result<Vec<Value>, BrpError> {
        match v.get(key) {
            None | Some(Value::Null) => Ok(vec![]),
            Some(Value::Array(items)) => Ok(items.clone()),
            Some(_) => Err(invalid(format!("{key} must be an array"))),
        }
    };
    let mut rooms = BTreeSet::new();
    for item in list("rooms")? {
        rooms.insert(cell_value(&item, 0)?);
    }
    let mut regions: rooms::Regions = vec![];
    for region in list("regions")? {
        let Value::Array(items) = region else {
            return Err(invalid("regions must be arrays of cells"));
        };
        let mut cells = BTreeSet::new();
        for item in items {
            cells.insert(cell_value(&item, 0)?);
        }
        if !cells.is_empty() {
            regions.push(cells);
        }
    }
    if !regions.is_empty() {
        let mut seen = BTreeSet::new();
        let partition = regions
            .iter()
            .all(|r| r.iter().all(|c| rooms.contains(c) && seen.insert(*c)))
            && seen == rooms;
        if !partition {
            return Err(invalid(
                "regions must split the room cells into disjoint groups covering every cell",
            ));
        }
    }
    let mut cells = rooms.clone();
    let mut stairs = BTreeSet::new();
    for item in list("stairs")? {
        let style = match item.get("style").filter(|v| !v.is_null()) {
            Some(v) => stair_style_value(v)?,
            None => StairStyle::DEFAULT,
        };
        let stair = Stair {
            style,
            ..Stair::new(
                required_cell(&item, "base", 0)?,
                rotation_param(&item, "rotation")?.unwrap_or(0),
            )
        };
        rooms::add_stair(&mut cells, &mut stairs, stair, &mut regions)
            .map_err(|e| invalid(format!("stair at {:?}: {e}", stair.base.0)))?;
    }
    if cells != rooms {
        let missing: Vec<_> = cells.difference(&rooms).map(|c| c.0).collect();
        return Err(invalid(format!(
            "stairs need their landing cells in rooms; missing {missing:?}"
        )));
    }
    let mut floor_overrides = floors::Overrides::new();
    for item in list("floors")? {
        let style = floor_style_value(required(&item, "style")?)?;
        let cell = required_cell(&item, "cell", 0)?;
        let corner = match item.get("corner").filter(|v| !v.is_null()) {
            Some(v) => corner_value(v)?,
            None => None,
        };
        if let Some(corner) = corner {
            floors::corner_allowed_in(&rooms, &stairs, cell, corner, style).map_err(|e| {
                invalid(format!("floor corner at {:?} is not allowed: {e}", cell.0))
            })?;
        }
        let ceiling = match item.get("ceiling") {
            Some(v) => ceiling_style_value(v)?,
            None => None,
        };
        floors::set(
            &mut floor_overrides,
            cell,
            floors::Patch {
                style,
                corner,
                ceiling,
            },
        );
    }
    floors::prune(&mut floor_overrides, &rooms, &stairs);
    let mut walls = WallOverrides::new();
    for item in list("walls")? {
        let style = wall_style_value(required(&item, "style")?)?;
        if style != WallStyle::PLAIN {
            walls.insert(edge_param(&item, 0)?, style);
        }
    }
    rooms::prune_connections(
        &rooms,
        &mut walls,
        &mut stairs,
        &regions,
        &floors::open_edges(&floor_overrides),
    );
    let mut level = Snapshot {
        layers: Default::default(),
        spawn: None,
        rooms,
        regions,
        walls,
        stairs,
        floors: floor_overrides,
        props: vec![],
    };
    for (i, item) in list("props")?.into_iter().enumerate() {
        let prop = Prop {
            origin: Default::default(),
            free: bool_param(&item, "free")?.unwrap_or(false),
            scale: f32_param(&item, "scale")?.unwrap_or(1.),
            kind: prop_kind_value(required(&item, "kind")?)?,
            position: position_param(&item, "position", 0)?
                .ok_or_else(|| invalid(format!("prop {i}: position is required")))?,
            rotation: prop_rotation_param(&item)?.unwrap_or(0.),
        };
        props::validate(&level, &prop, None)
            .map_err(|e| invalid(format!("prop {i} ({}): {e}", props::types()[prop.kind].id)))?;
        level.props.push(prop);
    }
    if let Some(spawn) = cell_param(v, "spawn", 0)? {
        let safe = level.rooms.contains(&spawn)
            && floors::safe_spawn(&level.floors, spawn)
            && !props::blocks_spawn(&level.props, spawn)
            && !level.stairs.iter().any(|s| s.blocks(spawn));
        if !safe {
            return Err(invalid("spawn is not on a safe room cell"));
        }
        level.spawn = Some(spawn);
    }
    Ok(level)
}

fn level_import(
    In(params_in): In<Option<Value>>,
    mut editor: ResMut<Editor>,
    mut preset: ResMut<crate::lighting::Preset>,
    mut tool: ResMut<RoomTool>,
    mut dirty: ResMut<Dirty>,
) -> BrpResult {
    let p = params(params_in);
    let source = p.get("level").filter(|v| v.is_object()).unwrap_or(&p);
    let mut level = parse_level(source)?;
    // The imported level is all the level's own content; the prefab library stays.
    level.layers = std::sync::Arc::new(editor.layers.library());
    let height = i32_param(source, "height")?;
    let lighting = lighting_value(source.get("lighting").unwrap_or(&Value::Null))?;
    preset.set_if_neq(crate::lighting::Preset(lighting));
    editor.remember();
    editor.editing = None;
    editor.restore(level);
    if let Some(height) = height.filter(|h| valid_height(*h) && h.abs() <= 2000) {
        editor.height = height;
    }
    editor.status = "Level imported".into();
    tool.drag = None;
    tool.selected_wall = None;
    tool.selected_floor = None;
    tool.cancel_props();
    dirty.0 = true;
    done(
        &editor,
        json!({
            "rooms": editor.rooms.len(),
            "stairs": editor.stairs.len(),
            "props": editor.props.len(),
            "walls": editor.walls.len(),
        }),
    )
}

fn level_clear(
    _: In<Option<Value>>,
    mut editor: ResMut<Editor>,
    mut tool: ResMut<RoomTool>,
    mut dirty: ResMut<Dirty>,
) -> BrpResult {
    if editor.rooms.is_empty() && editor.props.is_empty() && editor.spawn.is_none() {
        return Err(rejected("Level is already empty"));
    }
    editor.remember();
    let library = std::sync::Arc::new(editor.layers.library());
    editor.editing = None;
    editor.restore(Snapshot {
        layers: library,
        spawn: None,
        rooms: BTreeSet::new(),
        regions: vec![],
        walls: WallOverrides::new(),
        stairs: BTreeSet::new(),
        floors: floors::Overrides::new(),
        props: vec![],
    });
    editor.status = "Level cleared".into();
    tool.drag = None;
    tool.selected_wall = None;
    tool.selected_floor = None;
    tool.cancel_props();
    dirty.0 = true;
    done(&editor, json!({}))
}

// ---------------------------------------------------------------------------
// Camera
// ---------------------------------------------------------------------------

fn view_get(_: In<Option<Value>>, view: Res<View>) -> BrpResult {
    Ok(view_json(&view))
}

/// Orbit camera: `target`, `yaw`, `distance`. Free camera: `position` plus
/// `yaw`/`pitch` or a `look_at` point. `free: false` returns to the orbit.
fn view_set(
    In(params_in): In<Option<Value>>,
    mut view: ResMut<View>,
    camera: Query<&Transform, With<EditorCamera>>,
) -> BrpResult {
    let p = params(params_in);
    if p.get("free").and_then(Value::as_bool) == Some(false) {
        view.free = None;
    }
    let position = position_param(&p, "position", 0)?;
    let look_at = position_param(&p, "look_at", 0)?;
    let wants_free = position.is_some()
        || look_at.is_some()
        || p.get("pitch").is_some_and(|v| !v.is_null())
        || p.get("fov").is_some_and(|v| !v.is_null())
        || p.get("free").and_then(Value::as_bool) == Some(true);
    if wants_free {
        let mut free = view.free.unwrap_or_else(|| {
            camera
                .single()
                .map(FreeCamera::from_transform)
                .unwrap_or(FreeCamera {
                    position: Vec3::new(24., 30., 24.),
                    yaw: 0.,
                    pitch: 0.,
                    fov: DEFAULT_FOV,
                })
        });
        if let Some(position) = position {
            free.position = Vec3::from_array(position);
        }
        if let Some(target) = look_at {
            free = FreeCamera {
                fov: free.fov,
                ..FreeCamera::looking_at(free.position, Vec3::from_array(target))
            };
        }
        if let Some(fov) = f32_param(&p, "fov")? {
            if !(1. ..=120.).contains(&fov) {
                return Err(invalid("fov must be between 1 and 120 degrees"));
            }
            free.fov = fov;
        }
        if let Some(yaw) = f32_param(&p, "yaw")? {
            free.yaw = yaw;
        }
        if let Some(pitch) = f32_param(&p, "pitch")? {
            free.pitch = pitch.clamp(-1.55, 1.55);
        }
        view.free = Some(free);
        return Ok(view_json(&view));
    }
    if let Some(target) = position_param(&p, "target", view.target.y as i32)? {
        view.target = Vec3::from_array(target);
    }
    if let Some(yaw) = f32_param(&p, "yaw")? {
        view.yaw = yaw;
    }
    if let Some(distance) = f32_param(&p, "distance")? {
        view.distance = distance.clamp(8., 150.);
    }
    Ok(view_json(&view))
}

fn view_reset(_: In<Option<Value>>, mut view: ResMut<View>) -> BrpResult {
    *view = View::default();
    Ok(view_json(&view))
}

// ---------------------------------------------------------------------------
// Prefabs
// ---------------------------------------------------------------------------

fn override_json(key: prefabs::Key, value: Option<&prefabs::Value>) -> Value {
    use prefabs::{Key, Value as V};
    match (key, value) {
        (Key::Cell(c), v) => {
            json!({ "kind": "cell", "cell": cell_json(c), "removed": v.is_none() })
        }
        (Key::Wall(e), v) => {
            let style = match v {
                Some(V::Wall(s)) => *s,
                _ => WallStyle::PLAIN,
            };
            json!({ "kind": "wall", "wall": edge_json(e, style) })
        }
        (Key::Floor(c), v) => json!({
            "kind": "floor",
            "cell": cell_json(c),
            "style": match v {
                Some(V::Floor(p)) => floors::styles()[p.style].label.as_str(),
                _ => floors::styles()[0].label.as_str(),
            },
            "corner": match v {
                Some(V::Floor(p)) => p.corner.map(|c| c.name()),
                _ => None,
            },
        }),
        (Key::Stair(c), v) => json!({
            "kind": "stair",
            "cell": cell_json(c),
            "stair": match v {
                Some(V::Stair(s)) => stair_json(s),
                _ => Value::Null,
            },
        }),
        (Key::Prop(id), v) => json!({
            "kind": "prop",
            "id": id,
            "prop": match v {
                Some(V::Prop(p)) => prop_json(None, p),
                _ => Value::Null,
            },
        }),
    }
}

fn prefabs_json(editor: &Editor) -> Value {
    let layers = &editor.layers;
    json!({
        "editing": editor.editing.filter(|i| layers.instances.contains_key(i)),
        "prefabs": layers.prefabs.iter().map(|(id, p)| json!({
            "id": id,
            "name": p.name,
            "cells": p.content.keys().filter(|k| matches!(k, prefabs::Key::Cell(_))).count(),
            "props": p.content.keys().filter(|k| matches!(k, prefabs::Key::Prop(_))).count(),
            "instances": layers.instances.iter().filter(|(_, i)| i.prefab == *id).map(|(id, _)| id).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "instances": layers.instances.iter().map(|(id, i)| json!({
            "id": id,
            "prefab": i.prefab,
            "name": editor.prefab_name(i.prefab),
            "offset": cell_json(i.place.offset),
            "rotation": i.place.turns,
            "cells": editor.instance_cells(*id).len(),
            "overrides": layers.overrides(*id).iter().map(|(k, v)| override_json(*k, v.as_ref())).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
    })
}

/// `prefab`: an id or a name.
fn prefab_param(p: &Value, editor: &Editor) -> Result<u32, BrpError> {
    let v = required(p, "prefab")?;
    let name = match v {
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.clone(),
        _ => return Err(invalid("prefab must be an id or a name")),
    };
    editor.find_prefab(&name).ok_or_else(|| {
        invalid(format!(
            "Unknown prefab {name}; editor.prefab.list lists them"
        ))
    })
}

/// `instance` (an id) or `cell` (any cell of the instance).
fn instance_param(p: &Value, editor: &Editor) -> Result<u32, BrpError> {
    if let Some(id) = p.get("instance").filter(|v| !v.is_null()) {
        let id = id
            .as_u64()
            .and_then(|id| u32::try_from(id).ok())
            .ok_or_else(|| invalid("instance must be an id"))?;
        return editor
            .layers
            .instances
            .contains_key(&id)
            .then_some(id)
            .ok_or_else(|| invalid(format!("Unknown instance {id}")));
    }
    let cell = required_cell(p, "cell", height_param(p, editor)?)?;
    editor
        .instance_at(cell)
        .ok_or_else(|| rejected("That cell is not part of a prefab instance"))
}

fn place_param(p: &Value, editor: &Editor, key: &str) -> Result<prefabs::Place, BrpError> {
    Ok(prefabs::Place {
        offset: required_cell(p, key, height_param(p, editor)?)?,
        turns: rotation_param(p, "rotation")?.unwrap_or(0),
    })
}

/// The override keys `wall`, `floor` (a cell: its room cell, floor and stair)
/// and `prop` (an index) name; none means every override.
fn override_keys(p: &Value, editor: &Editor) -> Result<Vec<prefabs::Key>, BrpError> {
    use prefabs::Key;
    let height = height_param(p, editor)?;
    let mut keys = vec![];
    if let Some(wall) = p.get("wall").filter(|v| !v.is_null()) {
        keys.push(Key::Wall(edge_param(wall, height)?));
    }
    if let Some(cell) = cell_param(p, "floor", height)? {
        keys.extend([Key::Cell(cell), Key::Floor(cell), Key::Stair(cell)]);
    }
    if let Some(prop) = p.get("prop").filter(|v| !v.is_null()) {
        let index = prop_index(&json!({ "index": prop }), editor)?;
        let key = editor.props[index]
            .origin
            .0
            .ok_or_else(|| rejected("That prop is not part of a prefab instance"))?;
        keys.push(Key::Prop(key.id));
    }
    Ok(keys)
}

/// The instance named by `instance`/`cell`, or else the one overriding `keys`.
fn overriding_instance(p: &Value, editor: &Editor, keys: &[prefabs::Key]) -> Result<u32, BrpError> {
    if p.get("instance").is_some_and(|v| !v.is_null())
        || p.get("cell").is_some_and(|v| !v.is_null())
    {
        return instance_param(p, editor);
    }
    if keys.is_empty() {
        return Err(invalid("instance or cell is required"));
    }
    editor
        .layers
        .overriding(keys)
        .map(|(id, _)| id)
        .ok_or_else(|| rejected("No instance overrides that"))
}

/// Runs a layer change after flushing pending edits, the way the panel does.
fn prefab_change<T>(
    editor: &mut Editor,
    tool: &mut RoomTool,
    dirty: &mut Dirty,
    change: impl FnOnce(&mut Editor) -> Result<T, String>,
) -> Result<T, BrpError> {
    let out = change(editor).map_err(rejected)?;
    settle_tool(tool, editor);
    dirty.0 = true;
    Ok(out)
}

fn prefab_list(_: In<Option<Value>>, mut editor: ResMut<Editor>) -> BrpResult {
    editor.sync();
    Ok(prefabs_json(&editor))
}

fn prefab_create(
    In(params_in): In<Option<Value>>,
    mut editor: ResMut<Editor>,
    mut tool: ResMut<RoomTool>,
    mut dirty: ResMut<Dirty>,
) -> BrpResult {
    let p = params(params_in);
    let selection = selection_param(&p, height_param(&p, &editor)?)?;
    let name = p.get("name").and_then(Value::as_str).map(str::to_string);
    let cells = selection.cells().unwrap_or_default();
    let prefab = prefab_change(&mut editor, &mut tool, &mut dirty, |e| {
        e.make_prefab(&cells, name.as_deref())
    })?;
    let instance = editor
        .layers
        .instances
        .iter()
        .find(|(_, i)| i.prefab == prefab)
        .map(|(id, _)| *id);
    editor.status = format!("Made prefab {}", editor.prefab_name(prefab));
    done(
        &editor,
        json!({ "prefab": prefab, "instance": instance, "prefabs": prefabs_json(&editor) }),
    )
}

fn prefab_place(
    In(params_in): In<Option<Value>>,
    mut editor: ResMut<Editor>,
    mut tool: ResMut<RoomTool>,
    mut dirty: ResMut<Dirty>,
) -> BrpResult {
    let p = params(params_in);
    let prefab = prefab_param(&p, &editor)?;
    let place = place_param(&p, &editor, "cell")?;
    let instance = prefab_change(&mut editor, &mut tool, &mut dirty, |e| {
        e.place_prefab(prefab, place)
    })?;
    editor.status = format!("Placed {}", editor.prefab_name(prefab));
    done(
        &editor,
        json!({ "instance": instance, "cells": editor.instance_cells(instance).iter().map(|c| cell_json(*c)).collect::<Vec<_>>() }),
    )
}

fn prefab_check(In(params_in): In<Option<Value>>, editor: Res<Editor>) -> BrpResult {
    let p = params(params_in);
    let prefab = prefab_param(&p, &editor)?;
    let place = place_param(&p, &editor, "cell")?;
    let (cells, fits) = editor.prefab_preview(prefab, place);
    Ok(json!({
        "fits": fits.is_ok(),
        "reason": fits.err(),
        "cells": cells.iter().map(|c| cell_json(*c)).collect::<Vec<_>>(),
    }))
}

/// Starts placing a prefab with the mouse, as clicking it in the panel does;
/// `prefab: null` stops.
fn prefab_pick(
    In(params_in): In<Option<Value>>,
    editor: Res<Editor>,
    mut tool: ResMut<RoomTool>,
) -> BrpResult {
    let p = params(params_in);
    let prefab = match p.get("prefab") {
        None | Some(Value::Null) => None,
        Some(_) => Some(prefab_param(&p, &editor)?),
    };
    tool.cancel_props();
    tool.placing_prefab = prefab;
    tool.prefab_turns = rotation_param(&p, "rotation")?.unwrap_or(0);
    tool.selected_floor = None;
    tool.selected_wall = None;
    tool.drag = None;
    Ok(json!({ "placing": tool.placing_prefab, "rotation": tool.prefab_turns }))
}

fn prefab_rename(
    In(params_in): In<Option<Value>>,
    mut editor: ResMut<Editor>,
    mut tool: ResMut<RoomTool>,
    mut dirty: ResMut<Dirty>,
) -> BrpResult {
    let p = params(params_in);
    let prefab = prefab_param(&p, &editor)?;
    let name = required(&p, "name")?
        .as_str()
        .ok_or_else(|| invalid("name must be a string"))?
        .to_string();
    prefab_change(&mut editor, &mut tool, &mut dirty, |e| {
        e.rename_prefab(prefab, &name)
    })?;
    editor.status = format!("Renamed prefab to {name}");
    done(&editor, json!({ "prefab": prefab, "name": name }))
}

fn prefab_delete(
    In(params_in): In<Option<Value>>,
    mut editor: ResMut<Editor>,
    mut tool: ResMut<RoomTool>,
    mut dirty: ResMut<Dirty>,
) -> BrpResult {
    let p = params(params_in);
    let prefab = prefab_param(&p, &editor)?;
    if tool.placing_prefab == Some(prefab) {
        tool.placing_prefab = None;
    }
    prefab_change(&mut editor, &mut tool, &mut dirty, |e| {
        e.delete_prefab(prefab)
    })?;
    editor.status = "Prefab deleted".into();
    done(&editor, json!({ "prefab": prefab }))
}

fn instance_edit(In(params_in): In<Option<Value>>, mut editor: ResMut<Editor>) -> BrpResult {
    let p = params(params_in);
    let id = instance_param(&p, &editor)?;
    editor.edit_prefab(Some(id)).map_err(rejected)?;
    done(&editor, json!({ "editing": id }))
}

fn instance_done(_: In<Option<Value>>, mut editor: ResMut<Editor>) -> BrpResult {
    editor.edit_prefab(None).map_err(rejected)?;
    done(&editor, json!({ "editing": Value::Null }))
}

fn instance_revert(
    In(params_in): In<Option<Value>>,
    mut editor: ResMut<Editor>,
    mut tool: ResMut<RoomTool>,
    mut dirty: ResMut<Dirty>,
) -> BrpResult {
    let p = params(params_in);
    let keys = override_keys(&p, &editor)?;
    let id = overriding_instance(&p, &editor, &keys)?;
    let count = prefab_change(&mut editor, &mut tool, &mut dirty, |e| {
        e.revert_overrides(id, &keys)
    })?;
    editor.status = format!("Reverted {count} override(s)");
    done(&editor, json!({ "instance": id, "reverted": count }))
}

fn instance_apply(
    In(params_in): In<Option<Value>>,
    mut editor: ResMut<Editor>,
    mut tool: ResMut<RoomTool>,
    mut dirty: ResMut<Dirty>,
) -> BrpResult {
    let p = params(params_in);
    let keys = override_keys(&p, &editor)?;
    let id = overriding_instance(&p, &editor, &keys)?;
    let count = prefab_change(&mut editor, &mut tool, &mut dirty, |e| {
        e.apply_overrides(id, &keys)
    })?;
    editor.status = format!("Applied {count} override(s) to the prefab");
    done(&editor, json!({ "instance": id, "applied": count }))
}

fn instance_move(
    In(params_in): In<Option<Value>>,
    mut editor: ResMut<Editor>,
    mut tool: ResMut<RoomTool>,
    mut dirty: ResMut<Dirty>,
) -> BrpResult {
    let p = params(params_in);
    let id = instance_param(&p, &editor)?;
    let mut place = editor.layers.instances[&id].place;
    if p.get("to").is_some_and(|v| !v.is_null()) {
        place.offset = place_param(&p, &editor, "to")?.offset;
    }
    if let Some(turns) = rotation_param(&p, "rotation")? {
        place.turns = turns;
    }
    prefab_change(&mut editor, &mut tool, &mut dirty, |e| {
        e.move_instance(id, place)
    })?;
    editor.status = "Moved instance".into();
    done(
        &editor,
        json!({ "instance": id, "offset": cell_json(place.offset), "rotation": place.turns }),
    )
}

fn instance_unpack(
    In(params_in): In<Option<Value>>,
    mut editor: ResMut<Editor>,
    mut tool: ResMut<RoomTool>,
    mut dirty: ResMut<Dirty>,
) -> BrpResult {
    let p = params(params_in);
    let id = instance_param(&p, &editor)?;
    prefab_change(&mut editor, &mut tool, &mut dirty, |e| {
        e.unpack_instance(id)
    })?;
    editor.status = "Unpacked instance into the level".into();
    done(&editor, json!({ "instance": id }))
}

fn instance_remove(
    In(params_in): In<Option<Value>>,
    mut editor: ResMut<Editor>,
    mut tool: ResMut<RoomTool>,
    mut dirty: ResMut<Dirty>,
) -> BrpResult {
    let p = params(params_in);
    let id = instance_param(&p, &editor)?;
    prefab_change(&mut editor, &mut tool, &mut dirty, |e| {
        e.remove_instance(id)
    })?;
    tool.selected_floor = None;
    tool.selected_wall = None;
    editor.status = "Removed instance".into();
    done(&editor, json!({ "instance": id }))
}

// ---------------------------------------------------------------------------
// Playtest
// ---------------------------------------------------------------------------

fn play_start(
    _: In<Option<Value>>,
    editor: Res<Editor>,
    view: Res<View>,
    mut tool: ResMut<RoomTool>,
    mut play: ResMut<Playtest>,
    mut engine: NonSendMut<PhysicsEngine>,
    mut cursor: Query<&mut CursorOptions, With<PrimaryWindow>>,
) -> BrpResult {
    if play.active {
        return Err(rejected("Playtest is already running"));
    }
    let mut cursor = cursor
        .single_mut()
        .map_err(|_| internal("No primary window"))?;
    playtest::start(
        &editor,
        &view,
        &mut tool,
        &mut play,
        &mut engine,
        &mut cursor,
    )
    .map_err(rejected)?;
    Ok(play_json(&editor, &play))
}

fn play_stop(
    _: In<Option<Value>>,
    editor: Res<Editor>,
    mut play: ResMut<Playtest>,
    mut engine: NonSendMut<PhysicsEngine>,
    mut cursor: Query<&mut CursorOptions, With<PrimaryWindow>>,
) -> BrpResult {
    if !play.active {
        return Err(rejected("Playtest is not running"));
    }
    let mut cursor = cursor
        .single_mut()
        .map_err(|_| internal("No primary window"))?;
    playtest::stop(&mut play, &mut engine, &mut cursor);
    Ok(play_json(&editor, &play))
}

fn play_state(_: In<Option<Value>>, editor: Res<Editor>, play: Res<Playtest>) -> BrpResult {
    Ok(play_json(&editor, &play))
}

fn active(play: &Playtest) -> Result<(), BrpError> {
    if play.active {
        Ok(())
    } else {
        Err(rejected("Playtest is not running; call play.start first"))
    }
}

/// Set the view direction in radians; `relative: true` adds to the current one.
fn play_look(
    In(params_in): In<Option<Value>>,
    editor: Res<Editor>,
    mut play: ResMut<Playtest>,
) -> BrpResult {
    active(&play)?;
    let p = params(params_in);
    let relative = p.get("relative").and_then(Value::as_bool).unwrap_or(false);
    if let Some(yaw) = f32_param(&p, "yaw")? {
        play.yaw = if relative { play.yaw + yaw } else { yaw };
    }
    if let Some(pitch) = f32_param(&p, "pitch")? {
        play.pitch = if relative { play.pitch + pitch } else { pitch }.clamp(-1.5, 1.5);
    }
    Ok(play_json(&editor, &play))
}

/// Hold movement keys for a number of frames, exactly as a player would.
fn play_move(
    In(params_in): In<Option<Value>>,
    play: Res<Playtest>,
    mut queue: ResMut<super::InputQueue>,
) -> BrpResult {
    active(&play)?;
    let p = params(params_in);
    let directions: Vec<String> = match p.get("direction") {
        Some(Value::String(s)) => vec![s.clone()],
        Some(Value::Array(items)) => items
            .iter()
            .map(|v| {
                v.as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| invalid("direction entries must be strings"))
            })
            .collect::<Result<_, _>>()?,
        None | Some(Value::Null) => vec!["forward".into()],
        Some(_) => return Err(invalid("direction must be a string or array")),
    };
    let mut keys = vec![];
    for direction in &directions {
        keys.push(match normalize(direction).as_str() {
            "forward" | "w" | "ahead" => KeyCode::KeyW,
            "back" | "backward" | "backwards" | "s" => KeyCode::KeyS,
            "left" | "a" => KeyCode::KeyA,
            "right" | "d" => KeyCode::KeyD,
            other => {
                return Err(invalid(format!(
                    "direction must be forward, back, left or right, not {other}"
                )));
            }
        });
    }
    if p.get("sprint").and_then(Value::as_bool) == Some(true) {
        keys.push(KeyCode::ShiftLeft);
    }
    let frames = u32_param(&p, "frames")?.unwrap_or(30);
    let last = hold_keys(&mut queue, &keys, frames);
    if p.get("jump").and_then(Value::as_bool) == Some(true) {
        hold_keys(&mut queue, &[KeyCode::Space], 1);
    }
    Ok(json!({ "queued": true, "frames": frames, "input_frame": last }))
}

fn play_jump(_: In<Option<Value>>, editor: Res<Editor>, mut play: ResMut<Playtest>) -> BrpResult {
    active(&play)?;
    playtest::jump(&mut play);
    Ok(play_json(&editor, &play))
}

fn play_respawn(
    _: In<Option<Value>>,
    editor: Res<Editor>,
    mut play: ResMut<Playtest>,
) -> BrpResult {
    active(&play)?;
    playtest::respawn(&mut play);
    Ok(play_json(&editor, &play))
}

/// Open or close the door in front of the character, like pressing E.
fn play_interact(
    _: In<Option<Value>>,
    editor: Res<Editor>,
    mut play: ResMut<Playtest>,
    mut engine: NonSendMut<PhysicsEngine>,
) -> BrpResult {
    active(&play)?;
    let door = playtest::toggle_door(&editor, &mut play, &mut engine);
    Ok(json!({
        "door": door.map(|e| door_json(&editor, e)),
        "open": door.is_some_and(|e| play.open_doors.contains(&e)),
        "playtest": play_json(&editor, &play),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn editor() -> Editor {
        Editor {
            layers: Default::default(),
            editing: None,
            height: 0,
            spawn: None,
            undo: vec![],
            rooms: BTreeSet::new(),
            regions: vec![],
            walls: WallOverrides::new(),
            stairs: BTreeSet::new(),
            floors: floors::Overrides::new(),
            props: vec![],
            status: String::new(),
        }
    }

    #[test]
    fn prop_transform_parameters_and_saved_levels_round_trip() {
        let mut e = crate::golden::busy_editor();
        e.props.clear();
        let prop = Prop {
            origin: Default::default(),
            free: false,
            kind: props::kind("chest"),
            position: [0., 0., 0.],
            rotation: 23.75 / 90.,
            scale: 0.65,
        };
        let params = json!({ "position": prop.position, "rotation_degrees": 23.75, "scale": 0.65 });
        assert_eq!(
            prop_from_params(&params, &e, prop.kind, None).unwrap(),
            prop
        );
        assert!(e.place_prop(prop.clone(), None));
        let saved = level_json(&e);
        assert_eq!(parse_level(&saved).unwrap(), e.snapshot());
        let mut legacy = saved;
        let object = legacy["props"][0].as_object_mut().unwrap();
        object.remove("scale");
        object.remove("rotation_degrees");
        object.insert("rotation".into(), json!(2));
        let imported = parse_level(&legacy).unwrap();
        assert_eq!(imported.props[0].scale, 1.);
        assert_eq!(imported.props[0].rotation, 2.);
    }

    #[test]
    fn kaykit_catalog_and_state_are_stable() {
        let value = json!({
            "catalog": catalog(In(None)).unwrap(),
            "state": level_json(&crate::golden::busy_editor()),
        });
        crate::golden::assert_golden(
            "kaykit_catalog.json",
            &serde_json::to_string_pretty(&value).unwrap(),
        );
    }

    #[test]
    fn cells_edges_and_styles_decode_from_every_accepted_form() {
        assert_eq!(cell_value(&json!([1, 2]), 4).unwrap(), Cell([1, 4, 2]));
        assert_eq!(cell_value(&json!([1, 8, 2]), 4).unwrap(), Cell([1, 8, 2]));
        assert_eq!(
            cell_value(&json!({ "x": -1, "z": 3 }), 0).unwrap(),
            Cell([-1, 0, 3])
        );
        assert!(cell_value(&json!([1.5, 2]), 0).is_err());
        assert!(cell_value(&json!([5000, 0]), 0).is_err());
        let by_side = edge_param(&json!({ "cell": [0, 0], "side": "east" }), 0).unwrap();
        assert_eq!(by_side, Edge::side(Cell([0, 0, 0]), 1));
        let by_vertex =
            edge_param(&json!({ "edge": { "vertex": [1, 0, 0], "axis": 1 } }), 0).unwrap();
        assert_eq!(by_side, by_vertex);
        assert_eq!(
            wall_style_value(&json!("door / scaffold")).unwrap(),
            crate::walls::style("DoorScaffold")
        );
        assert_eq!(
            wall_style_value(&json!("wall_gated")).unwrap(),
            crate::walls::style("Grate")
        );
        assert_eq!(floor_style_value(&json!("dark wood")).unwrap(), 3);
        let wide = crate::rooms::stair_style("Wide");
        assert_eq!(stair_style_value(&json!("stairs_wide")).unwrap(), wide);
        assert_eq!(stair_style_value(&json!("wide stairs")).unwrap(), wide);
        assert_eq!(stair_style_value(&json!(2)).unwrap(), wide);
        assert_eq!(
            stair_style_value(&json!("stairs")).unwrap(),
            crate::rooms::stair_style("Stone")
        );
        assert!(stair_style_value(&json!("escalator")).is_err());
        assert!(stair_style_value(&json!(99)).is_err());
        assert_eq!(prop_kind_value(&json!("Stacked crates")).unwrap(), 4);
        assert_eq!(rotation_param(&json!({ "r": 270 }), "r").unwrap(), Some(3));
        assert!(rotation_param(&json!({ "r": 4 }), "r").is_err());
    }

    #[test]
    fn ids_are_never_shadowed_by_earlier_labels_or_models() {
        let entries = [
            ["table_medium", "Table", "table_medium"],
            ["chair", "Chair", "chair"],
            ["table", "Table", "table_new"],
        ];
        let lookup = |name: &str| lookup_name(name, &entries, |e| e.map(String::from));
        assert_eq!(lookup("table"), Some(2));
        assert_eq!(lookup("TABLE"), Some(2));
        assert_eq!(lookup("table_new"), Some(2));
        assert_eq!(lookup("Table medium"), Some(0));
        assert_eq!(lookup("Chair"), Some(1));
        assert_eq!(lookup("stool"), None);
    }

    #[test]
    fn exported_levels_import_back_identically() {
        let mut e = editor();
        let sel = FloorSelection {
            start: Cell([0, 0, 0]),
            end: Cell([3, 0, 3]),
        };
        e.apply_floor_action(sel, FloorAction::Create);
        e.apply_floor_action(
            FloorSelection {
                start: Cell([5, 0, 0]),
                end: Cell([6, 0, 1]),
            },
            FloorAction::Create,
        );
        let stair = FloorSelection {
            start: Cell([1, 0, 1]),
            end: Cell([1, 0, 1]),
        };
        e.apply_floor_action(stair, FloorAction::Stairs);
        e.apply_floor_action(stair, FloorAction::RotateRight);
        e.paint_floor(
            FloorSelection {
                start: Cell([3, 0, 3]),
                end: Cell([3, 0, 3]),
            },
            1,
        );
        e.convert_wall(Edge::side(Cell([0, 0, 0]), 0), crate::walls::style("Door"));
        assert!(e.place_prop(
            Prop {
                origin: Default::default(),
                free: false,
                scale: 1.,
                kind: 0,
                position: [12.3, 0., 0.4],
                rotation: 2.
            },
            None
        ));
        let spawn = FloorSelection {
            start: Cell([0, 0, 3]),
            end: Cell([0, 0, 3]),
        };
        assert!(e.apply_floor_action(spawn, FloorAction::Spawn));
        // A long stair and a wide stair in the second room.
        e.apply_floor_action(
            FloorSelection {
                start: Cell([0, 0, 6]),
                end: Cell([4, 0, 9]),
            },
            FloorAction::Create,
        );
        let long = FloorSelection {
            start: Cell([0, 0, 7]),
            end: Cell([0, 0, 7]),
        };
        e.apply_floor_action(long, FloorAction::Stairs);
        assert!(e.set_stair_style(long, crate::rooms::stair_style("Long")));
        let wide = FloorSelection {
            start: Cell([3, 0, 7]),
            end: Cell([3, 0, 7]),
        };
        e.apply_floor_action(wide, FloorAction::Stairs);
        assert!(e.set_stair_style(wide, crate::rooms::stair_style("Wide")));
        assert_eq!(e.stairs.len(), 3);
        // A cut corner and a dirt edge.
        assert_eq!(e.set_corner(Cell([6, 0, 0]), Some(Corner::NE)), Ok(true));
        assert_eq!(e.set_corner(Cell([3, 0, 3]), Some(Corner::NW)), Ok(true));
        let exported = level_json(&e);
        let corners: Vec<_> = exported["floors"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|f| f.get("corner"))
            .collect();
        assert_eq!(corners, [&json!("nw"), &json!("ne")]);
        let styles: Vec<_> = exported["stairs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["style"].as_str().unwrap())
            .collect();
        assert_eq!(styles, ["Long", "Narrow", "Wide"]);
        let imported = parse_level(&exported).unwrap();
        assert_eq!(imported, e.snapshot());
        // Levels saved before stair styles import as the default style.
        let mut old = exported.clone();
        for stair in old["stairs"].as_array_mut().unwrap() {
            stair.as_object_mut().unwrap().remove("style");
        }
        let imported = parse_level(&old);
        let mut expected = e.snapshot();
        expected.stairs = expected
            .stairs
            .iter()
            .map(|s| Stair::new(s.base, s.rotation))
            .collect();
        assert_eq!(imported.unwrap().stairs, expected.stairs);
        // Corners the level cannot have are rejected with the editor's reason.
        let mut inner = exported.clone();
        inner["floors"]
            .as_array_mut()
            .unwrap()
            .push(json!({ "cell": [2, 0, 2], "style": "Stone", "corner": "se" }));
        let error = parse_level(&inner).unwrap_err();
        assert_eq!(
            error.message,
            "floor corner at [2, 0, 2] is not allowed: Cut corners need an outer room corner"
        );
        let mut bad = exported.clone();
        bad["floors"][0]["corner"] = json!("up");
        assert!(parse_level(&bad).is_err());
        let mut unknown = exported.clone();
        unknown["stairs"][0]["style"] = json!("Escalator");
        assert!(parse_level(&unknown).is_err());
        assert!(parse_level(&json!({ "rooms": [[0, 0, 0]], "spawn": [1, 0, 0] })).is_err());
        assert!(
            parse_level(&json!({ "rooms": [[0, 0, 0]], "stairs": [{ "base": [0, 0, 0] }] }))
                .is_err()
        );
        assert!(
            parse_level(&json!({
                "rooms": [[0, 0, 0]],
                "props": [{ "kind": "chest", "position": [40., 0., 0.] }]
            }))
            .is_err()
        );
    }

    #[test]
    fn remote_edits_use_editor_rules_and_mark_the_scene_dirty() {
        let mut app = App::new();
        app.insert_resource(editor())
            .init_resource::<RoomTool>()
            .init_resource::<Dirty>();
        let world = app.world_mut();
        let create = world.register_system(room_create);
        let created = world
            .run_system_with(
                create,
                Some(json!({ "start": [0, 0], "end": [2, 2], "height": 0 })),
            )
            .unwrap()
            .unwrap();
        assert_eq!(created["cells"], 9);
        assert!(world.resource::<Dirty>().0);
        world.resource_mut::<Dirty>().0 = false;
        // A rectangle that is entirely room floor adds nothing; a partial overlap
        // extends the room instead (undone right away to keep the counts below).
        let overlap = world
            .run_system_with(create, Some(json!({ "start": [0, 0], "end": [2, 2] })))
            .unwrap();
        assert_eq!(overlap.unwrap_err().code, super::super::REJECTED);
        assert!(!world.resource::<Dirty>().0);
        let extended = world
            .run_system_with(create, Some(json!({ "start": [1, 1], "end": [4, 4] })))
            .unwrap()
            .unwrap();
        assert_eq!(extended["cells"], 16);
        let e = world.resource::<Editor>();
        assert_eq!((e.rooms.len(), e.regions.len()), (21, 1));
        let undo_once = world.register_system(undo);
        world.run_system_with(undo_once, None).unwrap().unwrap();
        assert_eq!(world.resource::<Editor>().rooms.len(), 9);
        world.resource_mut::<Dirty>().0 = false;
        let place = world.register_system(prop_place);
        let placed = world
            .run_system_with(
                place,
                Some(json!({ "kind": "chest", "position": [4.0, 4.0], "rotation": 1 })),
            )
            .unwrap()
            .unwrap();
        assert_eq!(placed["index"], 0);
        // Half over the first chest: not inside its top, so it stays on the floor and collides.
        let blocked = world
            .run_system_with(
                place,
                Some(json!({ "kind": "chest", "position": [5.2, 4.0] })),
            )
            .unwrap()
            .unwrap_err();
        assert_eq!(blocked.message, "Prop overlaps another prop");
        // Fully over it, a flat position stands on top of it instead.
        let stacked = world
            .run_system_with(
                place,
                Some(json!({ "kind": "candle", "position": [4.0, 4.0] })),
            )
            .unwrap()
            .unwrap();
        assert!(stacked["prop"]["position"][1].as_f64().unwrap() > 1.0);
        let remove = world.register_system(prop_remove);
        world
            .run_system_with(remove, Some(json!({ "index": stacked["index"] })))
            .unwrap()
            .unwrap();
        let stairs = world.register_system(stairs_add);
        let added = world
            .run_system_with(stairs, Some(json!({ "cell": [0, 0], "rotation": 2 })))
            .unwrap()
            .unwrap();
        assert_eq!(added["stair"]["rotation"], 2);
        assert_eq!(added["stair"]["style"], "Narrow");
        assert!(world.resource::<Editor>().rooms.contains(&Cell([0, 4, 0])));
        let restyle = world.register_system(stairs_style);
        let restyled = world
            .run_system_with(restyle, Some(json!({ "cell": [0, 0], "style": "Stone" })))
            .unwrap()
            .unwrap();
        assert_eq!(restyled["stair"]["style"], "Stone");
        assert_eq!(restyled["stair"]["rotation"], 2);
        let same = world
            .run_system_with(restyle, Some(json!({ "cell": [0, 0], "style": 1 })))
            .unwrap()
            .unwrap_err();
        assert_eq!(same.message, "Stairs already use that style");
        let none = world
            .run_system_with(restyle, Some(json!({ "cell": [2, 2], "style": "Stone" })))
            .unwrap()
            .unwrap_err();
        assert_eq!(none.message, "No stairs at that cell");
        // Undo the style change.
        let undo_once = world.register_system(undo);
        world.run_system_with(undo_once, None).unwrap().unwrap();
        let e = world.resource::<Editor>();
        assert_eq!(
            e.stairs.iter().next().unwrap().style,
            crate::rooms::StairStyle::DEFAULT
        );
        // A style that does not fit is rejected with the editor's reason.
        let wide = world
            .run_system_with(
                stairs,
                Some(json!({ "cell": [2, 2], "rotation": 0, "style": "Wide" })),
            )
            .unwrap()
            .unwrap_err();
        assert_eq!(
            wide.message,
            "Wide stairs need room floor on both sides in the same room"
        );
        let wall = world.register_system(wall_set);
        let door = world
            .run_system_with(
                wall,
                Some(json!({ "cell": [2, 0], "side": "east", "style": "Door" })),
            )
            .unwrap()
            .unwrap();
        assert_eq!(door["wall"]["style"], "Door");
        let missing = world
            .run_system_with(
                wall,
                Some(json!({ "cell": [10, 0], "side": 0, "style": "Door" })),
            )
            .unwrap();
        assert!(missing.is_err());
        // Undo the wall, the stairs, the candle removal, the candle and the chest.
        let undo = world.register_system(undo);
        for _ in 0..5 {
            world.run_system_with(undo, None).unwrap().unwrap();
        }
        let e = world.resource::<Editor>();
        assert_eq!(e.rooms.len(), 9);
        assert!(e.props.is_empty() && e.stairs.is_empty() && e.walls.is_empty());
        world.run_system_with(undo, None).unwrap().unwrap();
        assert!(world.resource::<Editor>().rooms.is_empty());
        assert!(world.run_system_with(undo, None).unwrap().is_err());
    }

    #[test]
    fn sample_levels_still_import() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../levels");
        let mut count = 0;
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            // Levels name the styles of their pack; tests run on the bundled one.
            let bundled = path
                .file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with("kaykit_"));
            if bundled && path.extension().is_some_and(|e| e == "json") {
                let text = std::fs::read_to_string(&path).unwrap();
                let value: Value = serde_json::from_str(&text).unwrap();
                let source = value
                    .get("level")
                    .filter(|v| v.is_object())
                    .unwrap_or(&value);
                parse_level(source).unwrap_or_else(|e| panic!("{}: {}", path.display(), e.message));
                count += 1;
            }
        }
        assert!(count > 0);
    }

    #[test]
    fn floor_corner_method_sets_cycles_clears_and_rejects() {
        let mut app = App::new();
        app.insert_resource(editor())
            .init_resource::<RoomTool>()
            .init_resource::<Dirty>();
        let world = app.world_mut();
        let create = world.register_system(room_create);
        world
            .run_system_with(create, Some(json!({ "start": [0, 0], "end": [2, 2] })))
            .unwrap()
            .unwrap();
        world.resource_mut::<Dirty>().0 = false;
        let corner = world.register_system(floor_corner);
        let set = world
            .run_system_with(corner, Some(json!({ "cell": [2, 0], "corner": "ne" })))
            .unwrap()
            .unwrap();
        assert_eq!(set["corner"], "ne");
        assert_eq!(set["open"], true);
        assert_eq!(set["options"], json!(["ne"]));
        assert_eq!(set["status"], "Corner: NE (cut)");
        assert!(world.resource::<Dirty>().0);
        let again = world
            .run_system_with(
                corner,
                Some(json!({ "cell": [2, 0], "corner": "NorthEast" })),
            )
            .unwrap()
            .unwrap_err();
        assert_eq!(again.message, "Corner already set");
        let inner = world
            .run_system_with(corner, Some(json!({ "cell": [1, 1], "corner": 0 })))
            .unwrap()
            .unwrap_err();
        assert_eq!(inner.message, "Cut corners need an outer room corner");
        let cycle_inner = world
            .run_system_with(corner, Some(json!({ "cell": [1, 1] })))
            .unwrap()
            .unwrap_err();
        assert_eq!(cycle_inner.message, "Cut corners need an outer room corner");
        let outside = world
            .run_system_with(corner, Some(json!({ "cell": [9, 9], "corner": "ne" })))
            .unwrap()
            .unwrap_err();
        assert_eq!(outside.message, "Select a room cell");
        let bad = world
            .run_system_with(corner, Some(json!({ "cell": [2, 0], "corner": "up" })))
            .unwrap()
            .unwrap_err();
        assert!(bad.message.starts_with("corner must be"), "{}", bad.message);
        // Cycling backwards from none on the NW cell picks its only corner.
        let cycled = world
            .run_system_with(corner, Some(json!({ "cell": [0, 0], "direction": "left" })))
            .unwrap()
            .unwrap();
        assert_eq!(cycled["corner"], "nw");
        let state = level_json(world.resource::<Editor>());
        assert_eq!(state["walls"].as_array().unwrap().len(), 12 - 4);
        let cleared = world
            .run_system_with(corner, Some(json!({ "cell": [2, 0], "corner": "none" })))
            .unwrap()
            .unwrap();
        assert_eq!(cleared["corner"], Value::Null);
        assert_eq!(cleared["open"], false);
        let none = world
            .run_system_with(
                corner,
                Some(json!({ "cell": [2, 0], "corner": null, "height": 0 })),
            )
            .unwrap()
            .unwrap();
        assert_eq!(none["corner"], "ne");
        let undo = world.register_system(undo);
        for _ in 0..4 {
            world.run_system_with(undo, None).unwrap().unwrap();
        }
        let e = world.resource::<Editor>();
        assert!(e.floors.is_empty());
        assert_eq!(e.wall_edges().len(), 12);
    }

    #[test]
    fn open_doors_report_the_style_of_their_edge() {
        let mut e = editor();
        e.apply_floor_action(
            FloorSelection {
                start: Cell([0, 0, 0]),
                end: Cell([1, 0, 1]),
            },
            FloorAction::Create,
        );
        let edge = Edge::side(Cell([0, 0, 0]), 0);
        let scaffold = crate::walls::style("DoorScaffold");
        assert!(e.convert_wall(edge, scaffold));
        // Stand in the room's first cell and look straight at the doorway.
        let feet = Cell([0, 0, 0]).center();
        let to_door = (edge.center() - feet).with_y(0.);
        let mut play = Playtest::default();
        play.active = true;
        play.yaw = f32::atan2(-to_door.x, -to_door.z);
        play.character.feet = feet;
        let mut app = App::new();
        app.insert_resource(e)
            .insert_resource(play)
            .init_non_send::<PhysicsEngine>();
        let world = app.world_mut();
        let interact = world.register_system(play_interact);
        let opened = world.run_system_with(interact, None).unwrap().unwrap();
        assert_eq!(opened["open"], true);
        assert_eq!(opened["door"]["style"], "DoorScaffold");
        let open_doors = &opened["playtest"]["open_doors"];
        assert_eq!(open_doors.as_array().unwrap().len(), 1);
        assert_eq!(open_doors[0]["style"], "DoorScaffold");
        assert_eq!(open_doors[0]["label"], scaffold.label());
    }
}
