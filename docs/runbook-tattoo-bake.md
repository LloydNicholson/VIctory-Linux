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

## PICK UP HERE (2026-11-28 evening, stopped by the user before the A/B of the root-view fix)

**Root cause found (strong evidence, fix NOT yet A/B-tested).** Branch `claude/tattoo-ops-listing`, tip `58f730b7`
(not pushed: push to origin AND forgejo). The launcher exe (`target/x86_64-pc-windows-msvc/diag/victory.exe`) is built
from it, so **the fix is on in the launcher now**.

- The bare tattoo is a bake that draws nothing. The art is NOT the problem: in-list read-back of the art right before
  the bake draw is identical in failing and good bakes (1024 BC7 art 0.765 non-zero, 512 one 0.720).
- The bake's mesh shader (`d4111a6e6ea49d91`) reads its geometry through **root SRV 3**. Root SRVs are bound as
  one-view tables of the host copy (`draw.rs root_srv_table`), sized to what is left of that copy after the address.
  Outside title buffer objects the copy is the address's 4 MiB window, so the view ends at the next 4 MiB line;
  reads past it return zeros. **Every item bake with 0x40000-0x60000 bytes left came out zero (bare); every one with
  0x150000+ left was right** (6 logged runs; two ambiguous frames where two bakes share a frame). Where the title's
  buffer lands relative to the grid is random, hence the run-to-run randomness.
- **Fix (58f730b7, on by default):** `draw.rs root_window`: a root view whose copy ends less than 4 MiB past its
  address is bound to `shadow::find(address, 4 MiB)` (a window spanning the next cell). `VICTORY_ROOT_REACH_KB=0`
  turns it off; the log line "a root view's host copy ended soon after its address" counts it.
- The evening's art changes are now **opt-in** (no effect in A/B): `VICTORY_BAKE_REUPLOAD=1`,
  `VICTORY_BAKE_SUBMIT_READ=1`, `VICTORY_PRELUDE_HOLDS=1`, `VICTORY_BAKE_RECHECK=0`.

**Session check 18:30 (light log, fix on, one session):** 26 bakes (Torso, Back, Man's Ruin Colored + Shaded, then
13 arm tattoos x 2 styles), **0 empty atlases**; visit montage all right (`/mnt/gen3-nvme/victory-capture/ab3/`).
The two light-log runs without the fix (17:15, 17:22) each had a bare item (Torso / arm). Frame rate unchanged
(median 15.0 fps vs 15.2 and 15.4 without the fix). The longer window is bound ~2 million times in a few minutes
(most root views, not just the bake's): memory cost not measured yet. Still to do for certainty: the plain-speed A/B.

**A/B started 19:00, stopped by the user after 2 runs** (old-1 fix off: all right; fix-1: all right; montages in
`ab3/`). The user keeps the fix on (launcher exe) and watches the tattoos in normal play instead. Note: since then the
game resumes in a bathroom (another save point), so `tools/tattoo-route.sh` no longer reaches the shop.

**Next (in this order):**
1. A/B, alternating, same exe, plain speed: `play-tattoo-plain.conf` (fix on) vs `play-tattoo-plain-old.conf`
   (`VICTORY_ROOT_REACH_KB=0`). Aim for 4+ runs each. Without the fix, plain runs failed 5 of 6 today. Montages:
   `tools/ab-finish.sh ../ab3/<name>` puts them in `/mnt/gen3-nvme/victory-capture/ab3/`.
2. If the fix side still fails: run `play-tattoo-light.conf` (`VICTORY_LOG_BAKES=2`, light log that does not hide the
   bug) and check the `buffer ... root3 at <addr>+<len>` lines (len = bytes the copy reaches; should now be >= 0x400000)
   and `snap-*-atlas-*after-last-level.png` means (0 = bare bake).
3. Watch for a cost: more 8 MiB windows for root views near a 4 MiB line (memory line in the log, fps).
4. Then: runbook + memory, release build check (`cargo check -p victory-gpu` was clean), push only if asked.

**How a run goes:** `tools/ab-start.sh <conf>` restarts the game, walks the route (`tools/tattoo-route.sh`) and one step
in (shot n1). The walk-in varies (door panels, NPCs, sometimes past the shop); steer with `tools/pad.sh hold "LY=1
LX=.." secs` / `RX` turns and shots until LT shows "TATTOOS & PIERCINGS (Y)" in front of the cashier, then
`tools/ab-finish.sh <name>` (visits Torso, Back, Right Arm Colored + Shaded). Never walk behind the counter or
press LT on the artist (staff refuse service). `tools/tattoo-cycle.sh` steps through 12 arm tattoos in one session.
Stop the game by PID (`ps -eo pid,args | grep '[v]ictory\.exe run'`), not `pkill -f` (it kills the calling shell).

**Diagnostics added this evening** (all `VICTORY_LOG_BAKES`): per bake draw the art read back in-list before the draw
(`snapshot ... nonzero` lines for BC7), every buffer it reads hashed at record/submission vs the card's copy
(`buffer` lines), slot fates (`fate`), art memory share non-zero (`~mem`), card descriptor bases in atlas dumps;
`=2` is the light mode. Configs: `play-tattoo-auto2.conf` (full log + 2-frame listing on `go` + PRELUDE_HOLDS),
`play-tattoo-light.conf`, `play-tattoo-plain.conf`, `play-tattoo-plain-old.conf`.

## A/B RESULT (2026-11-28 15:45): the 13:00 "fix" does NOT fix it

Plain config (no bake log), alternating, same exe (tip `13dd1903`); montages in `/mnt/gen3-nvme/victory-capture/ab/`:

| Run | Torso | Back | Arm Colored | Arm Shaded |
|---|---|---|---|---|
| old-1 (`VICTORY_BAKE_RECHECK=1`) | ok | ok | bare | bare |
| fix-1 (default) | bare+shiny | bare+shiny | bare+shiny | bare+shiny |
| old-2 | bare | ok | ok | ok |
| fix-2 | bare | ok | ok | ok |

So cause 3 below is **not** shown to be the cause (the 3 of 3 good runs were luck), and fix-1 shows the
"bare + shiny skin everywhere" mode again. Not known whether `3e626da4` (bake slots skip the recheck; prelude
uploads set `holds`) made that mode likelier: one run. Consider reverting `3e626da4`'s behaviour (the `holds`
change makes `texture::unchanged` true for more textures, so the pass leaves more alone) before anything else.
Next: a FAILING run with the bake log on (`play-tattoo-auto.conf`), then the `fate` of the art slots in the zero
bake. The bake target f27 is all zeros in bad bakes; why the art reads empty is still open.

## WHERE IT STOOD (2026-11-28 13:00; superseded by the A/B result above)

**Thought fixed in tests (wrong, see above).** Branch `claude/tattoo-ops-listing`, tip `3e626da4`, **not pushed** (push to origin AND forgejo).
The launcher exe (`target/x86_64-pc-windows-msvc/diag/victory.exe`) is built from that tip. Shop visits (Torso
Winged Tiger, Back Battle Royale, Right Arm Man's Ruin Colored + Shaded) came out right in **3 of 3 runs** with
the tip: two with the bake log, one with `play-tattoo-plain.conf` (no bake log, closest to normal play). Before the
last fix, the first bake after the menu opened came out bare in about one run in three, also with the bake log on.

Three causes, each with a fix on by default (switch in brackets turns it off):
1. **Late upload of the atlas from title memory** (another thread's list, submitted after the bake's copy):
   first uploads go in the list's prelude, and one is left out at submission if lists submitted earlier copied
   into every level of the texture (`0ba98f0d`; `VICTORY_FIRST_UPLOAD_PRELUDE=0`, `VICTORY_PRELUDE_SKIP=0`).
   Narrowed to first uploads of wholly copied textures, which fixed the "bare and shiny skin" regression.
2. **Art slots waiting behind thousands of queued textures**: the bake draw's slots (words of its small table
   buffers that name texture views) are queued at the bake and served first by the pass before it
   (`62aed8aa`, `00b347b0`, `01469328`; `VICTORY_BAKE_SLOTS_FIRST=0`).
3. **Art upload in a list submitted after the bake's** (`3e626da4`; `VICTORY_BAKE_RECHECK=1` restores the old
   behaviour): the pass skipped an art slot as "rechecked, unchanged" (memory fingerprint equal to the one taken when
   an upload was *recorded*). Lists are recorded on several threads, so that upload could still be waiting in
   another list; the bake then sampled an empty texture. Evidence: in the bad bakes the bake target f27 was all zeros
   at the end of the frame, while the same lists' dispatches and tables were identical to good bakes. Now a bake's
   own slots skip the recheck shortcut: left alone only when `texture::unchanged` says the host copy holds these
   bytes from an upload **already submitted**, otherwise uploaded again in the bake's own list. Also fixed with it:
   uploads moved to the prelude never set the host copy's `holds`, so `unchanged` found every such texture changed.

**Diagnostics added** (bake log, `VICTORY_LOG_BAKES=1`): `bakes.txt` now lists the dispatches of bake lists (blur,
mips, BC3 compression) with their tables, and for bake draws and those dispatches the slots picked by index, each
with `fate` (what the pass before the bake did with it: uploaded / unchanged / recheck: unchanged / tabled / not
mapped / ...), whether it is queued, and what the host heap holds. Copy lines name the source's host copy.
The compute steps read through tables (no by-index slots).

**Not checked / open:**
- Only 3 runs with the fix. If a tattoo still comes out bare: run `play-tattoo-auto.conf`, find the zero atlas
  (`snap-*-after-last-level.png` with mean 0), then look at the `fate` of the art slots (1024x1024 BC7 `Placed`) in
  that frame's bake lines.
- Failure 1 of the 09:45 list (atlas overwritten by other textures' bytes, block noise) was not seen in today's
  later runs; writer never found.
- Seen in passing, not looked at: pineapple lamps green in one run (yellow in others); boxers plain grey in the plain
  run (blue plaid in others). Probably texture streaming / stand-ins, not the bake.
- Performance: a bake now reads its art slots' whole memory to compare (`unchanged`) instead of a 48 KiB
  fingerprint; a few textures per bake.

**Driving the game** (route found again 10:30-12:50): `tools/tattoo-route.sh` ends at the shop door (r5). From
there, by shots: walk in, find the cashier at the counter (left of the entrance from inside), stand in front of the
counter, hold LT until "TATTOOS & PIERCINGS (Y)" shows, then `tools/tattoo-menu.sh` (montage `shots/menu.jpg`).
The walk-in varies run to run (NPCs block the door). Leaving the menu with B puts the player behind the counter;
restart instead of walking back (NPC fights).

## WHERE IT STOOD (2026-11-28 09:45, history)

**Branch** `claude/tattoo-ops-listing` (worktree `.claude/worktrees/tattoo-bake-runbook-9e7cb9`), **not pushed**
(push to origin AND forgejo). The launcher exe (`target/.../diag/victory.exe`) is built from its tip (`beead0da`):
**behaviour = before this session's upload changes**, plus diagnostics that only act with `VICTORY_LOG_BAKES=1` /
other opt-in switches. Last check of that exact build was cut short (not yet verified in a run).

### Proven
- Pipeline per bake: `PS_BakeDecorations` (pixel `c0a7fe77b1862e10`) into 2048 f27/f28 targets -> compute BC3
  compression (`95988cc1e16f1d89`) into a 512x512 R32G32B32A32_UINT scratch -> CopyTextureRegion, level by level,
  into a 2048x2048 BC3 **atlas** (12 levels). Atlas objects are made fresh or reused per bake; addresses are reused.
- The player's skin draw is `indirect kind 10 [mesh 5bd95fdec765c0d6, pixel 398971d1222d8f95]` (found with the
  8-bit texel trace). It reads the atlas through ~13 view-heap slots that view the **atlas object itself** (format
  78), bindless (`Srv s3+0`), and the host slots point at the atlas's current host copy.
- In-list snapshots (`snap-*`, taken in the bake's own list right after the level-0 copy) show the atlas **equal to
  the compressed source, with the right art**, in almost every bake. So bake -> compress -> copy works.

### The failures seen (they vary run to run; several can appear in one run)
1. **Atlas overwritten after its copy** with other textures' bytes (normal maps, terrain) -> block noise. Same host
   texture object, no write by any instrumented path (inline/prelude/pre-copy uploads, zeros, prefill), **no pool
   piece overlap** (pool overlap check logged 0). Writer still unknown.
2. **Late inline upload** (proven by log): another thread's list uploads the new atlas from title memory after the
   bake's copy was submitted. Fix written (`VICTORY_FIRST_UPLOAD_PRELUDE=1` + `VICTORY_PRELUDE_SKIP=1`), but see 5.
3. **Empty bake** (compressed source black) in one run with the speed-ups off -> bare skin.
4. **Stand-in in the slot** (`VICTORY_KEEP_SHOWN=2`): with KEEP_SHOWN=0 the noise turns into bare skin, so
   keep-shown only decides what a not-ready slot shows; it is not the root cause.
5. **Bare + shiny skin everywhere**: appeared only after the submission-time upload skip existed (on by default for
   a while). Likely a regression of mine (a texture the title copies only some levels into, e.g. streamed mips, lost
   the upload its other levels needed). The skip is now **opt-in** (`VICTORY_PRELUDE_SKIP=1`). Not yet verified that
   shiny is gone with defaults: **first thing to check next time**.

### Ruled out
- Placed views over atlas memory (none in BC3); stale host slots (all slots = current host copy); pool reuse
  (overlap check 0); first-upload-prelude causing crashes (the title crashes at `+0x2215c35` / `+0x23cf683` came from
  runs with `VICTORY_SLOT_CHECK=1`, one with the fix off: **don't use VICTORY_SLOT_CHECK**).

### Next steps
1. Run `play-tattoo-auto.conf` (defaults + bake log) twice: confirm no shiny mode; note which failures remain.
2. Failure 1 (unknown writer): find WHEN the atlas changes. Idea: each present, read back a small level (e.g. level 6,
   1 KB) of the recent atlases and log the first frame its hash differs from the snapshot; then look at what ran in
   that frame (go-trigger listing). Candidates not instrumented yet: alias/"Through" copies, twin copies, resolves,
   texback, raw-twin UAV views.
3. Failure 2: make the skip safe: leave an upload out only when the earlier copy wrote **every** level of the
   texture (track levels per resource in `copied_into`), then turn it on by default again.
4. Failure 3: the original bake-before-art problem (fix 1 `12e70727` covers NO_WAIT=1 only).

### Tools (all in `~/.local/share/victory-proton/`)
- `tools/tattoo-route.sh`: launch-to-counter in ~90 s (polls the log; walk ends by the counter; check `shots/r5.jpg`,
  then steer with `tools/pad.sh`. If LT says "TATTOO ARTIST", step left: `pad.sh hold "LX=-1 LY=0.4" 1.0`,
  `hold "RX=-1" 0.35`, `hold "LY=0.7" 0.7`). **Never walk behind the counter** (wanted level); avoid bumping NPCs
  (fights).
- `tools/tattoo-menu.sh`: LT+Y, Torso, Back, Right Arm Standard (Man's Ruin Outline -> Colored -> Shaded), shots
  t1-t4 + atlas dump after each -> `/mnt/gen3-nvme/victory-capture/tattoo-bake/shots/menu.jpg`.
- In `tattoo-bake/`: `bakes.txt` (bakes, `copy` lines with level, `write` lines = writes into atlases, `atlas frame`
  lines with slots and pool piece), `snap-*` (in-list after-copy, colour + `-alpha`), `atlas-*` (on demand, touch
  `tattoo-bake/atlas`), `bake-*`.
- Configs: `play-tattoo-auto.conf` (defaults + bake log + live pad), `-fix1` (FIRST_UPLOAD_PRELUDE=1), `-safe`
  (KEEP_SHOWN=0 NO_WAIT=0 PORT_DESCRIPTORS=0), `-nopool`, `-trace` (8-bit texel trace; one run lost the device),
  `-slots`, `-vkdebug` (Vulkan validation: playable at ~9 fps, only driver noise seen).


## The decoration pipeline and what breaks (07:00-08:10, automated runs)

**Pipeline, per bake** (one frame, one list; frame listing 5198, run of 06:40):
1. `PS_BakeDecorations` (pixel `c0a7fe77b1862e10`, mesh `d4111a6e6ea49d91`) draws into five 2048x2048 targets
   (f27 albedo + four f28, which stay empty here).
2. Compute `dc33a831d92addd1`, `13dfdd3b1136e407`, `88994c3496045f51`: process the albedo target and build its mips.
3. Compute `95988cc1e16f1d89`, once per level: BC3 compression, written as **512x512 R32G32B32A32_UINT** (one texel =
   one 4x4 block).
4. After each level: **CopyTextureRegion uint -> a 2048x2048 BC3 (f78) atlas, 12 levels.** Every bake writes a
   **new** atlas object; old ones are released and their addresses reused.
5. The skin draws read the atlas. The bake targets themselves are never read by the skin.

**Dumps** (`VICTORY_LOG_BAKES=1`, BC decoding added): the bake target and the compressed uint source are always
right. In bad runs the **atlas** is zeros (pale/bare skin) or other textures' bytes (block noise).

**Cause 1, confirmed:** a list recorded on another thread does an **inline first upload** of the new atlas from title
memory, recorded before the bake's copy marked it host-written, but submitted after the copy. The diagnostic
"an inline upload recorded before another list's copy wrote the texture runs after it" named exactly the atlas
objects (18 times in a bad run).
- Fix attempt (`59b1408f`): first uploads go in the prelude, where an upload of a texture that a list submitted
  earlier copied into is left out at submission. With it the atlas is right at the copy frame (10-11 skips per run).
  **Now off by default** (`f09a9866`, `VICTORY_FIRST_UPLOAD_PRELUDE=1` to turn on): two of five runs with it on ended
  in a crash in the title's code (write to address 0 at `+0x2215c35` and `+0x23cf683`), which no earlier run had.
  Not proven to be the cause.

**Cause 2, open:** in two runs with the fix on, the atlas was right at the copy frame and the screen was still pale.
Likely: the skin reads the atlas through a **placed view** at the atlas's memory. `resource::texture_at` makes a
separate host texture for each placed view; `resource::alias_of` links one to a GPU-written texture at the same
address only for targets/UAVs (`TARGETS_AT`), **not copy destinations**, so the placed view is filled from title
memory. The existing "HERO LEAD" warning (`texture::placed_in_host_written`) only fires when the view is made after
the copy (0 times in these runs). Next:
- log the skin draw's atlas slot (placed view vs object, its host texture) in a bad run;
- if so, link placed views to host-written copy destinations at the same address (the `Through` / alias copy
  machinery in `texture.rs` already copies between formats of one texel width; BC3 view over a BC3 atlas is the same
  format).

**Run of 08:10 (cause-1 fix on, `play-tattoo-fix.conf`):** Torso and Back right, Right Arm bare.
- **Placed-view hypothesis: not supported.** No BC3 (f77/f78) view is placed over any atlas's memory; the views
  there are BC7/BC1 ones left by textures that held that memory before.
- **The atlas dumps don't match the screen**: at their copy frames Torso's atlas was black and Right Arm's held other
  textures' bytes, yet Torso drew right. So the dump either reads the atlas before the frame's copy has run, or the
  skin reads a different texture. The earlier "atlas right at the copy frame" observations can't be trusted for
  timing either. The late-inline-upload warnings (cause 1) come from the log and still stand.
- Next: find the skin draw itself and the slot it picks the decoration from (by-index pick in the ped shader;
  `VICTORY_LIST_SLOTS` did not decode it), and read that texture after the frame has run.

**Other diagnostics added:** `<capture>\atlas` dumps recent atlases at the next present; bake log records copies
into BC textures with their level; ops listing no longer truncated; `go` trigger re-armable.

**Tools:** `tools/tattoo-route.sh` (polls the log: A on the start screen, waits out the loading fly-over at 7-12k
draws, A when the world is up at ~5.5k; ~90 s launch to shop). The walk itself still drifts (time of day, spawn
camera): check `r5.jpg`, then steer with `pad.sh` until LT shows "TATTOOS & PIERCINGS (Y)". `tools/tattoo-menu.sh`
then visits Torso / Back / Right Arm Colored + Shaded and dumps the atlases. Configs: `play-tattoo-check.conf`
(bake log + live pad + slot listing + `VICTORY_SLOT_CHECK=1`; the slot check found no stale descriptors).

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
