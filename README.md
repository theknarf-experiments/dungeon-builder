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
