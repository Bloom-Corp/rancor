# Starts T3 Code in the room, and fetches first what is missing. Runs as the agent, on a screen of its own.
set -u; log=/tmp/t3-$DISPLAY.log
npm install -g --no-fund --no-audit t3@latest >$log 2>&1 || command -v t3 >/dev/null || { echo "T3 Code could not be fetched"; exit 1; }
for p in claude:@anthropic-ai/claude-code codex:@openai/codex; do
  command -v "${p%%:*}" >/dev/null || npm install -g --no-fund --no-audit "${p#*:}" >>$log 2>&1
done
# What agents should know about this place, unless somebody has written something else there.
for f in ~/.claude/CLAUDE.md ~/.codex/AGENTS.md; do
  [ -e "$f" ] || { mkdir -p "$(dirname "$f")"; printf '%s\n' "This is a Linux room of Rancor on a Windows computer. There is a screen (\$DISPLAY) the user can watch: chrome <address> & opens a browser on it, and other programs with windows work too. The folders in /work are the user's own. There is no sudo." > "$f"; }
done
# When it ends by itself, this place ends too, and Rancor sees that.
up=$PPID
( t3 serve --host 127.0.0.1 --port @port@ /work >$log 2>&1; kill $up ) &
for _ in $(seq 1500); do
  grep -aq "server is ready" $log && exit 0
  kill -0 $! 2>/dev/null || { echo "T3 Code did not start"; exit 1; }
  sleep .2
done
echo "T3 Code did not start"; exit 1
