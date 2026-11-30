#!/bin/bash
# scenes/run.sh <tag> [scene ...] [VAR=v ...]: the scene tests. Each scene starts the game on a frozen save
# (C:\victory-scene-<scene>-src, never written: a fresh copy each run), waits until the world is drawn, plays the
# scene's script (pad input, nothing else), and keeps what is needed to tell whether a change broke something or
# changed the frame rate: the log, frame times per 5 s (VICTORY_AB on a dummy switch), screenshots, a short video
# for the flicker count. Then the game is ended and report.py writes summary.json.
#
#   scenes: flyover    the user's town save: the top view that flies down to the player before he spawns
#           apartment  the player's house (Dolores' terrarium); slow camera pan, then a few steps
#           opening    no story save: a new game, the opening arrest cutscene with the credits montage
#   (none named: all three)
#
#   env: CONF=<play conf> (default: the launcher's play-linux.conf)   EXE=<victory.exe> (default: the conf's)
#        OUT=<dir> (default ~/Apps/victory-linux/target/scenes)       PANEL=1 keeps the in-game panel (default off)
#        RUNS=<n> runs of each scene (default 1); RUN_ID=<k>: this run is <scene>-<k> (alternate A/B tags by hand)
#        SCOUT=1: long run (SCOUT_LEN s, default 180), shots every 5 s, no video: to learn a new scene's timeline
#        NOSCRIPT=1: no scripted input (drive the pad by hand through the run's pad.txt)
#        PROFILE=<when>:<s>: perf samples the game for <s> seconds from <when> (seconds since the world, s<n> since
#        the spawn, i<n> since a scripted walk got inside) with ~/.local/share/victory-proton/profile.sh; the hottest functions per thread go to the run's
#        profile.txt (a profiled run's frame times are a little slower: compare them with profiled runs only)
#   VAR=v: switches on top of the conf's (VAR= unsets one).
#
# Compare two tags: scripts/linux/scenes/report.py compare <base tag> <tag>
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
W=$HOME/.local/share/victory-proton; P=$W/compatdata/pfx/drive_c
tag=${1:?tag}; shift
SCENES=(); OVER=()
for a in "$@"; do case $a in *=*) OVER+=("$a") ;; *) SCENES+=("$a") ;; esac; done
[ ${#SCENES[@]} -eq 0 ] && SCENES=(flyover apartment opening)
OUT=${OUT:-$HOME/Apps/victory-linux/target/scenes}; RUNS=${RUNS:-1}
PY=/usr/bin/python3   # has numpy
# Reference pictures for steering (cut from frames of the game): outside the repository (asset policy).
REFS=${SCENE_REFS:-$W/scene-refs}

running() { ps -eo args | grep -qiE '^[Zz]:.*victory\.exe'; }
winid() { wmctrl -l | awk '/\| VIctory/{print $1; exit}'; }
grab() { # grab <file.jpg>: the game window, without taking the focus
  local id; id=$(winid); [ -n "$id" ] || return 1
  ffmpeg -hide_banner -loglevel error -y -f x11grab -window_id "$id" -i :0.0 -frames:v 1 -q:v 3 -vf scale=iw/2:-2 "$1" 2>/dev/null
}
pad() { printf '%s\n' "$1" > "$PADF.tmp" && mv "$PADF.tmp" "$PADF"; }
tap() { pad "$1"; sleep 0.3; pad ""; }   # (run it with & from script: the loop goes on)
later() { (sleep "$1"; shift; "$@") & }   # later <s> <command...>
lum() { # the game window's mean grey, 0-255, from a 16x9 grab
  local id; id=$(winid); [ -n "$id" ] || { echo 0; return; }
  ffmpeg -hide_banner -loglevel error -f x11grab -window_id "$id" -i :0.0 -frames:v 1 -vf scale=16:9,format=gray \
    -f rawvideo - 2>/dev/null | od -An -tu1 -v | awk '{for(i=1;i<=NF;i++){s+=$i;n++}} END{print n ? int(s/n) : 0}'
}
spawn_watch() { # spawn_watch <file> <t0 epoch s>: the seconds from t0 to the end of the first black screen
  local seen=0 v now
  for _ in $(seq 400); do
    [ -n "$(winid)" ] || return   # (the game has ended)
    v=$(lum); now=$(date +%s.%N)
    if [ "$v" -lt 6 ]; then seen=1; elif [ $seen = 1 ] && [ "$v" -gt 20 ]; then
      awk -v a="$now" -v b="$2" 'BEGIN{printf "%d\n", a - b + 0.5}' > "$1"; return; fi
    sleep 0.25
  done
}
drawn_over() { # drawn_over <n>: a 5 s line with at least n draws a frame since the game started
  sed 's/\x1b\[[0-9;]*m//g' "$LOG" 2>/dev/null | grep -a -oE '[0-9.]+ fps, [0-9.]+ ms/frame.* ([0-9]+) draws/frame' \
    | grep -oE '[0-9]+ draws/frame' | awk -v n="$1" '$1>=n{f=1} END{exit !f}'
}

# A scene: KEYS (title screens), DRAWS (draws a frame that mean the world is drawn), LEN (s measured after that),
# SKIP (s left out of the numbers at the start), REC (videos "<from>:<s>,..."), SEGS (parts measured on their own,
# "<name>:<from>-<to> ..."), SHOT (s between shots), and script() for input, called once a second with the seconds
# since the world was drawn and the seconds since the player spawned (-1 before; SPAWN=1 watches for it: the end of
# the black screen after the top view). In REC and SEGS "s<n>" counts from the spawn too; in SEGS "i<n>" from the
# moment a scripted walk got inside (the run's "inside" file). The world's moment comes
# from 5 s log lines, so it is up to 5 s late or early against the game: anything that walks a path goes by the spawn.
scene() {
  KEYS=10:Enter,14:Enter,18:Enter,22:Enter,26:Enter,30:Enter; SHOT=5; SKIP=3; SEGS=; SPAWN=0
  case $1 in
    flyover) DRAWS=1500; LEN=95; SPAWN=1; REC=1:24,s14:20,s54:20; SEGS="top:2-s-2 street:s12-s46 walk:s52-s74"
      # the camera turns slowly round the street (the stick has a dead zone: 0.25 does not turn it, 0.5 slowly), then
      # he walks on for 25 s (the user's bar: 20 fps while walking)
      script() { case $2 in 10) pad "RX=0.5" ;; 48) pad "LY=1" ;; 74) pad "" ;; esac; } ;;
    apartment) DRAWS=1500; LEN=120; SPAWN=1; REC=3:12,s45:20; SEGS="top:2-s-2 inside:i4-i44"
      # spawned leaning on the deck rail: turn to the glass doors, straight to them, left to the clear pane, Y, in;
      # then the camera turns slowly round the room
      # One script with exact sleeps (steps fired from the once-a-second loop drifted and missed the door): see
      # walk_in. Inside from about 30 s after the spawn.
      script() { [ "$2" = 6 ] && walk_in & } ;;
    opening) DRAWS=700; LEN=420; REC=120:20,190:20; SEGS="arrest:45-165 home:180-230 montage:265-420"
      script() { :; } ;;
    *) echo "no scene $1"; return 1 ;;
  esac
  if [ "${SCOUT:-0}" = 1 ]; then LEN=${SCOUT_LEN:-180}; REC=; SHOT=5; SEGS=; fi
  [ "${NOSCRIPT:-0}" = 1 ] && script() { :; }   # (input by hand: write $OUT/<tag>/<scene>/pad.txt)
  return 0
}

walk_in() { # the apartment, from 6 s after the spawn (leaning on the deck rail): to the glass doors and in through
  # their clear pane (the other has blinds and does not open). Steered by the picture (walk.py): timed pushes did
  # not turn the camera the same amount twice.
  local walk="$PY $HERE/walk.py"
  $walk face "$PADF" "$REFS/apartment-doors.png" >> "$D/walk.log" 2>&1 || echo "walk: the doors were not found" >> "$D/walk.log"
  # he leans at the rail in front of the blinds pane; the clear pane is ahead and to his left: straight at it
  pad "LY=1 LX=-0.6"; sleep 2.5; pad "LY=1 LX=-0.5"; sleep 1.2; pad ""
  # "Y OPEN" comes up a moment after he stops, later at a low frame rate (at ~10 fps it came after a Y pressed at
  # 0.6 s and the door stayed shut); standing still meanwhile costs nothing
  sleep 2.5
  tap Y; sleep 2.7                                  # open
  pad "LY=1"; sleep 5.5; pad ""; sleep 1           # in, past the doorway
  # Indoors, looking into the room, the picture's mean grey was 34-43; on the deck 114. Still bright: the door
  # stayed shut (Y too soon), once more.
  local v; v=$(lum)
  if [ "$v" -gt 80 ]; then
    echo "walk: still outside (grey $v), Y again" >> "$D/walk.log"
    pad "LY=1"; sleep 0.4; pad ""; sleep 2; tap Y; sleep 2.7; pad "LY=1"; sleep 5.5; pad ""; sleep 1; v=$(lum)
  fi
  grab "$D/walked-in.jpg"                          # (to check by eye that he is in)
  echo "walk_in_lum=$v" >> "$D/meta.txt"
  if [ "$v" -le 80 ]; then echo $((SECONDS - t0)) > "$D/inside"
  else echo "walk: missed the door (grey $v): no inside part" >> "$D/walk.log"; echo "walk_in=missed" >> "$D/meta.txt"; fi
  pad "RX=0.5"
}

for run in $(seq "$RUNS"); do
for s in "${SCENES[@]}"; do
  scene "$s" || exit 1
  SRC=$P/victory-scene-$s-src; [ -d "$SRC" ] || { echo "$s: no frozen save $SRC"; exit 1; }
  name=$s; [ "$RUNS" -gt 1 ] && name=$s-$run; [ -n "${RUN_ID:-}" ] && name=$s-$RUN_ID
  D=$OUT/$tag/$name; rm -rf "${D:?}"; mkdir -p "$D/shots"; LOG=$D/game.log; PADF=$D/pad.txt; : > "$PADF"
  # The check and the taking of the lock are one step (flock): two runners that looked in the same second both
  # started their games on the same work copy (2026-11-30 12:33).
  exec 9>"$W/game.lock.flock"
  while :; do
    flock 9
    if [ ! -e "$W/game.lock" ] && ! running; then
      LOCKLINE="Scene test $tag/$name, from $(date +%T), pid $$"
      echo "$LOCKLINE, about $(( (LEN + 120) / 60 + 1 )) min" > "$W/game.lock"
      flock -u 9; break
    fi
    flock -u 9; sleep 5
  done
  # Only our own lock goes (a runner that removed any "Scene test" lock on its way out freed another's, 17:52).
  trap 'grep -qF "$LOCKLINE" "$W/game.lock" 2>/dev/null && rm -f "$W/game.lock"' EXIT
  trap 'exit 1' TERM INT
  WORK=$P/victory-scene-work-data; chmod -R u+w "$WORK" 2>/dev/null; rm -rf "${WORK:?}"; cp -a "$SRC" "$WORK"; chmod -R u+w "$WORK"
  (
    . "${CONF:-$W/play-linux.conf}"
    [ -n "${EXE_OVERRIDE:-}" ] && EXE=$EXE_OVERRIDE
    for kv in $SWITCHES; do export "$kv"; done
    [ "${PANEL:-0}" = 1 ] || export VICTORY_PANEL=0
    export VICTORY_AB=5,VICTORY_SCENE_PHASE   # frame times every 5 s; the switch does nothing
    for kv in "${OVER[@]}"; do if [ -z "${kv#*=}" ]; then unset "${kv%%=*}"; else export "$kv"; fi; done
    export VICTORY_KEYS=$KEYS VICTORY_PAD_FILE="Z:${PADF//\//\\}"
    export VICTORY_REPO=$REPO VICTORY_PROTON=$PROTON VICTORY_EXE=$EXE
    if [ -n "${DRIVER_JSON:-}" ]; then
      export VK_ICD_FILENAMES=$DRIVER_JSON VK_DRIVER_FILES=$DRIVER_JSON
      STACK="radv-local $(stat -c %Y "$(sed -n 's/.*"library_path": *"\([^"]*\)".*/\1/p' "$DRIVER_JSON")")"
    else STACK="radv $(stat -c %Y /usr/lib64/libvulkan_radeon.so 2>/dev/null)"; fi
    export VICTORY_HOST_STACK="$STACK proton $(cat "$PROTON/version" 2>/dev/null)"
    export VICTORY_CACHE_DIR=$CACHE_DIR VICTORY_DATA_DIR='C:\victory-scene-work-data' VICTORY_GAME_DIR=$GAME VICTORY_MOUNT=$MOUNT
    { echo "tag=$tag"; echo "scene=$s"; echo "exe=$EXE"; echo "exe_mtime=$(stat -c %y "$EXE")"; echo "started=$(date -u +%FT%TZ)"
      env | grep -E '^(VICTORY|RADV)_' | sort; } > "$D/meta.txt"
    "$W/victory.sh" run "$GAME\\game_scarlett_master.exe" ${RUN_ARGS:-} --execute > "$LOG" 2>&1
    echo "exit $?" >> "$LOG"
  ) &
  t=0; while ! drawn_over "$DRAWS"; do
    sleep 1; t=$((t + 1)); grep -q '^exit' "$LOG" 2>/dev/null && break
    [ $t -gt 420 ] && { echo "$name: the world was not drawn in 420 s"; break; }
  done
  drawn_over "$DRAWS" || t=-1   # (never drawn: the game ended first, or 420 s went by)
  { echo "world=$(date -u +%FT%TZ)"; echo "world_after_s=$t"; } >> "$D/meta.txt"
  rm -f "$D/spawn"; [ "$SPAWN" = 1 ] && spawn_watch "$D/spawn" "$(date +%s.%N)" &
  # Builds beside the game take its processor time: how many 2 s looks found a compiler running.
  touch "$D/.measuring"
  ( n=0; b=0; while [ -e "$D/.measuring" ]; do n=$((n + 1))
      pgrep -x 'rustc|cargo|clang|clang-cl|lld-link|cc1|cc1plus|ld' >/dev/null && b=$((b + 1)); sleep 2; done
    echo "builds_seen=$b/$n" >> "$D/meta.txt" ) &
  declare -A recs=(); for r in ${REC//,/ }; do recs[${r%%:*}]=${r##*:}; done
  t0=$SECONDS; el=-1
  while [ $((SECONDS - t0)) -lt "$LEN" ]; do
    grep -q '^exit' "$LOG" 2>/dev/null && { echo "$name: game ended at $((SECONDS - t0)) s in the world"; break; }
    now=$((SECONDS - t0)); [ $now = $el ] && { sleep 0.2; continue; }; el=$now
    sp=-1; [ -s "$D/spawn" ] && sp=$((el - $(cat "$D/spawn")))
    ip=-1; [ -s "$D/inside" ] && ip=$((el - $(cat "$D/inside")))
    script $el $sp
    if [ -n "${PROFILE:-}" ] && [ -z "${PROFILE_DONE:-}" ] && { [ "${PROFILE%%:*}" = "$el" ] || [ "${PROFILE%%:*}" = "s$sp" ] || [ "${PROFILE%%:*}" = "i$ip" ]; }; then
      ( PERFSUM_THREADS=16 "$W/profile.sh" "scene-profile" "${PROFILE##*:}" >/dev/null 2>&1
        mv "$W/scene-profile.perf.txt" "$D/profile.txt"; mkdir -p "$D/profile"
        mv "$W"/scene-profile.perf.raw "$W"/scene-profile.maps "$W"/scene-profile.ticks* "$D/profile/" 2>/dev/null
        rm -f "$W"/scene-profile.* ) &
      PROFILE_DONE=1; echo "profile=$PROFILE" >> "$D/meta.txt"
    fi
    for k in $el s$sp; do
      [ -n "${recs[$k]:-}" ] || continue
      id=$(winid); [ -n "$id" ] && timeout $((recs[$k] + 20)) ffmpeg -hide_banner -loglevel error -y -f x11grab -window_id "$id" \
        -framerate 30 -i :0.0 -t "${recs[$k]}" -vf scale=iw/2:-2 -c:v libx264 -preset ultrafast -crf 12 "$D/rec-$(printf %03d $el).mp4" &
      unset "recs[$k]"
    done
    [ $((el % SHOT)) = 0 ] && grab "$D/shots/t$(printf %03d $el).jpg" &
  done
  pad ""; echo "ended=$(date -u +%FT%TZ)" >> "$D/meta.txt"; rm -f "$D/.measuring"; sleep 2
  # the parts, "s<n>" put in seconds since the world
  sw=$(cat "$D/spawn" 2>/dev/null); iw=$(cat "$D/inside" 2>/dev/null); segs=
  for g in $SEGS; do
    span=${g#*:}; lo=${span%%-*}; hi=${span#*-}   # (hi may be "s-2": two seconds before the spawn)
    case "$lo$hi" in *s*) [ -n "$sw" ] || { echo "$name: no spawn seen, part ${g%%:*} left out"; continue; } ;; esac
    case "$lo$hi" in *i*) [ -n "$iw" ] || { echo "$name: never got inside, part ${g%%:*} left out"; continue; } ;; esac
    [ "${lo#s}" != "$lo" ] && lo=$((${lo#s} + sw)); [ "${hi#s}" != "$hi" ] && hi=$((${hi#s} + sw))
    [ "${lo#i}" != "$lo" ] && lo=$((${lo#i} + iw)); [ "${hi#i}" != "$hi" ] && hi=$((${hi#i} + iw))
    [ "$hi" -gt "$lo" ] || { echo "$name: part ${g%%:*} is empty ($lo-$hi), left out"; continue; }
    segs="$segs ${g%%:*}:$lo-$hi"
  done
  { echo "segments=${segs# }"; echo "spawn_s=${sw:--}"; } >> "$D/meta.txt"
  # A crash of the process (a fault Wine does not catch) leaves no line in the log: the core dumps of this run.
  st=$(grep -m1 '^started=' "$D/meta.txt" | cut -d= -f2)
  coredumpctl list --no-legend --since "$(date -d "$st" '+%F %T')" 2>/dev/null | grep -i wine | while read -r l; do
    echo "crashed=$l" >> "$D/meta.txt"; done
  pid=$(ps -eo pid,args | grep -iE '^ *[0-9]+ [Zz]:.*victory\.exe' | awk '{print $1}' | head -1)
  [ -n "$pid" ] && kill "$pid" 2>/dev/null
  for i in $(seq 40); do running || break; sleep 1; done
  # A game that hangs on its way out ignores the plain kill, and `wait` then held the lock for good (2026-11-30 14:48).
  if running; then
    pid=$(ps -eo pid,args | grep -iE '^ *[0-9]+ [Zz]:.*victory\.exe' | awk '{print $1}' | head -1)
    echo "$name: the game did not end in 40 s, killed (-9)"; [ -n "$pid" ] && kill -9 "$pid" 2>/dev/null
    for i in $(seq 20); do running || break; sleep 1; done
  fi
  wait
  grep -qF "$LOCKLINE" "$W/game.lock" 2>/dev/null && rm -f "$W/game.lock"; chmod -R u+w "$WORK"; rm -rf "${WORK:?}"
  ls "$D"/shots/*.jpg >/dev/null 2>&1 && magick montage "$D"/shots/*.jpg -tile 4x -geometry 480x270+2+2 "$D/sheet.jpg" 2>/dev/null
  $PY "$HERE/report.py" summary "$D" --skip "$SKIP" | tail -3
done
done
