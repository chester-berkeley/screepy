#!/usr/bin/env bash
set -euo pipefail

screepy --version
test -e /usr/share/man/man1/screepy.1.gz
test -e /usr/share/man/man1/screepy-open.1.gz
test -e /usr/share/bash-completion/completions/screepy
test -e /usr/share/fish/vendor_completions.d/screepy.fish
ls /usr/share/zsh/*/_screepy

export XDG_RUNTIME_DIR
XDG_RUNTIME_DIR=$(mktemp -d)
chmod 700 "$XDG_RUNTIME_DIR"
export WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman

sway -c /dev/null >"$XDG_RUNTIME_DIR/sway.log" 2>&1 &
sway_pid=$!
for _ in $(seq 100); do
  [ -S "$XDG_RUNTIME_DIR/wayland-1" ] && break
  sleep 0.1
done
export WAYLAND_DISPLAY=wayland-1

screepy daemon >"$XDG_RUNTIME_DIR/screepy.log" 2>&1 &
daemon_pid=$!
sleep 2
screepy screen
sleep 2

status=0
if ! ls "$HOME"/Pictures/Screenshots/*.png; then
  cat "$XDG_RUNTIME_DIR/sway.log" "$XDG_RUNTIME_DIR/screepy.log"
  status=1
fi
kill "$daemon_pid" "$sway_pid" 2>/dev/null || true
exit "$status"
