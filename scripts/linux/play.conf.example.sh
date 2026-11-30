# play.conf (a shell file play.sh sources): what play.sh runs. Copy to ~/.local/share/victory-proton/play.conf (or anywhere) and edit.
NAME="VIctory-Linux"
REPO="$HOME/Apps/VIctory-Linux"
EXE="$REPO/target/x86_64-pc-windows-msvc/diag/victory.exe"
# Shader cache and save data inside the Proton prefix.
CACHE_DIR='C:\victory-cache'
DATA_DIR='C:\victory-data'
PROTON="$HOME/.local/share/Steam/compatibilitytools.d/Proton-CachyOS Latest"
# The game folder as Windows sees it (Z: is /), and the host folder it lives on (shared into the runtime).
GAME='Z:\path\to\the\game'
MOUNT=/path/to/the/drive
# The Vulkan driver: empty for the system's. For moving mouths, build the patched RADV (scripts/linux/build-radv.sh),
# put the path it prints here, and add RADV_VICTORY_CU_MODE=1 VICTORY_HALF_VIEWS=1 to SWITCHES below.
DRIVER_JSON=""
# Extra arguments for victory.exe's run, e.g. "--console series-s": the Series S profile (renders 1280x720 and
# upscales; on a 16 GB card the Series X profile runs out of card memory outdoors and some ground draws black).
RUN_ARGS=""
# Screenshots while you play (play-shots/), minutes apart; 0: none.
SHOT_EVERY_MIN=3
# scripts/play.ps1's switches (no ray tracing), with VICTORY_CARD_STEPS=0: on Linux (and on some Windows cards) card
# steps hand back wrong skinned meshes (stretched slabs over people, faces lost; 7900XTX issue #13), at little speed.
# VICTORY_TOLD_HOLES=1: placeholders known without asking Wine, which cannot answer (115 -> 108 ms a frame).
# VICTORY_CARD_STEPS=1: the title's small fills of upload memory done on the card (106 -> 88 ms); 2 is the one that
# breaks skinned meshes. Renderer ports 2, 5 and 6 (VICTORY_PORT_DESCRIPTORS/CBV/GUARD): 79.7 -> 69.7 ms. Port 1
# (VICTORY_PORT_CONSTANTS=1) leaves the picture black under Proton: keep it off.
# VICTORY_OUTPUT=1920x1080 VICTORY_RENDER_SCALE=1.0 (not set here): the title renders for a 1080p output, 90 -> 80 ms,
# but its menus' buttons come out oversized; VICTORY_RENDER_SCALE=0.5 alone keeps them but smears (the upscaler).
# VICTORY_HALF_VIEWS=1 (mouths move) is left out: on the stock RADV the main characters' mouths come out distorted with
# it (see DRIVER_JSON above for the fix).
# VICTORY_SHOW_AFTER=0 (play.ps1 has 1): with 1 a texture new to its slot shows a 1x1 grey stand-in until its upload has
# run, a frame or more, and trees lose their leaves for those frames where they come into view (the boat checkpoint's
# mangroves: whole frames without leaves at the cut; 0: none, stand-ins 90117 -> 0, same fps). The device-loss guard
# that matters, VICTORY_SHOW_NEW_LATER (on by default), stays.
# Port 2 alone (VICTORY_PORT_DESCRIPTORS=1, with 5 and 6 on): 89.7 -> 87.5 ms in the house of the first island, with
# ~20 warnings a second of "a view record ... no store told of (found by the fallback)": drop it if textures flash.
# For a 16 GB card (RX 9060 XT/9070 XT class) with resizable BAR on; leave both out on cards with less memory, where
# they take the textures' room:
# VICTORY_CARD_BUFFERS_MIN_MB=1: title buffers of 1-4 MiB also get their copy in the card's memory (the default on a
# 16 GB card is 4 MiB and up), so the card, not the thread that prepares submissions, looks for what shaders wrote in
# them: 106.8 -> 93.0 ms on the deck, ~100 MB more of the card.
# VICTORY_WINDOWS_BAR_MB=4096: our copies of loose title memory go in the card's memory (written through the BAR)
# instead of the PC's memory shared with the card: 7.0 -> 3.5 GB of that, the card 11.5 -> 13.8 GB, 83.6 -> 81.2 ms in
# the kitchen; ~1 GB fewer textures get a copy on the card. Drop it if textures go blurry or black outdoors.
# VICTORY_DSP_PASS=4 VICTORY_DSP_PASS_GAIN=4: phone callers audible. Their voices go through the audio DSP's short
# "phone speaker" convolution, which the runtime leaves silent; 4 passes those (impulse responses up to 65536 floats)
# through dry, 4x louder (2 was still soft). Room reverbs stay silent as before.
# VICTORY_DIRECT_PROTECT=1: the write guards on title memory (blocks made read-only to see the title's writes) change
# their protection with victory_pages.so's own mprotect instead of Wine's VirtualProtect, which takes Wine's lock of
# all memory (that the title's write faults take too): ~1,250 changes a frame, 63 -> ~29 ms of thread time, frames
# 2-3% faster (boat checkpoint, alternated runs), pictures the same. Needs victory_pages.so built from this tree.
# FSR 4 (not set here: it needs AMD's DLLs): VICTORY_FSR_4K=quality (or balanced, performance) and
# VICTORY_FIDELITYFX_DIR=<Windows path, e.g. Z:\home\you\fidelityfx> naming a folder with AMD's signed
# amd_fidelityfx_upscaler_dx12.dll (FidelityFX SDK 2.x) serve the title's upscaling with AMD's PC FSR 4 on the card
# (Series X profile, 4K output; quality renders 2560x1440). Under Proton-CachyOS 11 on an RX 9060 XT the SDK offers
# FSR 4.1.1 and it runs; it looks far cleaner than the title's own upscaler or the Series S profile, at about the
# same frame rate. Without the DLL or an FSR 4 provider the run stops at start and says why.
# VICTORY_WC_NO_BACK=1: what shaders write into title memory the title asked for as write-combined (64 KiB and up)
# stays on the card instead of being copied back each frame; the console's CPU does not read such memory back. Series
# X, FSR 4 quality, parked outdoors, one run switching it every 10 s (13 + 13 phases in the world): 74.7 -> 70.4 ms a
# frame, faster in 13 of 13 neighbouring pairs; copying back 19-24 -> ~9 ms. Picture checked in that scene only.
# Ported from crashbashash/VIctory-proton (ScarLight #356).
# VICTORY_CARD_BUFFERS_MIN_KB=64: title buffers from 64 KiB up (not only from 1 MiB) get their copy in the card's
# memory, so the card, not the CPU, looks for what shaders wrote in them: 31.5 MB a frame compared on the CPU -> none.
# Series X, parked outdoors, separate runs at 1 MiB / 256 KiB / 64 KiB: 69.8 / 68.1 / 66.1 ms; picture the same, VRAM
# 13.0 of 15 GB on a 16 GB card. Wins over VICTORY_CARD_BUFFERS_MIN_MB.
# VICTORY_MESH_X_ONLY=1: indirect mesh dispatches run as (x, 1, 1), as the console runs them (its mesh dispatches are
# one-dimensional). Without it the near ground's terrain colour draws, whose records leave y and z 0, run empty and the
# sand within ~30-40 m of the player is flat grey. Series X, frozen save on the beach, two alternated off/on pairs:
# grey every time without, textured sand every time with; the rest of the picture and the frame rate the same.
# VICTORY_SUBMIT_FRAMES=0: a present returns only once its own frame is sent. Needed with VICTORY_THIN=1: the frame's
# lists are translated, and the title memory they read is copied, on threads of ours after the title's calls; with
# the default (1) the title went on into the next frame first, and whole passes (the water, the haze) went now and
# then. Top view of a town save, 25 s scored for flicker: 8-21% of frames with the default, 2-3% with 0 (as with THIN
# off). Moving A/B on the bench save: mean frame +0.7 ms, slowest tenth +7 ms.
# VICTORY_RAY_OFF=all (not set here): the title still sends its ray-tracing passes while the structure builder is off,
# so they trace empty structures; leaving them out is ~20% faster (boat checkpoint 104 -> 84 ms) and takes the white
# blotches of reflections off some floors, at the cost of the passes' own look. The title's rtDynamicShadows=false
# setting changes nothing. VICTORY_BVH_BUILDER=1 (real structures) ran at ~5 fps in the apartment and darker.
SWITCHES="VICTORY_TEXTURE_NO_WAIT=1 VICTORY_RELAY=2 VICTORY_WIDE_BACK=1 VICTORY_CARD_REHASH_RUNS=1 VICTORY_JOIN_COPIES=1
VICTORY_INDIRECT_WINDOW=1 VICTORY_RELAY_COPY=1 VICTORY_CARD_STEPS=1 VICTORY_INDIRECT_BATCH=2 VICTORY_MAP_THREADS=1
VICTORY_TITLE_PRIORITIES=0 VICTORY_CARD_AWAKE=1 VICTORY_SHOW_AFTER=0 VICTORY_AMBIENT=0.8 VICTORY_D3D12_DRED=light
VICTORY_THIN=1 VICTORY_JOIN_PARTS=8 VICTORY_UPLOAD_AHEAD=1 VICTORY_TOLD_HOLES=1
VICTORY_PORT_DESCRIPTORS=1 VICTORY_PORT_CBV=1 VICTORY_PORT_GUARD=1
VICTORY_CARD_BUFFERS_MIN_MB=1 VICTORY_WINDOWS_BAR_MB=4096 VICTORY_DSP_PASS=4 VICTORY_DSP_PASS_GAIN=4 VICTORY_DIRECT_PROTECT=1
VICTORY_WC_NO_BACK=1 VICTORY_CARD_BUFFERS_MIN_KB=64 VICTORY_MESH_X_ONLY=1 VICTORY_SUBMIT_FRAMES=0"
