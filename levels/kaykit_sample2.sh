#!/bin/zsh
# Rebuilds the sample 2 remake on a running editor: `cargo run -- --headless &` then `levels/kaykit_sample2.sh`.
c() { ./target/debug/dungeon-cli --compact "$@"; }
r() { out=$(c "$@" 2>&1) || echo "FAILED: $* -> ${out:0:160}"; }
c level clear >/dev/null 2>&1
r room create 0 0 3 3
for x in 0 1 2 3; do r wall $x 3 south Open; done; for z in 0 1 2 3; do r wall 3 $z east Open; done
# The scaffolded door sits on the west wall under the balcony, flanked by torches.
r wall 0 0 west DoorScaffold; r wall 0 1 west Scaffold; r wall 3 0 north WindowClosedScaffold; r floor Dirt 0 3 3 3
r prop mount torch_mounted 0 0 west --along -1.5; r prop mount torch_mounted 0 0 west --along 1.5
# One L-shaped balcony: the west strip overlaps the north strip at the corner cell.
r room create 0 0 1 0 --height 4; r room create 0 0 0 3 --height 4
r stairs add 2 0 --rotation 1 --style Stone
r wall 0 0 south Railing --height 4; r wall 1 0 south Railing --height 4; r wall 2 0 south Open --height 4; r wall 2 0 east Open --height 4
for z in 1 2 3; do r wall 0 $z east Railing --height 4; done; r wall 0 3 south Open --height 4
r prop mount shelf_small_candles 2 0 north --height 4 --along 0.8
r prop place table_small 0 8 --height 4; r prop place plate_stack -0.3 8.2 --height 4; r prop place bottle_A_green 0.4 7.6 --height 4
r prop place chest_gold 0 2 --height 4 --rotation 1; r prop place coin_stack_small 0.5 3.6 --height 4
r prop place keg 0.3 -0.3 --height 4 --rotation 1; r prop place box_small 1.2 5.0 --height 4; r prop place bottle_C_brown 1.2 5.0 --height 4
r prop place box_large -0.9 7.0; r prop place box_small -0.9 7.0; r prop place box_small -0.5 9.6; r prop place chest -0.5 9.6 --rotation 1
r prop place barrel_large 1.6 9.2; r prop place bottle_B_green 1.2 11.0; r prop place bottle_A_green 1.9 11.3
r prop place table_long_broken 5.5 11.6 --rotation 1; r prop place stool 4.0 12.6; r prop place stool 9.6 9.2; r prop place keyring 9.6 9.2; r prop place candle 9.4 9.4
# Two-storey walls: the rest of the upper footprint is a second room of open air,
# so its boundary gets walls; the sides facing the camera stay open and the
# edges it shares with the balcony carry the railing.
r room create 1 1 3 3 --height 4; r room create 3 0 3 1 --height 4
r floor Air 1 1 3 3 --height 4; r floor Air 3 0 3 0 --height 4
for z in 0 1 2 3; do r wall 3 $z east Open --height 4; done; for x in 1 2 3; do r wall $x 3 south Open --height 4; done
r wall 3 0 north Arch --height 4
r show-all on; r view set --position 41 25 34 --look-at 6 2.5 6 --fov 18
