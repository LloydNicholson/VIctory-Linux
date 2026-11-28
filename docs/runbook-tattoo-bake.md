# Runbook: shop tattoos and faces baked wrong (handover, 2026-11-28)

For the next Claude session picking this up. Everything below was observed in this session unless marked
as a guess.

## The problem

In the tattoo shop (Right Arm, *Cherry Blossoms & Clouds*), the three styles (Outline 1/3, Shaded 2/3,
Colored 3/3) draw wrong on the player: pink/green/yellow **block noise** over the torso and arm, or
**bare skin**. Which style fails changes from run to run. People's **faces** are affected too: coloured
speckles (cashier at the counter), or smooth, low-detail, shiny skin.

## What is going on (established)

- Tattoos are **decorations**. The title does *not* paint them every frame. It **bakes** them once, when
  the selection changes, into 2048x2048 skin targets (`PS_BakeDecorations_*`, `BAKE_PIXEL_SHADERS` in
  `crates/victory-gpu/src/draw.rs`). Faces are baked the same way.
- The bake shader picks its source textures (the tattoo art) **by index** from the heap. Whatever the
  slot holds at that moment is baked in and kept until the next bake.
- Proof: frame dump `/mnt/gen3-nvme/victory-capture/tattoo-bake/frame-1935-22-0x9bf484d0-2048x2048-f27.png`
  is a bake that worked (the blossoms are in it). In other runs the same bake gets nothing or another
  texture's bytes.
- So it's a **timing race**: the source texture must be on the card, complete, and actually shown in
  its slot when the bake draw runs.
- `draw.rs` already has machinery for this: an early texture pass before each bake
  (`VICTORY_BAKE_TEXTURES_MS`, 1500) and `bake_exact`. The comment there describes the same bug from an
  earlier run ("coloured specks all over the waitress's face").

## Current state

- **Branch:** `claude/tattoo-styles-display-290d4d`, in worktree
  `.claude/worktrees/tattoo-styles-display-290d4d`. Based on `dev` at `ddc5200d`. **Not pushed.**
  The user's rule: every push goes to `origin` **and** `forgejo`.
- **Commits on the branch, oldest first:**
  - `61ad9cd5` `VICTORY_MAKE_HOST_WRITTEN`: **failed**, reverted by `4bf77e60`.
  - `12e70727` **Fix 1, kept.** An upload recorded for a bake now waits for title memory at its refresh
    even with `VICTORY_TEXTURE_NO_WAIT=1`. Before, the refresh skipped busy memory "for a frame later",
    after the bake had already read it. Uses a `Staging::bake` flag in `texture.rs`, because `BAKING` is
    thread-local and refreshes run on the submitting threads. `VICTORY_BAKE_WAITS=0` turns it off. The
    bake log line gained `refreshes_waited_for_bakes`.
  - `8b68e0da` Fix 2: **failed**, reverted by `ed0a37fe`.
  - `70827fd3` (on `claude/tattoo-ops-listing`, made from this branch's tip in the worktree
    `.claude/worktrees/tattoo-bake-runbook-9e7cb9`): the ops listing fix above. Diagnostics only.
    `claude/tattoo-styles-display-290d4d` can fast-forward to it.
- **The exe the launcher runs** is `~/Apps/victory-linux/target/x86_64-pc-windows-msvc/diag/victory.exe`.
  Rebuilt 2026-11-28 05:53 from `70827fd3` (fix 1 + ops listing fix; checked: FLIPS 0, WAITS 1;
  `.so` 9,896 bytes, unchanged). That build has not been played yet. **Check it before trusting it:**
  `strings <exe> | grep -c VICTORY_BAKE_FLIPS` must print `0` and
  `strings <exe> | grep -c VICTORY_BAKE_WAITS` must print `1`. If FLIPS is `1`, rebuild (see Build).
- **Best result so far (fix 1 alone, clips 054040/054119):** Outline and Colored **correct**. Shaded is
  block noise. Faces have no speckles but look smooth.

## What was tried and failed (don't repeat)

| Attempt | Result |
|---|---|
| `VICTORY_KEEP_SHOWN=1` instead of the conf's `2` (launcher "Tattoo test 1") | Only changes what fills the gap (noise or nothing). Not the cause. |
| `VICTORY_LAZY_TEXTURES=0` | Not run: 55,470 textures (about 20 GB) would be made, more than the 16 GB card holds. |
| Make host-written textures picked by index (`61ad9cd5`) | Worse: empty layers, noisy faces. About 1,500 mostly depth textures (format 53) made empty. |
| Fix 2 (`8b68e0da`): before a bake, wait up to 250 ms and flip slots waiting on earlier submissions; read partly streamed textures at once | Worse: shiny/smooth player face, noisy cashier face, all three styles broken. 384 slots flipped. |

## Open questions / next steps

1. **Shaded style still noise with fix 1.** Guess: the bake reads a stand-in that
   `VICTORY_KEEP_SHOWN=2` puts in a slot, or a slot not yet made. Fix 2 shows that flipping slots
   right before a bake is the wrong lever. **Capture a bad bake before changing code:**
   - Launcher entry **"Tattoo bake dump"** (`play-tattoo-bake.conf`): Meta+F8 lists 12 frames to dump
     (`VICTORY_CAPTURE_TRIGGER_FRAMES=12`), into `/mnt/gen3-nvme/victory-capture/tattoo-bake`.
   - Last time the dump made each frame take about 2.5 s (the clip line shows 1529 ms/frame) and the
     user couldn't change style in time. Better: pick Shaded first, then press Meta+F8 and switch
     Shaded -> Outline -> Shaded. Or raise the frame count.
   - The ops listing of the bake frame came out nearly empty (`frame-1935-ops.txt`, 5 lines).
     **Fixed** (`70827fd3`, branch `claude/tattoo-ops-listing`): lines of two frames interleave while
     one is presented, and `capture::op` made the file again (`File::create`, truncating) at every
     switch, so only the last stretch survived. It now truncates only the first time a frame is seen and
     appends after. Earlier dumps' small listings (1928-30, 1935, 1938) are truncated, not quiet frames.
   - Then look at the bake draw's heap slots: are they `null`, a stand-in, or the right texture?
     Branch `diag/hdr-nan-capture` has `VICTORY_PICK_STORY`, which logs the heap slots a program's
     material record names.
2. **Smooth faces.** Guess: baked from a partly streamed texture (small mips only). Fix 2's
   "read partial at once" half was reverted together with the flips; it might be fine on its own.
   Untested.
3. When it works: decide with the user whether fix 1 goes to `dev` / a PR (the user's PRs go to
   avatarmanz), and push to both remotes.

## Automated runs (2026-11-28 06:10 on, branch `claude/tattoo-ops-listing`)

The user allowed stopping and starting the game at will. Claude drives it itself:

- **Live pad:** `VICTORY_PAD_FILE=<path>` (diagnostics builds) holds what the file lists on pad 1, merged with a real
  pad: `A B X Y LB RB LS RS Up Down Left Right Menu View`, `LT RT` or `LT=0.5`, sticks `LX= LY= RX= RY=` (-1..1, up
  positive). `~/.local/share/victory-proton/tools/pad.sh hold|set|clear|tap|shot` writes it.
- **Pictures:** touching `<capture folder>\shot` saves the next presented frame (`shot-frame.txt` names it), whatever
  window is in front. `pad.sh shot <name>` -> `<capture>/shots/<name>.jpg`.
- **Route:** `tools/tattoo-route.sh` from a fresh start: wait, A (start screen), A (after the load), turn the camera
  (shop is behind the player), walk in, at the counter hold LT then Y (Tattoos & Piercings), Right Arm, RB (Standard).
  First item: Man's Ruin, Outline; D-pad Down/Up changes style.
- **Bake log:** `VICTORY_LOG_BAKES=1` writes every bake draw (any frame) to `<capture>/bakes.txt` and saves its
  targets as `bake-<frame>-*.png`. Configs: `play-tattoo-auto.conf` (bake log + live pad), `play-tattoo-slots.conf`
  (plus 2 trigger frames with every draw's picked slots, `VICTORY_LIST_SLOTS`).

### Findings (06:25)

- Reproduced on Man's Ruin: Outline and Colored right; **Shaded = purple/brown noise over the whole arm and chest**,
  unchanged minutes later.
- The albedo bake target (2048x2048 f27) is the same for Colored and Shaded (211 pixels differ) and holds the line
  art; the four f28 targets are always empty.
- Switching styles again makes **no new bakes**, yet only Shaded is noise. So the style is chosen when the skin is
  drawn, from a texture picked by index, and that texture is what's broken. The bake is not the cause for Shaded.
- Run 2 (Back, Eastern Dragon): Shaded = heavy block noise over the whole back. Run 3 (Man's Ruin): **Shaded and
  Colored both correct.** So it's a race, not a fixed per-style bug.
- In the menu frames the 2048x2048 bake targets (f27/f28) are not read by any draw at all: the skin must read a
  copy (likely BC-compressed by the title after the bake). Colored vs Shaded frame listings
  (`frame-5654/5655` Colored, `5911/5912` Shaded, run 3) differ in ~200 slots each way, mostly dynamic ones, so the
  plain diff doesn't single out the style texture.
- The `go` trigger can now be used repeatedly in one run (`afe3db98`).
- Next: find the pass that turns the bake target into what the skin reads (a copy or compute dispatch reading
  the bake target right after the bake), then catch a failing run and look at that texture's slot (null, a
  `VICTORY_KEEP_SHOWN` stand-in, or not uploaded). An A/B with `VICTORY_KEEP_SHOWN=0` should turn noise into bare
  skin if a stand-in is what shows.
- Route caveat: the walk in `tattoo-route.sh` drifts between runs (run 2 ended at the water cooler). Check the
  shots; at the counter, hold LT and confirm "TATTOOS & PIERCINGS (Y)" before pressing Y. Wait ~15 s for the menu
  before pressing Down, or presses get lost.

## How to work with the user's setup

- **Play:** the user plays from the desktop launcher (`~/.local/share/applications/victory-linux.desktop`,
  right-click actions for tests). Settings: `~/.local/share/victory-proton/play-linux.conf` (its
  `SWITCHES` include `VICTORY_TEXTURE_NO_WAIT=1`, `VICTORY_KEEP_SHOWN=2`, `VICTORY_PORT_DESCRIPTORS=1`).
  A test = a conf that sources `play-linux.conf` and appends to `SWITCHES`, plus a `[Desktop Action]`.
  Back up the desktop file first; earlier backup: `victory-linux.desktop.bak-before-tattoo`.
- **Evidence:** Meta+F8 records a 15 s clip into `play-shots/<session>/clip-HHMMSS.mp4`. The user's
  screenshots are `*-mark.jpg` there. `play-shots/current` names the session.
  Log: `play-logs/<session>.log`. Contact sheet:
  `ffmpeg -i clip.mp4 -vf "fps=1,scale=640:-1,tile=3x5" -frames:v 1 out.png`.
- **Useful log lines:**
  - `grep "decoration bake"` gives bake counts and the fix-1 counter.
  - `grep "slots that showed a texture"` gives stand-in counts.
- **Build (only with the game closed):**
  - **Is the game running?** `if pgrep -f 'victory\.exe run' >/dev/null; then echo running; fi`.
    Do NOT use `pgrep ... | grep -v pgrep | head -1 && ...`: it always succeeds.
  - **Exe:**
    `source ~/.local/share/victory-proton/env.sh; export CARGO_TARGET_DIR=$HOME/Apps/victory-linux/target; cargo build --locked --profile diag -p victory --features diagnostics --bin victory`
  - **Helper `.so`, in a NEW shell without `env.sh`** (otherwise it comes out 2.7 KB, broken, and
    `play.sh` refuses to start):
    `sh crates/victory-hle/unix/build.sh $HOME/Apps/victory-linux/target/x86_64-pc-windows-msvc/diag`.
    It must be about 9.9 KB.
  - **Unit tests:** `cargo test -p victory-gpu --target x86_64-unknown-linux-gnu` does not build on
    Linux (errors in `list.rs:2003` and `resource.rs:641`, which predate this work).
- **Memory notes:** `~/.claude/projects/-home-rustbucket-Apps-victory-linux/memory/tattoo-noise.md` has
  the full timeline. `pages-so-clean-shell.md` has the `.so` rule.

## Leftover launcher entries

`tattoo1`, `tattoo2` (KEEP_SHOWN tests, done), `tattoodump` (3-frame dump), `tattoobake` (12-frame
dump). `play-tattoo3.conf` is marked FAILED and has no launcher entry. Remove the rest when done.
