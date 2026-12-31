#!/bin/sh
# Records the catalog preview, asciiverse/tspace.cast: 100x30, `tspace --demo`
# (eight bots, the camera on the fight): eleven seconds in each of three
# arenas, the middle one Red against Blue. 20 frames a second keep the file
# under the site's limit of 25 MiB. The seeds are lively ones, found with `cargo test --release scout`.
# Runs asciinema in a detached tmux pane, so nothing from this terminal gets
# in; a throwaway HOME keeps the session log out of the way.
#
#   cargo build --release && asciiverse/record-preview.sh
set -eu
cd "$(dirname "$0")/.."
out=asciiverse/tspace.cast
tmp=$(mktemp -d)
trap 'tmux -L tspace-rec kill-server 2>/dev/null || true; rm -rf "$tmp"' EXIT
rm -f "$out"
cat > "$tmp/reel.sh" <<'REEL'
fly() { tspace --demo --quit-after 11 --mute --fps 20 --skill hard "$@"; }
fly --arena carousel --seed 20
fly --arena causeway --teams --seed 25
fly --arena warren --seed 29
REEL
tmux -L tspace-rec new-session -d -s rec -x 100 -y 30 \
  "env -i PATH=$PWD/target/release:/usr/bin:/bin:/snap/bin HOME=$tmp USER=player LOGNAME=player \
     TERM=xterm-256color COLORTERM=truecolor LANG=C.UTF-8 \
   asciinema rec --window-size 100x30 --idle-time-limit 2 \
     --capture-env TERM,COLORTERM,LANG --title 'tspace' \
     --command 'sh $tmp/reel.sh' $out"
sleep 37
# the header would name the scratch script
sed -i '1s#"command":"[^"]*"#"command":"tspace --demo"#' "$out"
ls -la "$out"
