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


Press **F1** or click **Help [F1]** in the bottom-left corner for the controls
reference. **F1**, **Esc**, or clicking outside the menu closes it.

## Placing props

Hold **Tab** to open the full-screen **Props** gallery. Each card shows a rendered
model and its name. Click a card (with the bundled KayKit pack: a chest, barrel,
stacked crates, chair, table, bed, or pillar), then release **Tab**. Move the preview to the desired position and click
to place. Placement follows the cursor freely, with no grid snapping or
one-prop-per-cell limit. Continue clicking to place more of the same prop.
**R / Shift+R** rotates it by 5 degrees. A green outline marks a valid placement;
a red outline marks a blocked one. The gallery stays visible only while **Tab**
is held; level edits and camera movement are suspended while it is open. **Right-click / Escape** cancels placement.

Props can also stand on top of other props: while placing, the preview snaps to
the top of whatever prop is under the cursor (a plate on a table, a chest on a
box). Moving or removing the supporting prop removes what rested on it, which
undo restores. Wall-mounted props (banners, torches, shelves, the sword and
shield) snap to the wall section under the cursor, facing into the room, at the
height their pack entry sets. The gallery scrolls continuously: use the scroll wheel, arrow keys, or **PgUp /
PgDn** to browse while **Tab** is held.

Click an existing prop to select it. Its overlay shows the rotation angle and scale.
Drag the **Rotation** and **Scale** sliders to adjust them freely, or use **− / +**
for 5-degree and 0.1× steps. Wall-mounted props must still face their wall.
Use **Move**, then click its new position;
**Rotate** or **R / Shift+R** changes its orientation. **Remove prop**, **Backspace**,
or **Delete** removes only the selected prop. **Ctrl/Cmd+Z** undoes each placement,
move, rotation, or removal.

Props need solid room floor underneath their full footprint and cannot overlap
walls, other props, the spawn point, stairs, or stair landings. Removing their
supporting floor, changing it to an unsafe floor type, or adding stairs removes
affected props; undo restores them. Props appear on their own dungeon floor and
use their model geometry for playtest collision. Edits remain in memory.

## Stairs

Select one room tile and choose **Turn into stairs**; the tile becomes the
stair's high end, and the landings it needs are created. With stairs selected,
the inspector offers rotation and a **STAIR TYPE** list of the pack's stair
styles (with the bundled pack: narrow, stone, wide, long, wooden and walled).
Click a type, or press **T / Shift+T** to cycle to the next or previous type
that fits. Long styles also cover the tile behind the base, which must be floor
of the same room; wide styles need room floor on both sides and keep props and
walls clear of it. Types that do not fit are greyed out, and props in the way
are removed (undo restores them).

## Cut corners

Select one room tile and choose **Cut corner [X]** in the floor inspector, or
press **X** (**Shift+X** goes backwards), to cycle the tile through no corner,
NE, SE, SW and NW (north is -Z, east is +X), skipping corners it cannot have.
The inspector shows the current corner, and a selected tile draws its diagonal.
Each step is one undo step.

The tile is then laid as four quarter pieces, with the pack's corner piece
turned toward the chosen corner. A floor style whose corner piece is a cut (in
the bundled pack: Stone, Wood, Dark wood, Grate, Open grate and Spikes) removes
the corner's triangle, as in the pack's sample scenes:

- Only an outer room corner can be cut: the cells across both edges at that
  corner and the cell diagonally beyond it must not be room floor, and stair
  cells and landings stay uncut. Growing a room beside a cut removes the cut.
- The two full wall edges meeting at the cut are left open, with no wall
  sections, junctions or collision, so that side of the room is open. Wall
  styles and wall-mounted props on those edges are removed; undo restores them.
- The missing triangle has no floor: the playtest character falls through it,
  and props cannot stand over it.

The bundled Dirt style's corner piece is a dirt-to-stone transition rather than
a cut: it gives the dirt a diagonal edge with a stone triangle in the corner,
keeps the floor, walls and collision, and fits any dirt tile. Painting a tile
keeps its corner when the new style allows it there; otherwise the corner is
removed.

## Ceilings

With a pack that defines ceiling styles (the sci-fi pack does; the bundled
KayKit pack does not), select room cells and choose **Ceiling [I]** in the
floor inspector, or press **I** (**Shift+I** goes backwards), to cycle them
through no ceiling and each style. A ceiling hangs one storey above its cell,
except where the storey above has a floor of its own (which already closes the
room) or a stairwell rises through it. Ceilings show in playtest and in the
free camera, where you look at a room from inside; in the orbit camera they
would hide the level, so they stay hidden until **V** shows them. Props whose
pack entry `hang`s (ceiling lights, trusses) hang just under the ceiling of the
storey they are placed on.

## Prefabs

A prefab is a reusable piece of level: rooms with their walls, floor styles,
corners, ceilings, stairs and props. Select floor cells and press **P** (or
**Make prefab from selection** in the left panel): every room the selection
touches becomes the prefab, along with the rooms its stairs climb to, and the
rooms turn into its first copy. Walls between those rooms and the rest of the
level stay with the level. The panel lists the prefabs; click one, move the
outline (green fits, red overlaps) and click to place a copy. **R / Shift+R**
turns it and **Esc** stops. A copy cannot overlap rooms or stairwells.

Copies are linked to their prefab. Selecting a cell, wall or prop of a copy
shows the copy's actions in the panel:

- Edits to a copy are **local overrides** by default: turn one of its walls
  into a door, remove a cell, move a prop, and only that copy changes. New
  rooms drawn beside a copy, and walls between two copies or a copy and the
  level's own rooms, belong to the level, as connections.
- **Edit prefab** opens the prefab through that copy (outlined in orange):
  its edits, and rooms drawn while it is open, change the prefab and so every
  copy, turned or not. **Finish editing** closes it.
- **Revert all overrides** drops the copy's local changes; **Apply all
  overrides to prefab** moves them into the prefab for every copy. With one of
  the copy's overridden walls, props or cells selected, **Revert to prefab**
  and **Apply to prefab** do the same for that item alone.
- **Unpack into level** cuts the copy loose as ordinary level content;
  **Remove copy** deletes it.

Undo covers every step. Prefabs live in the editor session for now:
`level export` writes the composed level, and importing it brings the rooms
back as the level's own content, without the prefab links.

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
dungeon-cli room create 5 3 5 6           # overlapping one cell extends the room into an L
dungeon-cli wall 5 1 east Door            # sides: 0/north = -Z, 1/east = +X, 2/south = +Z, 3/west = -X
dungeon-cli floor Dirt 0 0 2 3
dungeon-cli corner 4 0 ne                 # cut a corner: ne/se/sw/nw, none clears, omit to cycle (--left backwards)
dungeon-cli stairs add 4 3 --rotation 1
dungeon-cli stairs style 4 3 Wide         # restyle: Narrow, Stone, Wide, Long, Wood, Walled, WallLeft, WallRight
dungeon-cli stairs add 6 1 --style Long   # a two-cell stair; (6, 1) is its high end
dungeon-cli prop place chest 8.5 2.2 --rotation 2
dungeon-cli raw editor.prop.move '{"index":0,"rotation_degrees":32.5,"scale":0.8}'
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
dungeon-cli prefab create 0 0 --name "Guard room"   # the rooms touching (0, 0) become a prefab
dungeon-cli prefab place "Guard room" 6 0 --rotation 1
dungeon-cli prefab check "Guard room" 2 0           # dry run: covered cells and why it would not fit
dungeon-cli wall 6 1 east Door                      # a local override on that copy
dungeon-cli instance edit 6 0                       # open its prefab: edits now change every copy
dungeon-cli instance done
dungeon-cli instance revert 6 0 --wall 6 1 east     # or apply; omit the filter for all overrides
dungeon-cli prefab list                             # prefabs, copies and each copy's overrides
dungeon-cli undo 2
```

Exported levels list a cut corner as an optional `"corner": "ne"` on the
cell's `floors` entry (absent when the cell has none); levels saved before
corners import unchanged. `editor.floor.corner` takes `cell`, an optional
`corner` (`ne`, `se`, `sw`, `nw`, `none` or 0-3) and `direction: left`, and
replies with the cell's `corner`, whether it is `open` and the allowed `options`.

Names are matched by exact id first, then by id ignoring case and punctuation
(`door_scaffold` finds `DoorScaffold`), then by label or model/asset name, so an
entry's id always reaches that entry. Exported levels and `state` always use ids.

`play.interact` returns the toggled `door`, and `play.*` results list
`playtest.open_doors`. Each door reports the `style` and `label` of its wall
edge, for example `DoorScaffold` / `Door / scaffold`. Before the asset-pack
refactor every open door reported `Door`; any entry in `open_doors` is an open
door, whatever its style.

**F** toggles a free camera (WASD fly, Q/E down and up, arrows or right-drag to
look), which shows every storey and the ceilings; remotely, `dungeon-cli view set --position 10 6 20 --look-at 6 1 4` places
it anywhere for a screenshot and `view set --orbit` returns to the orbit camera.

`levels/` holds remakes of the asset pack's sample scenes built this way;
`levels/kaykit_sample2.sh` is the script that builds one from an empty level
(`dungeon-cli level import levels/kaykit_sample2.json`, then press **H** to show
the balcony floor). `levels/scifi_sample1.*` is a lab built with the sci-fi
pack, and `levels/scifi_preview2.*` recreates the sci-fi kit's
`packs/scifi_pack/Preview_2.png` (run the editor with `--size 1920x1080 --pack
packs/scifi_pack.ron`, then the script, to compare at the same size). Levels save their lighting preset, ceilings and every prop's free
rotation and scale. `dungeon-cli lighting Interior` switches a level to one of
the pack's lighting presets, `dungeon-cli ceiling Plates 0 0 3 2` paints
ceilings, and `dungeon-cli prop place KIND X Z --degrees 30 --scale 1.5` places
a turned and scaled prop. `--free` places a prop as set dressing that may run
into walls and other props (only its middle must be over room floor); levels
save it as `"free": true`. `dungeon-cli screenshot shot.png --clean` captures without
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
an asset pack manifest, a [RON](https://github.com/ron-rs/ron) file, and the
code names no pack, model or style: the game needs `--pack` or `DUNGEON_PACK`
and exits with an error without one. The repository's `.cargo/config.toml` sets
`DUNGEON_PACK` to the bundled KayKit Dungeon Remastered pack,
`packs/dungeon_pack.ron` (whose comments document every field), so a plain
`cargo run` opens it. Load another pack without rebuilding:

```sh
cargo run -- --pack path/to/pack.ron      # highest priority
DUNGEON_PACK=path/to/pack.ron cargo run   # overrides .cargo/config.toml
cargo run -- --pack packs/scifi_pack.ron  # Quaternius Modular SciFi MegaKit
cargo run -p game -- --pack crates/game/src/testdata/tiny_pack.ron --headless   # test fixture
```

A bad manifest stops the game at startup with an error naming the file and the
field. Paths in the manifest are relative to the manifest file, so a manifest
can live outside its pack. Each bundled pack sits in `packs/` with its manifest
beside it (`packs/dungeon_pack/` and `packs/dungeon_pack.ron`,
`packs/scifi_pack/` and `packs/scifi_pack.ron`), leaving the downloads untouched.

The two packs are built quite differently, and the manifest covers both:

| | KayKit (`packs/dungeon_pack.ron`) | SciFi MegaKit (`packs/scifi_pack.ron`) |
| --- | --- | --- |
| Model files | one flat folder | category folders (`Walls/`, `Props/`, ...) |
| Textures | beside the models | a separate `Textures/` folder (`models.textures`) |
| Plain walls | edge-centred sections joined by vertex `junctions` | per-cell `sides` with inner and outer L corners |
| Storey | 4 units, one wall model | 5 units, a wall plus its top trim (a `kit` entry) |
| Doors | a swinging leaf in the wall model | a frame and two sliding leaves (`doors.slide`) |
| Stairs | one model per style | the kit's 3-unit stairs stretched to 5 (`kit` `scale`) |

### Manifest fields

- `name`: shown in logs and errors.
- `models`: `dir` holding the models (searched recursively), the file
  `extension` (default `gltf`), the glTF `scene` index to spawn (default 0) and
  optional `textures` directories. A model is named by its file stem (`wall` is
  `wall.<extension>` anywhere below `dir`); when two files share a stem, name it
  by its path below `dir` without the extension (`Walls/wall`). A file a model
  references that is missing beside it (a texture) is looked up by file name in
  the `textures` directories.
- `kit`: optional named models assembled from model files, as a map from name to
  parts. Each part is `(model: "file", scale: (x, y, z), rotation: (x, y, z),
  pivot: (x, y, z), turns: n, offset: (x, y, z))`, applied in that order
  (`rotation` is degrees about X, then Y, then Z, turning about `pivot` in the
  model's space, to lay a model on its side or tilt a wall into a sloping
  ceiling; `turns` are quarter turns about Y, each mapping +X to -Z); every
  field but `model` is optional. `around: Some((center: (x, z), from: 0.0,
  to: -90.0, count: 9))` repeats the part around a vertical axis, copy `i`
  turned by `from + (i + 0.5) * (to - from) / count` degrees, to follow a curve
  with straight pieces (the sci-fi pack's sloped ceiling round a rounded
  corner). Anywhere the manifest
  names a model (wall, stair, floor and prop models) it may name a kit entry,
  which places all its parts together. Use it to stack a wall and its top trim,
  put door leaves in a frame, re-centre or turn a model authored elsewhere, or
  stretch a stair to the storey height. Parts name model files, not other kit
  entries.
- `grid`: `tile` is the width of one floor cell, `floor_step` the height between
  storeys, and `floor_surface` the height of the walkable floor top above a
  cell's y (props rest on it).
- `walls`: section `height`, the mouse-pick, prop-clearance and highlight depths,
  the plain wall layout (exactly one of `junctions` or `sides`, below) and the
  wall `styles`.
- `stairs`: the `under_floor` model laid beneath every cell a stair covers, and
  the stair `styles` in editor order (the first is the default). Each style has
  an `id`, a `label` and its model `asset`, whose high end is at local Z=0 and
  low end at Z=`run`, centred on X. Optional fields:
  - `length`: cells covered along the ascent (default 1). The base cell is the
    high one; the others lie behind it, and the lower landing behind those.
  - `width`: model width across the ascent (default `tile`).
  - `run`: model length (default `length * tile`; more than `(length - 1) *
    tile` and at most `length * tile`).
  - `ascent_offset`: model origin's distance from the base cell centre toward
    the ascent (default half a tile).
  - `clear_sides`: required when the model overhangs its cells by more than
    `walls.pick_half_depth`. The cells beside it must then be floor of the same
    room, props stay off them and no wall stands across the stair's top. One
    storey up, the cells beside the opening join the stairwell: they get no
    floor and stay clear of props, spawn points, cut corners and other stairs
    (the protocol's `reserved_cells` lists them with the `required_cells`). A
    model that overhangs by less but rises above the upper floor (twice
    `pick_half_height` over `floor_step`) instead keeps walls on both sides of
    its opening, which hide the overhang.
  - `ramp`: a smooth collision slope with a tread and side rails; `rail_height`
    makes the rails flat-topped walls (walled stairs). Without a ramp the stair
    collides with its mesh, which the playtest character cannot climb.

  `pick_half_height` (half the model's height) is required. The older one-stair
  form (`asset`, `ascent_offset`, `pick_half_height` and `ramp` directly in
  `stairs`) is still accepted as a single style with the id `Stairs`.
- `doors`: `leaf_suffix` (nodes whose name ends with it are door leaves),
  `open_quarter_turns` (-3..=3, default 0; negative is clockwise from above) and
  `slide` (an `(x, y, z)` offset in the leaf's own space, default none) for how
  an open leaf moves, and the player `clearance` that keeps a door from closing
  on someone.
- `floors.styles`: floor materials, each with a `label`, `safe_spawn`, a recipe
  and an optional `corner`:
  - `asset`: the quarter-cell (`tile / 2` square) piece for a cut corner.
  - `cuts`: the corner of the unrotated model (`NE`, `SE`, `SW` or `NW`) that
    is cut away, or that shows the other material.
  - `open` (default true): the cut triangle has no floor, and the two walls at
    the corner are left open. `false` makes the piece a material transition
    that keeps the floor and walls.
  - `quarters`: the quarter-cell model for the cell's other three quarters,
    required unless the recipe is `Mixed` and subdivides cells 2x2 (its small
    pieces are used).

  A style without `corner` cannot have corners.
- `props`: free-positioned props in gallery order.
- `ceilings`: optional `styles`, each a `label` and the `asset` placed one
  storey above a room cell (a floor tile works, seen from below, when its
  material is double-sided).
- `materials`: optional changes to the models' glTF materials, by material
  name, for looks the model files do not carry: `base_color` (linear RGBA
  multiplier), `base_color_texture` (swap a colour variant of the texture),
  `alpha` (`Opaque`, `Blend` or `Mask(cutoff)`), `metallic`, `roughness`,
  `emissive` (linear RGB, above 1 glows), `emissive_texture`, `reflectance`
  (non-metal specular, 0 for a truly matte surface), `unlit`,
  `normal_map_texture`, `orm_texture` (packed occlusion, roughness and
  metallic, as glTF uses), `uv_scale` (repeat the textures this many times
  along U and V) and `hidden` (drop every mesh using the material). Textures
  are named by file name, beside the models or in `models.textures`. A kit part can
  carry its own `materials` map, which applies to that part only, so the same
  model can look different in another kit entry. The free sci-fi kit has no
  padded surface, only the padded texture, so its sloped ceilings are window
  walls with everything but the pane hidden and the pane given the padded
  colour, normal and ORM maps.
- `lighting_presets`: optional other looks a level can choose, by name, each a
  complete `lighting` section (see below) with the same defaults. A level saves
  its preset; "default" means `lighting`.
- `lighting`: scene lighting and camera response. Every field is optional. A
  missing field takes the editor's plain look: background `(0.035, 0.045,
  0.065)`, white ambient at 400, a white shadow-casting sun of 8000 lux from
  `(10, 20, 8)`, no fill, `TonyMcMapface`, exposure 9.7 and no bloom (a `bloom`
  given without some fields uses intensity 0.2, threshold 1.8 and softness
  0.3). The bundled `packs/dungeon_pack.ron` sets its own look, tuned against its sample renders.
  - `background`: clear colour behind the level, sRGB 0..=1. It passes through
    the tonemapper, so dark values come out a little darker and more saturated.
  - `ambient`: `color` (linear RGB) and `brightness` (cd/m²) of the light that
    reaches every surface, which sets how dark shadows get.
  - `sun`: the main directional light: `color` (linear RGB), `illuminance`
    (lux), `direction` (from the scene toward the light, any length) and
    `shadows`.
  - `fill`: an optional second directional light with the same fields. It never
    casts shadows, so it softens the sun's.
  - `tonemapping`: a Bevy tonemapper name: `None`, `Linear`, `Reinhard`,
    `ReinhardLuminance`, `AcesFitted`, `AgX`, `SomewhatBoringDisplayTransform`,
    `TonyMcMapface`, `BlenderFilmic` or `KhronosPbrNeutral`.
  - `exposure_ev100`: camera exposure; higher is darker (Blender's is 9.7).
  - `bloom`: optional glow with `intensity`, `threshold` and
    `threshold_softness`. Only pixels brighter than `threshold` (scene units
    after exposure; sunlit floor is about 1) glow, which keeps it to flames lit
    by their prop light. Bloom switches the camera to HDR rendering.
  - `anti_aliasing`: `Msaa` (the default; 4x multisampling smooths polygon
    edges), `Smaa` (multisampling plus SMAA after tonemapping, for edges
    against very bright highlights) or `Taa` (temporal anti-aliasing, which
    also calms sparkling highlights on detailed normal maps; moving things can
    trail slightly). Every 8-bit texture also gets mipmaps and anisotropic
    filtering when it loads, so distant and grazing surfaces stay clean.
  - `environment`: optional surroundings that every surface reflects and is lit
    by, fading from `sky` through `horizon` to `ground` (linear RGB) at
    `intensity` (cd/m²). Packs of metallic materials look black without it.

#### Plain wall layouts

`junctions` suits walls modelled centred on the grid lines (KayKit). Junction
models stand on grid vertices where plain wall edges meet, chosen by arm
count: `end`, `straight`, `corner`, `tee` and `cross`. `base_mask` lists the
unrotated model's arms as bits: **+X = 1, +Z = 2, -X = 4, -Z = 8**. The editor
rotates a junction by positive quarter turns about Y (each maps +X to -Z) until
its mask matches the vertex. Validation requires one bit for `end`, `0b0101` or
`0b1010` for `straight`, two adjacent bits for `corner`, three for `tee` and
`0b1111` for `cross`. Wall styles are centred on their edge, modelled along X.

`sides: (straight: ..., inner_corner: ..., outer_corner: ...)` suits walls
modelled along one side of a cell (the SciFi MegaKit). Each wall edge belongs to
the room cell beside it (the one with the larger coordinate when the edge parts
two rooms), and its models stand on that cell: their origin is the cell centre
at floor level, and unrotated they run along the cell's north (-Z) side and
face +Z into the cell. Where two of a cell's walled sides meet, `inner_corner`
(modelled along the north and west sides) replaces both straights. Where two
room cells wall off two sides of a cell outside the room (a corner of the room
that juts out), `outer_corner` stands on that outside cell, along its north and
west sides, facing away from it. Corners are optional; without them each side
gets a `straight`. Wall styles use the same frame as `straight`. Kit entries
usually do the turning and re-centring (`turns: 3` and an offset in
`packs/scifi_pack.ron`).

A wall style can name its own `inner_corner` and `outer_corner` (with `sides`
only). Two walled sides of a cell pair into a corner when their styles name the
same corner model, so a family of styles (panelled walls with and without
windows, say) shares its corners, and a room painted in that family gets
matching corners instead of the plain ones.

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
- **Posed prop**: `poses: [(suffix: "_lid", axis: X, degrees: -110.0)]` turns
  every node of the model whose name ends with the suffix about its own axis
  once the model loads, so one mesh can also serve as an open chest
  (`chest_open` in the bundled pack reuses `chest`).
- **Ceiling prop**: add `hang: Some(0.0)` to a prop entry to hang it from the
  ceiling: the model's top sits that far below the floor of the storey above.
  It is placed over any room cell (not on top of other props) and other props
  never stand on it.
- **Light-emitting prop**: add `light: Some((color: (1.0, 0.6, 0.25), intensity:
  150000.0, range: 10.0, offset: (0.0, 0.45, 0.8)))` to a prop entry for a point
  light in the model's local space (linear RGB, lumens, world units). Put it
  just in front of or above the flame: the pack's flames are not emissive, so
  they glow (and bloom) only where their own light hits them. `shadows: true`
  in the light makes it cast shadows, which is costly; keep it to a few.
- **Lighting**: tweak `lighting` in the pack manifest and restart the game; no rebuild is
  needed. `dungeon-cli view set --position ... --look-at ...` and `dungeon-cli
  screenshot --clean` make repeatable comparison shots.
- **Stair style**: append `(id: "Spiral", label: "Spiral stairs", asset:
  "stairs_spiral", pick_half_height: 2.5, ramp: Some(...))` to `stairs.styles`,
  with `length`, `width` and `run` when the model is not one tile square.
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
  - `Open`: nothing is placed. The cell is open air that still belongs to its
    room, so the room's boundary gets walls; paint an upper storey with it
    (bundled style `Air`) to give a tall room two-storey walls around a
    balcony. It must be `safe_spawn: false` and has no corner piece.

  Add `corner: Some((asset: "floor_moss_corner", cuts: SW))` to allow cut
  corners, with `quarters: Some("floor_moss_small")` when the recipe has no
  2x2 small pieces, or `open: false` for a transition piece.

The id, label and index of every prop, wall style, stair style and floor style
form the remote protocol and the saved level format; stairs are saved with their
style id, and a level saved without one uses the first style. Prop, wall style
and stair style ids (and floor style labels) must stay distinct when case and
punctuation are ignored;
validation rejects `"Door"` next to `"door"`. **Lists are append-only**: never
reorder or remove entries, or existing levels will change meaning.

### What stays hard-coded

- Cell y is stored in world units, so `grid.floor_step` must be a whole number.
- Junction walls are vertex-centred, with arms spanning half an edge.
- Wall sections span a full edge; the editor turns them for Z edges (and, with
  `sides`, to face their room).
- Stairs rise one `floor_step` and cover their style's `length` cells along the
  ascent; the opening in the floor above is one cell, over the base.
- Corner pieces are `tile / 2` quarters, and a cell has at most one corner. An
  open cut needs an outer room corner, removes the right triangle with legs of
  half a tile, and opens both full wall edges at that corner.
- Sun shadow maps (4096 texels, four cascades out to 250 units) and the prop
  gallery thumbnails' own point light and ambient level. Thumbnails share the
  manifest's tonemapping and exposure, and their lights scale with the exposure.
- Editor overlays, camera, UI and the playtest character.

### Checking a pack

```sh
DUNGEON_PACK=path/to/pack.ron cargo test -p game external_pack_check
```

This loads the pack, checks that every referenced model exists, and compares
the manifest's numbers with the model bounds: the stair under-floor against
`tile` and `floor_surface`, the plain straight wall against `walls.height`, and
every stair style's model against its `run`, `width`, `pick_half_height` and
`ramp`, and every floor corner piece against `tile / 2`. It also checks that every
prop has a readable model. Under plain `cargo test` it checks the pack
`.cargo/config.toml` names. The rest of the test suite runs against the bundled
manifests whatever `DUNGEON_PACK` says, so it stays hermetic.
