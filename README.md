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
model and its name. Click a chest, barrel, stacked crates, chair, table, bed, or
pillar, then release **Tab**. Move the preview to the desired position and click
to place. Placement follows the cursor freely, with no grid snapping or
one-prop-per-cell limit. Continue clicking to place more of the same prop.
**R / Shift+R** rotates it by 90 degrees. A green outline marks a valid placement;
a red outline marks a blocked one. The gallery stays visible only while **Tab**
is held; level edits and camera movement are suspended while it is open. **Right-click / Escape** cancels placement.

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

`dungeon-cli` wraps the protocol:

```sh
cargo install --path crates/dungeon-cli   # or: alias dungeon-cli='cargo run -q -p dungeon-cli --'
dungeon-cli catalog                       # prop kinds, wall and floor styles, coordinates
dungeon-cli room create 0 0 5 3           # cells are 4 m tiles; (x, z) is centred at (4x, 4z)
dungeon-cli wall 5 1 east Door            # sides: 0/north = -Z, 1/east = +X, 2/south = +Z, 3/west = -X
dungeon-cli floor Dirt 0 0 2 3
dungeon-cli stairs add 4 3 --rotation 1
dungeon-cli prop place chest 8.5 2.2 --rotation 2
dungeon-cli prop check table_medium 8 2  # dry run with the rejection reason
dungeon-cli spawn set 1 1
dungeon-cli play start && dungeon-cli play move forward --frames 90 && dungeon-cli play state
dungeon-cli level export level.json && dungeon-cli level import level.json
dungeon-cli select wall 5 1 east          # opens the same inspector panel as a click
dungeon-cli screenshot shots/editor.png   # waits for models to load, then captures the view
dungeon-cli state --section editor        # full level as JSON (rooms, walls, stairs, floors, props)
dungeon-cli undo 2
```

Edits made remotely are undoable with **Ctrl/Cmd+Z** like any other, and
rejected actions return the same reason the UI would show (for example
`Prop overlaps a wall`). `--height 4` or `height --level 2` targets another floor.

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
