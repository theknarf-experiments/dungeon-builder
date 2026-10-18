#!/bin/zsh
# Rebuilds the sample 2 remake on a running editor: `cargo run -- --headless &` then `levels/kaykit_sample2.sh`.
c() { ./target/debug/dungeon-cli --compact "$@"; }
r() { out=$(c "$@" 2>&1) || echo "FAILED: $* -> ${out:0:160}"; }
c level clear >/dev/null 2>&1
# Ground floor: an open hall 5 cells wide and 3 deep, with the stair base and its
# landing in the back row right of an enclosed store room.
r room create 0 1 4 3; r room create 3 0 4 1
# The store room under the balcony: three cells along the back wall. Its front
# wall faces the camera with the door and torch-lit scaffold sections.
r room create 0 0 2 0
r wall 1 0 south Door; r wall 0 0 south Scaffold; r wall 2 0 south Scaffold
r prop mount torch_mounted 0 0 south --along 1.4; r prop mount torch_mounted 2 0 south --along -1.4
# The hall's front and right sides are open; the back wall ends in a scaffold window.
for x in 0 1 2 3 4; do r wall $x 3 south Open; done; for z in 0 1 2 3; do r wall 4 $z east Open; done
r wall 4 0 north WindowClosedScaffold; r floor Dirt 0 3 4 3
# The balcony on top of the store room, reached by stone stairs along the back wall.
r room create 0 0 2 0 --height 4
r stairs add 3 0 --rotation 1 --style Stone
for x in 0 1 2; do r wall $x 0 south Railing --height 4; done
r wall 3 0 south Open --height 4; r wall 3 0 east Open --height 4
# Open air over the rest of the hall keeps the walls two storeys tall.
r room create 0 1 4 3 --height 4; r room create 4 0 4 1 --height 4
r floor Air 0 1 4 3 --height 4; r floor Air 4 0 4 0 --height 4
for z in 0 1 2 3; do r wall 4 $z east Open --height 4; done; for x in 0 1 2 3 4; do r wall $x 3 south Open --height 4; done
r wall 3 0 north Arch --height 4; r wall 4 0 north Arch --height 4
r prop mount shelf_small_candles 3 0 north --height 4 --along -1.2
# Balcony props.
r prop place table_small -0.4 0.2 --height 4; r prop place plate_stack -0.7 0.4 --height 4; r prop place bottle_A_green 0.0 -0.2 --height 4
r prop place chest_gold_open 4.0 -0.6 --height 4 --rotation 0; r prop place coin_stack_small 2.6 0.4 --height 4
r prop place box_small 7.3 -0.9 --height 4; r prop place bottle_C_brown 7.3 -0.9 --height 4; r prop place keg 6.0 0.6 --height 4 --rotation 1
# Hall props: crates and barrels against the store room wall, a broken table out front,
# a stool with a candle and keyring at the foot of the stairs.
r prop place box_large -0.6 3.6; r prop place box_small -0.6 3.6; r prop place box_small 0.9 5.0; r prop place chest 0.9 5.0 --rotation 1
r prop place barrel_large 3.0 4.2; r prop place bottle_B_green 2.0 6.3; r prop place bottle_A_green 2.6 6.6
r prop place table_long_broken 7.0 9.0 --rotation 1; r prop place stool 5.4 10.2
r prop place stool 13.2 5.6; r prop place keyring 13.2 5.6; r prop place candle 13.4 5.4
r show-all on; r view set --position 43 25 36 --look-at 8 2.5 6 --fov 18
