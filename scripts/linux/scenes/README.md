# Scene tests

Three fixed places in the game, each started from a frozen save, so that a change can be checked for frame rate
and for broken pictures before it goes into the launcher.

| Scene | Save (frozen copy, never written) | What runs | Measured parts |
|---|---|---|---|
| `flyover` | `C:\victory-scene-flyover-src` (the user's town save, 2026-11-29) | the top view over the town, the spawn on a sidewalk, a slow camera turn, then 25 s of walking | `top`, `street`, `walk` |
| `apartment` | `C:\victory-scene-apartment-src` (saved at the stilt house, 2026-11-30 12:14) | the top view over the house, the spawn on its deck, the walk in through the glass door's clear pane (Y), a slow turn round the room | `top`, `inside` |
| `opening` | `C:\victory-scene-opening-src` (no saves at all: a new game) | the opening: logos, the arrest and car (45-165 s), home (180-230 s), the fast-cut credits montage (from ~265 s); no input | `arrest`, `home`, `montage` |

The save copies live in the Proton prefix (`~/.local/share/victory-proton/compatdata/pfx/drive_c`). Each run
copies one to `C:\victory-scene-work-data` and plays from there; the user's own saves and settings are not used.
All three share the user's settings as of 2026-11-30 (texture quality etc.). The game loads the newest of the
story save (`SARC0015`) and the manual save (`SARC0000`); a new game needs both gone. Seconds are counted from the
first 5 s line with enough draws (1,500 a frame; 700 for the opening, which starts on a title card).

## Running

    scripts/linux/scenes/run.sh <tag> [flyover apartment opening] [VAR=value ...]

Defaults: the launcher's `play-linux.conf` (its exe and switches), the in-game panel off. `EXE_OVERRIDE=<exe>`
runs another build; `VAR=value` puts a switch on top of the conf's (`VAR=` takes one out); `RUNS=n` runs each
scene n times; `RUN_ID=k` names this run `<scene>-k` (for alternating two tags). The fly-over and the apartment
take about 2.5 minutes each, the opening about 8.5; the three about 14. The runner waits for `game.lock` and holds it, so it
does not start while someone plays, and ends its own game.

The apartment's walk-in steers by comparing the screen with a reference picture of the glass doors, cut from a
frame of the game; such pictures stay outside the repository (`~/.local/share/victory-proton/scene-refs/`,
`SCENE_REFS=` to move it): `apartment-doors.png` is a 64x36 grey shot facing the doors from the spawn. To make it
again: a `NOSCRIPT=1 SCOUT=1` run, turn the camera until the doors face it, grab the window and
`magick <grab> -resize 64x36! -colorspace gray apartment-doors.png`.

Results go to `target/scenes/<tag>/<scene>/`: `game.log`, `meta.txt` (exe, switches, times), `shots/` (every 5 s),
`sheet.jpg`, `rec-<s>.mp4` (short videos for the flicker count), `summary.json`; the apartment also `walk.log` and
`walked-in.jpg`. `report.py flagged <run dir>` makes before|flagged|after strips of the flicker frames, to look at:
the count alone cannot tell a missing pass from a tip box blinking. `PROFILE=<when>:<s>` takes a perf profile.

## Comparing

    scripts/linux/scenes/report.py compare <base tag> <tag>

prints mean / p90 frame times and fps per scene and part, and a verdict per scene. A scene FAILS when:

- it did not reach the scene, or the log has a crash, a lost card or a watchdog;
- dynamic descriptor tables were refused (each is a draw or dispatch dropped: whole passes missing for a frame);
- more draws a frame are dropped for want of a host pipeline (+0.5 and +10 %);
- the flicker count (single frames that differ from both neighbours) rises by more than 1.5 points;
- fewer draws a frame (less drawn) by more than 10 %;
- error kinds appear that the base did not have; magenta in a shot.

SLOWER means the mean frame is more than 5 % longer. New warning kinds are listed to be looked at, not counted.
`compare-<base>-vs-<tag>/<scene>.jpg` puts the base's shots over the new ones, same seconds, for the eye: the
numbers catch dropped passes and crashes, not every wrong colour.

Intermittent faults (pop-in, black buildings) need several runs: alternate the two tags, at least 3 each
(`RUNS=1`, run the base, then the change, again). One run proves nothing about a fault seen in 2 % of frames.
