#!/bin/zsh
# Rebuilds the sample 2 remake on a running editor: `cargo run -- --headless &` then `levels/kaykit_sample2.sh`.
c() { ./target/debug/dungeon-cli --compact "$@"; }
r() { out=$(c "$@" 2>&1) || echo "FAILED: $* -> ${out:0:160}"; }
c level clear >/dev/null 2>&1
# A square hall, 4 cells each way. The store room occupies the three back cells of
# the west column; everything else on the ground floor is open hall.
r room create 1 0 3 3; r room create 0 3 1 3
r room create 0 0 0 2
# The store room's east wall faces the camera: a door in the middle and torch-lit
# scaffold sections either side.
r wall 0 1 east Door; r wall 0 0 east Scaffold; r wall 0 2 east Scaffold
r prop mount torch_mounted 1 0 west --along 1.4; r prop mount torch_mounted 1 2 west --along -1.4
# The hall's front and right sides are open; the back wall ends in a scaffold window.
for x in 0 1 2 3; do r wall $x 3 south Open; done; for z in 0 1 2 3; do r wall 3 $z east Open; done
r wall 3 0 north WindowClosedScaffold; r floor Dirt 0 3 3 3
# The balcony on top of the store room; stone stairs climb the back wall to its
# back end, landing on the cell beside it.
r room create 0 0 1 0 --height 4; r room create 0 0 0 2 --height 4
r stairs add 2 0 --rotation 1 --style Stone
r wall 0 1 east Railing --height 4; r wall 0 2 east Railing --height 4; r wall 0 2 south Railing --height 4
r wall 1 0 south Railing --height 4; r wall 2 0 south Open --height 4; r wall 2 0 east Open --height 4
# Open air over the rest of the hall keeps the walls two storeys tall.
r room create 1 1 3 3 --height 4; r room create 0 3 1 3 --height 4; r room create 3 0 3 1 --height 4
r floor Air 1 1 3 3 --height 4; r floor Air 0 3 0 3 --height 4; r floor Air 3 0 3 0 --height 4
for z in 0 1 2 3; do r wall 3 $z east Open --height 4; done; for x in 0 1 2 3; do r wall $x 3 south Open --height 4; done
r wall 2 0 north Arch --height 4; r wall 3 0 north Arch --height 4
r prop mount shelf_small_candles 2 0 north --height 4 --along 1.4
# Balcony props, front to back: table with plates, the open gold chest, a crate with a jug.
r prop place table_small 0.0 8.4 --height 4; r prop place plate_stack -0.3 8.6 --height 4; r prop place bottle_A_green 0.4 8.0 --height 4
r prop place chest_gold_open 0.0 4.2 --height 4 --rotation 1; r prop place coin_stack_small 1.2 6.3 --height 4
r prop place box_small -0.4 -0.6 --height 4; r prop place bottle_C_brown -0.4 -0.6 --height 4; r prop place barrel_small 0.7 0.6 --height 4
# Hall props: crates and barrels in front of the store room wall, a broken table out
# front, a stool with a candle and keyring at the foot of the stairs.
r prop place box_large 3.4 9.6; r prop place box_small 3.4 9.6; r prop place box_small 5.0 9.0; r prop place chest 5.0 9.0 --rotation 1
r prop place barrel_large 3.6 6.4; r prop place bottle_B_green 5.2 7.5; r prop place bottle_A_green 5.7 7.9
r prop place table_long_broken 8.2 12.0 --rotation 1; r prop place stool 3.8 12.6
r prop place stool 11.4 5.0; r prop place keyring 11.4 5.0; r prop place candle 11.6 4.8
r show-all on; r view set --position 47 29 39 --look-at 6 3.5 6 --fov 18
