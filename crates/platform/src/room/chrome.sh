#!/bin/bash
# Chrome for agents: it says in words what is on its pages, and every screen has a profile of its own.
exec /usr/bin/google-chrome-stable --force-renderer-accessibility --no-first-run --no-default-browser-check --disable-sync --password-store=basic \
  --disable-features=Translate,MediaRouter --disable-gpu --user-data-dir="$HOME/.cache/rancor/chrome${DISPLAY//:/-}" --window-size=1260,760 "$@"
