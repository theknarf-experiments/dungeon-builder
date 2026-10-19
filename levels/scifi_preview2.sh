#!/bin/zsh
# Recreates scifi_pack/Preview_2.png, a white panelled corridor under an orange
# padded vault, on a running editor:
# `cargo run -- --headless --size 1920x1080 --pack packs/scifi.ron &`, then
# `levels/scifi_preview2.sh` and `dungeon-cli screenshot --clean shot.png`.
c() { ./target/debug/dungeon-cli --compact "$@"; }
r() { out=$(c "$@" 2>&1) || echo "FAILED: $* -> ${out:0:160}"; }
c level clear >/dev/null 2>&1
# One cell wide, eleven long. The walls' "sloped ceiling" styles put a window
# wall with padded panes on top of each panelled wall, tilted in toward the
# middle, where the Black ceiling hangs a box over the slopes' top edges.
r room create 0 0 0 10
r ceiling Black 0 0 0 10
for z in 0 1 2 3 4 5 6 7 8 9 10; do r wall 0 $z west SlopePanel; r wall 0 $z east SlopePanelDivided; done
r wall 0 9 west SlopePanelBroken; r wall 0 8 west SlopePanelWindow; r wall 0 5 west SlopePanelWindow
r wall 0 8 east SlopePanelWindow; r wall 0 5 east SlopePanelWindow; r wall 0 2 east SlopePanelWindow
r wall 0 0 north SlopePanel; r wall 0 10 south SlopePanel
# A wide lamp at the top of every wall section.
for z in 0 1 2 3 4 5 6 7 8 9 10; do r prop mount wall_top_light 0 $z west; r prop mount wall_top_light 0 $z east; done
# A standing and a fallen barrel, a cable across the floor, and a pipe rack at
# the far end.
r prop place barrel -1.2 31.5; r prop place barrel_lying -0.4 31.6 --degrees 75
r prop place cable_long 0 35.5 --degrees 8
r prop place pipe_holder 0.7 1.5 --rotation 1
r lighting Corridor
r view set --position 0.3 1.25 39.5 --look-at -2.4 1.45 29.5 --fov 58.7
