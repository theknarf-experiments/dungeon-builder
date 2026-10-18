# Dungeon builder

Rust workspace with crates in `crates/`.

Install Rust with the `rustfmt` and `clippy` components, and install mise. Then run:

```sh
mise trust
mise install
mise run hooks
```

The pre-commit hook checks formatting, compilation, Clippy, and tests across the
workspace. Nextest allows an empty test suite until tests are added.

Run the starter application with `cargo run -p dungeon-builder`.
Run the Bevy game with `cargo run` (requires Rust 1.97.1 or newer).
Commit `Cargo.lock` to keep dependency resolution reproducible.


## Placing props

Hold **Tab** to open the full-screen **Props** gallery. Each card shows a rendered
model and its name. Click a card (with the bundled KayKit pack: a chest, barrel,
stacked crates, chair, table, bed, or pillar), then release **Tab**. Move the preview to the desired position and click
to place. Placement follows the cursor freely, with no grid snapping or
one-prop-per-cell limit. Continue clicking to place more of the same prop.
**R / Shift+R** rotates it by 90 degrees. A green outline marks a valid placement;
a red outline marks a blocked one. The gallery stays visible only while **Tab**
is held; level edits and camera movement are suspended while it is open. **Right-click / Escape** cancels placement.

Props can also stand on top of other props: while placing, the preview snaps to
the top of whatever prop is under the cursor (a plate on a table, a chest on a
box). Moving or removing the supporting prop removes what rested on it, which
undo restores. Wall-mounted props (banners, torches, shelves, the sword and
shield) snap to the wall section under the cursor, facing into the room, at the
height their pack entry sets. The gallery shows one page at a time: **PgUp /
PgDn**, the arrow keys or the scroll wheel turn pages while **Tab** is held.

Click an existing prop to select it. Use **Move**, then click its new position;
**Rotate** or **R / Shift+R** changes its orientation. **Remove prop**, **Backspace**,
or **Delete** removes only the selected prop. **Ctrl/Cmd+Z** undoes each placement,
move, rotation, or removal.

Props need solid room floor underneath their full footprint and cannot overlap
walls, other props, the spawn point, stairs, or stair landings. Removing their
supporting floor, changing it to an unsafe floor type, or adding stairs removes
affected props; undo restores them. Props appear on their own dungeon floor and
use their model geometry for playtest collision. Edits remain in memory.

## Remote control and headless mode

The game serves the [Bevy Remote Protocol](https://docs.rs/bevy_remote) (JSON-RPC
over HTTP) on `127.0.0.1:15702` whenever it runs. Every editor action the UI
offers has a matching `editor.*`, `view.*` or `play.*` method that goes through
the same code as the mouse and keyboard, so a script or an AI assistant can build
a level live while a person watches or edits in the same window.

```sh
cargo run                       # windowed editor, remote protocol on
cargo run -- --headless         # no window; renders offscreen at 1440x960
cargo run -- --size 1280x720 --port 15800
cargo run -- --no-remote        # plain editor
```

`dungeon-cli` wraps the protocol. Style and prop names below are examples for the
bundled KayKit pack; `dungeon-cli catalog` lists the loaded pack's names:

```sh
cargo install --path crates/dungeon-cli   # or: alias dungeon-cli='cargo run -q -p dungeon-cli --'
dungeon-cli catalog                       # prop kinds, wall and floor styles, coordinates
dungeon-cli room create 0 0 5 3           # KayKit cells are 4 m tiles; (x, z) is centred at (4x, 4z)
dungeon-cli wall 5 1 east Door            # sides: 0/north = -Z, 1/east = +X, 2/south = +Z, 3/west = -X
dungeon-cli floor Dirt 0 0 2 3
dungeon-cli stairs add 4 3 --rotation 1
dungeon-cli prop place chest 8.5 2.2 --rotation 2
dungeon-cli prop place plate 8.5 2.2 --on 0  # stand on prop 0 (the chest)
dungeon-cli prop mount banner_red 5 1 east    # hang on the wall beside a cell
dungeon-cli wall 0 2 south Open               # remove a wall section entirely
dungeon-cli prop check table_medium 8 2  # dry run with the rejection reason
dungeon-cli spawn set 1 1
dungeon-cli play start && dungeon-cli play move forward --frames 90 && dungeon-cli play state
dungeon-cli level export level.json && dungeon-cli level import level.json
dungeon-cli select wall 5 1 east          # opens the same inspector panel as a click
dungeon-cli screenshot shots/editor.png   # waits for models to load, then captures the view
dungeon-cli state --section editor        # full level as JSON (rooms, walls, stairs, floors, props)
dungeon-cli undo 2
```

Names are matched by exact id first, then by id ignoring case and punctuation
(`door_scaffold` finds `DoorScaffold`), then by label or model/asset name, so an
entry's id always reaches that entry. Exported levels and `state` always use ids.

`play.interact` returns the toggled `door`, and `play.*` results list
`playtest.open_doors`. Each door reports the `style` and `label` of its wall
edge, for example `DoorScaffold` / `Door / scaffold`. Before the asset-pack
refactor every open door reported `Door`; any entry in `open_doors` is an open
door, whatever its style.

**F** toggles a free camera (WASD fly, Q/E down and up, arrows or right-drag to
look); remotely, `dungeon-cli view set --position 10 6 20 --look-at 6 1 4` places
it anywhere for a screenshot and `view set --orbit` returns to the orbit camera.

`levels/` holds remakes of the asset pack's sample scenes built this way
(`dungeon-cli level import levels/kaykit_sample2.json`, then press **H** to show
the balcony floor). `dungeon-cli screenshot shot.png --clean` captures without
the grid and help text.

Edits made remotely are undoable with **Ctrl/Cmd+Z** like any other, and
rejected actions return the same reason the UI would show (for example
`Prop overlaps a wall`). `--height 4` (KayKit storeys are 4 m apart) or `height --level 2` targets another floor.

For UI testing, `dungeon-cli input ...` injects cursor moves, clicks, keys,
scrolling and mouse motion that flow through Bevy's normal input systems, so the
real hit-testing and key bindings run:

```sh
dungeon-cli input key tab --hold          # open the prop gallery
dungeon-cli screenshot gallery.png
dungeon-cli input click 300 200           # pick a card
dungeon-cli input key tab --release
dungeon-cli input click 720 480           # place it
```

In windowed mode a synthetic cursor move also moves the real mouse pointer, so
prefer `--headless` for automated UI tests. Headless mode keeps every system
running against an offscreen image and a stand-in window entity; screenshots
capture that image. `dungeon-cli raw world.query '{...}'` reaches Bevy's
built-in reflection methods, and `dungeon-cli --help` lists everything.

## Asset pack

The editor knows nothing about specific models. Everything it places comes from
an asset pack manifest, a [RON](https://github.com/ron-rs/ron) file. The bundled
KayKit Dungeon Remastered pack is described by `dungeon_pack/pack.ron`, whose
comments document every field. Load another pack without rebuilding:

```sh
cargo run -- --pack path/to/pack.ron      # highest priority
DUNGEON_PACK=path/to/pack.ron cargo run   # used when --pack is absent
cargo run -p game -- --pack crates/game/src/testdata/tiny_pack.ron --headless   # test fixture
```

A bad manifest stops the game at startup with an error naming the file and the
field. Paths in the manifest are relative to the manifest file.

### Manifest fields

- `name`: shown in logs and errors.
- `models`: `dir` holding the models, the file `extension` (default `gltf`) and
  the glTF `scene` index to spawn (default 0). A model named `wall` is
  `<dir>/wall.<extension>`.
- `grid`: `tile` is the width of one floor cell, `floor_step` the height between
  storeys, and `floor_surface` the height of the walkable floor top above a
  cell's y (props rest on it).
- `walls`: section `height`, the mouse-pick, prop-clearance and highlight depths,
  the `junctions` table and the wall `styles`.
- `stairs`: the one-cell stair `asset`, the `under_floor` model laid beneath it,
  `ascent_offset` from the base cell centre to the model origin,
  `pick_half_height`, and an optional collision `ramp`. Without a ramp the stair
  collides with its mesh.
- `doors`: `leaf_suffix` (nodes whose name ends with it swing open),
  `open_quarter_turns` (-3..=3; negative is clockwise from above) and the player
  `clearance` that keeps a door from closing on someone.
- `floors.styles`: floor materials, each with a `label`, `safe_spawn` and a recipe.
- `props`: free-positioned props in gallery order.

Junction models stand on grid vertices where plain wall edges meet, chosen by arm
count: `end`, `straight`, `corner`, `tee` and `cross`. `base_mask` lists the
unrotated model's arms as bits: **+X = 1, +Z = 2, -X = 4, -Z = 8**. The editor
rotates a junction by positive quarter turns about Y (each maps +X to -Z) until
its mask matches the vertex. Validation requires one bit for `end`, `0b0101` or
`0b1010` for `straight`, two adjacent bits for `corner`, three for `tee` and
`0b1111` for `cross`.

### Extending a pack

- **Prop**: append `(id: "lantern", label: "Lantern")` to `props`. `model`
  defaults to `id`; set `model: Some("lantern_lit")` to spawn a different file.
  Collision and footprint come from the model's bounds. A prop whose model cannot
  be read is disabled on its own, with a warning.
- **Wall style**: append `(id: "Portcullis", label: "Portcullis", asset:
  "wall_portcullis")` to `walls.styles`. Add `door: true` when the model contains
  a leaf node whose name ends with `doors.leaf_suffix`. Playtesting swings that
  node about its own pivot. The first style is always the plain wall, meaning
  "no override". A style with `open: true` and no asset leaves the edge without
  any wall or collision, for rooms shown from an open side; a low model such as
  the bundled `barrier` makes a railing for balconies.
- **Wall-mounted prop**: add `mount: Some((height: 2.6, inset: 0.5))` to a prop
  entry. `height` is the model origin above the floor and `inset` its distance
  from the wall's centre line toward the room (0 for models authored around the
  centre line such as banners, half the wall thickness for models authored
  against the wall face). The model's +Z must face into the room; the editor
  turns it to match the wall.
- **Light-emitting prop**: add `light: Some((color: (1.0, 0.6, 0.25), intensity:
  60000.0, range: 14.0, offset: (0.0, 0.7, 0.4)))` to a prop entry for a point
  light in the model's local space (linear RGB, lumens, world units).
- **Floor style**: append `(label: "Moss", safe_spawn: true, recipe: ...)` to
  `floors.styles`, using one of the recipes below. The first style is the default
  for unpainted cells.
  - `Single(asset, rotate)`: one tile-sized model per cell.
  - `Mixed(large, large_every, subdivide, rotate, small, small_modulo,
    small_fallback)`: a tile-sized `large` model on one cell in `large_every`
    (chosen by a cell hash); other cells are split into
    `subdivide`x`subdivide` `small` pieces.
  - `Block(block, cells, single)`: one `cells`x`cells` model where a square of
    same-style cells fits, otherwise a tile-sized `single`.

The id, label and index of every prop, wall style and floor style form the
remote protocol and the saved level format. Prop and wall style ids (and floor
style labels) must stay distinct when case and punctuation are ignored;
validation rejects `"Door"` next to `"door"`. **Lists are append-only**: never
reorder or remove entries, or existing levels will change meaning.

### What stays hard-coded

- Cell y is stored in world units, so `grid.floor_step` must be a whole number.
- Junction walls are vertex-centred, with arms spanning half an edge.
- Wall sections span a full edge and are modelled along X; the editor turns
  them for Z edges.
- Stairs occupy one cell and rise one `floor_step`.
- Editor overlays, camera, UI and the playtest character.

### Checking a pack

```sh
DUNGEON_PACK=path/to/pack.ron cargo test -p game external_pack_check
```

This loads the pack, checks that every referenced model exists, and compares
the manifest's numbers with the model bounds: the stair under-floor against
`tile` and `floor_surface`, the straight junction against `walls.height`, the
stair against `tile`, `pick_half_height` and `ramp`. It also checks that every
prop has a readable model. Without `DUNGEON_PACK`, the test does nothing.
