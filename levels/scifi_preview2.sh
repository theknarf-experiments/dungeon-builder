#!/bin/zsh
# Recreates packs/scifi_pack/Preview_2.png, a white panelled corridor under an orange
# padded vault, on a running editor:
# `cargo run -- --headless --size 1920x1080 --pack packs/scifi_pack.ron &`, then
# `levels/scifi_preview2.sh` and `dungeon-cli screenshot --clean shot.png`.
c() { ./target/debug/dungeon-cli --compact "$@"; }
r() { out=$(c "$@" 2>&1) || echo "FAILED: $* -> ${out:0:160}"; }
c level clear >/dev/null 2>&1
# One cell wide, eleven long. The walls' "sloped ceiling" styles put a window
# wall with padded panes on top of each panelled wall, tilted in toward the
# middle, where the Black ceiling hangs a box over the slopes' top edges.
# Five cells long. At the far end the hallway bends right: the left wall
# curves round across the end and the corridor carries on out of sight.
r room create 0 0 0 5; r room create 0 0 3 0
r ceiling Black 0 0 3 5
for z in 0 1 2 3 4 5; do r wall 0 $z west SlopePanel; done
for z in 1 2 3 4 5; do r wall 0 $z east SlopePanelDivided; done
for x in 0 1 2 3; do r wall $x 0 north SlopePanel; done
for x in 1 2 3; do r wall $x 0 south SlopePanelDivided; done
r wall 3 0 east SlopePanel; r wall 0 5 south SlopePanel
r wall 0 5 west SlopePanelBroken; r wall 0 4 west SlopePanelWindow
r wall 0 5 east SlopePanelWindow; r wall 0 3 east SlopePanelWindow
# A wide lamp at the top of every straight wall section.
for z in 1 2 3 4 5; do r prop mount wall_top_light 0 $z west; done
for z in 2 3 4 5; do r prop mount wall_top_light 0 $z east; done
for x in 1 2 3; do r prop mount wall_top_light $x 0 north; done
# A standing and a fallen barrel, a cable across the floor, and a pipe rack
# in the bend.
r prop place barrel -1.2 13.5; r prop place barrel_lying -0.4 13.6 --degrees 75
r prop place cable_long 0 17.5 --degrees 8
r prop place pipe_holder 0.5 -0.6 --degrees 45 --free
r lighting Corridor
r view set --position 0.3 1.25 21.4 --look-at -2.4 1.45 11.4 --fov 58.7
