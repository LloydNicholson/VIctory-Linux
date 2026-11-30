#!/usr/bin/python3
"""launcher.py [base.conf] [NAME=value ...] [--play] [--fullscreen] [--dry-run]: a settings window before the game
starts.

Opens on the switches of a play.sh conf (default: VICTORY_STATE/play-linux.conf, else VICTORY_STATE/play.conf), lets
you change the console profile, the upscaler (FSR 4 and its preset, the title's own upscaler and its render scale, the
output size), the frame cap, the on-screen panel, the Vulkan driver and any VICTORY_* switch, and on Play writes
VICTORY_STATE/launcher/launch.conf (the base conf, then your changes) and runs play.sh with it, so the lock, logs and
screenshots stay as they are. It always opens on the base conf as it is now: changes last for that start only, unless
saved as a named profile (VICTORY_STATE/launcher/settings.json) and loaded again. play.sh: the one beside this file,
else VICTORY_STATE/play.sh.

No window (the base conf as it is, then the NAME=value arguments; NAME= with nothing after it unsets NAME), play.sh
run in the foreground and its exit code returned, when:
  --play, or VICTORY_LAUNCHER=skip, is given;
  an agent runs it (CLAUDECODE=1 or AI_AGENT set, as Claude Code sets for what it runs), so a scripted start never
    waits on a window nobody sees; VICTORY_LAUNCHER=window shows the window anyway;
  there is no display (neither WAYLAND_DISPLAY nor DISPLAY).
--fullscreen: FULLSCREEN=1 for play.sh (the window's "Fullscreen" box). VICTORY_PLAY_SH: another play.sh (tests).
--dry-run: no window; print the conf it would write (the base conf and the NAME=value arguments) and the command,
start nothing.
Needs the system Python's PySide6 (Fedora: python3-pyside6) for the window only.
"""
import json
import os
import re
import subprocess
import sys
import time
from pathlib import Path

STATE = Path(os.environ.get("VICTORY_STATE") or Path.home() / ".local/share/victory-proton")
HERE = Path(__file__).resolve().parent
LDIR = STATE / "launcher"
SETTINGS = LDIR / "settings.json"
LAUNCH_CONF = LDIR / "launch.conf"

# The title's own display modes (crates/victory-loader/src/resolution.rs MODES).
MODES = ["3840x2160", "2560x1440", "1920x1080", "1664x936", "1280x720"]
FSR_PRESETS = {"quality": 2 / 3, "balanced": 1 / 1.7, "performance": 0.5}

# Switches shown on the Switches tab's "common" view: (group, name, suggested values, what it does). The tooltip adds
# the source's own comment. Numbers are the measurements of the notes in play.conf.example.sh.
COMMON = [
    ("Speed", "VICTORY_THIN", "1, 0", "Faster submissions: list calls written on the title's threads, submissions prepared by ours (parked outdoors 67.4 -> 52.7 ms)."),
    ("Speed", "VICTORY_SUBMIT_FRAMES", "1, 0", "0: a present returns once its frame is sent. Tried against the top-view pop-in with THIN=1: fewer drops, not none (branch popin-submit-frames-0)."),
    ("Speed", "VICTORY_TEXTURE_NO_WAIT", "1", "A texture upload not yet done does not hold up the frame."),
    ("Speed", "VICTORY_RELAY", "2, 1, 0", "How title memory reaches the card (play.ps1's 2)."),
    ("Speed", "VICTORY_RELAY_COPY", "1", "Relay copies over the card's copy queue."),
    ("Speed", "VICTORY_WIDE_BACK", "1, 0", "Copies back across ranges."),
    ("Speed", "VICTORY_CARD_REHASH_RUNS", "1", "Runs of blocks rehashed on the card once."),
    ("Speed", "VICTORY_JOIN_COPIES", "1", "A copy joins the step next to it in its list."),
    ("Speed", "VICTORY_JOIN_PARTS", "8, 4, 1", "Parts of a frame's lists sent to the host as one."),
    ("Speed", "VICTORY_INDIRECT_WINDOW", "1", "Indirect draws clamped a window at a time."),
    ("Speed", "VICTORY_INDIRECT_BATCH", "2, 1", "Indirect draws clamped in batches."),
    ("Speed", "VICTORY_CARD_STEPS", "1, 0, 2", "The title's small fills of upload memory done on the card (106 -> 88 ms). 2 breaks skinned meshes."),
    ("Speed", "VICTORY_MAP_THREADS", "1, 2, 4", "Threads that map a group of pages side by side."),
    ("Speed", "VICTORY_TITLE_PRIORITIES", "0, 1", "0: thread priorities as the title sets them."),
    ("Speed", "VICTORY_CARD_AWAKE", "1", "Keeps the card's clocks up between submissions."),
    ("Speed", "VICTORY_TOLD_HOLES", "1", "Placeholders known without asking Wine (115 -> 108 ms)."),
    ("Speed", "VICTORY_UPLOAD_AHEAD", "0, 1", "Textures read, detiled and copied ahead by our threads (was not faster with THIN=1)."),
    ("Speed", "VICTORY_DIRECT_PROTECT", "1", "Write guards use victory_pages.so's mprotect, not Wine's VirtualProtect (frames 2-3% faster)."),
    ("Speed", "VICTORY_UFFD_GUARDS", "1", "Guards through a userfaultfd (with DIRECT_PROTECT; no fps gain measured)."),
    ("Speed", "VICTORY_WC_NO_BACK", "1", "Shader writes into write-combined title memory stay on the card (74.7 -> 70.4 ms)."),
    ("Speed", "VICTORY_CACHE_FENCES", "1", "Cache fences as device-wide memory fences on the host."),
    ("Memory (16 GB card, resizable BAR)", "VICTORY_CARD_BUFFERS_MIN_KB", "64, 256, 1024", "Title buffers from this size up get a copy in the card's memory (69.8 / 68.1 / 66.1 ms at 1 MiB / 256 / 64 KiB). Wins over MIN_MB."),
    ("Memory (16 GB card, resizable BAR)", "VICTORY_CARD_BUFFERS_MIN_MB", "1, 4", "As MIN_KB, in MiB (106.8 -> 93.0 ms at 1). Leave out on smaller cards."),
    ("Memory (16 GB card, resizable BAR)", "VICTORY_WINDOWS_BAR_MB", "4096, 2048", "Our copies of loose title memory in the card's memory through the BAR (83.6 -> 81.2 ms). Drop if textures go blurry or black outdoors."),
    ("Picture", "VICTORY_MESH_X_ONLY", "1", "Indirect mesh dispatches as (x, 1, 1) as on the console. Without it the sand near the player is flat grey."),
    ("Picture", "VICTORY_SHOW_AFTER", "0, 1", "1: a texture new to its slot shows a grey stand-in until uploaded (trees lose leaves at cuts). 0: none."),
    ("Picture", "VICTORY_KEEP_SHOWN", "2, 1, 0", "What a slot shows while its texture is replaced."),
    ("Picture", "VICTORY_TWIN_EXACT", "1, 0", "Null raw twins kept to the view's own dword (on by default; fixed the tree popping)."),
    ("Picture", "VICTORY_SKIP_PIPELINES", "none", "Pipelines (shader hashes, comma-separated) left out; none: nothing."),
    ("Renderer ports", "VICTORY_PORT_DESCRIPTORS", "1", "Port 2 (89.7 -> 87.5 ms, ~20 warnings a second; drop it if textures flash)."),
    ("Renderer ports", "VICTORY_PORT_CBV", "1", "Port 5."),
    ("Renderer ports", "VICTORY_PORT_GUARD", "1", "Port 6."),
    ("Renderer ports", "VICTORY_PORT_CONSTANTS", "1", "Port 1: leaves the picture black under Proton. Keep it off."),
    ("Diagnostics", "VICTORY_D3D12_DRED", "light, 1", "Device-removed data on, for the device-loss report."),
]
COMMON_NAMES = {c[1] for c in COMMON}
# Switches the Game tab owns; the Switches tab lists them but says where they are set.
GAME_TAB = {
    "VICTORY_FSR_4K", "VICTORY_FIDELITYFX_DIR", "VICTORY_RENDER_SCALE", "VICTORY_OUTPUT", "VICTORY_UPSCALER",
    "VICTORY_FFX_SCALE", "VICTORY_FRAME_INTERVAL_MS", "VICTORY_TITLE_FPS", "VICTORY_PANEL", "VICTORY_PANEL_SCALE",
    "VICTORY_PANEL_STEPS", "VICTORY_AMBIENT", "VICTORY_RAY_OFF", "VICTORY_HALF_VIEWS", "RADV_VICTORY_CU_MODE",
    "VICTORY_DSP_PASS", "VICTORY_DSP_PASS_GAIN",
}


# ---------------------------------------------------------------------------------------------------------------------
# The model: what a launch is made of. Pure Python, no Qt, so --dry-run and tests use it alone.

def read_conf(path):
    """The variables play.sh reads from a conf, as bash sees them after sourcing it."""
    names = ["NAME", "REPO", "EXE", "DRIVER_JSON", "RUN_ARGS", "SHOT_EVERY_MIN", "SWITCHES", "PROTON", "GAME"]
    script = '. "$1" >/dev/null 2>&1; for v in ' + " ".join(names) + '; do printf "%s\\0" "${!v}"; done'
    out = subprocess.run(["bash", "-c", script, "_", str(path)], capture_output=True, check=True).stdout
    values = dict(zip(names, out.decode(errors="replace").split("\0")))
    return values


def parse_switches(text):
    """SWITCHES as play.sh splits it (on whitespace) into an ordered {name: value}."""
    out = {}
    for word in text.split():
        name, _, value = word.partition("=")
        if name:
            out[name] = value
    return out


def default_base_conf():
    for name in ("play-linux.conf", "play.conf"):
        if (STATE / name).is_file():
            return STATE / name
    return STATE / "play.conf"


def default_play_sh():
    if os.environ.get("VICTORY_PLAY_SH"):
        return Path(os.environ["VICTORY_PLAY_SH"])
    for p in (HERE / "play.sh", STATE / "play.sh"):
        if p.is_file():
            return p
    return HERE / "play.sh"


def win_to_host(path):
    """Z:\\a\\b -> /a/b (Proton's Z: is /); anything else unchanged."""
    if re.match(r"^[zZ]:\\", path):
        return "/" + path[3:].replace("\\", "/")
    return path


def console_of(run_args):
    m = re.search(r"--console[ =](\S+)", run_args or "")
    return m.group(1) if m else "series-x"


def with_console(run_args, console):
    rest = re.sub(r"\s*--console[ =]\S+", "", run_args or "").strip()
    return (f"--console {console} " + rest).strip() if console != "series-x" else rest


class Launch:
    """A launch: the base conf's values with the user's changes on top."""

    def __init__(self, base_conf):
        self.base_conf = Path(base_conf)
        self.base = read_conf(self.base_conf)
        self.reset()

    def reset(self):
        self.switches = parse_switches(self.base.get("SWITCHES", ""))
        self.run_args = self.base.get("RUN_ARGS", "")
        self.driver_json = self.base.get("DRIVER_JSON", "")
        self.shot_every_min = self.base.get("SHOT_EVERY_MIN", "") or "3"
        self.fullscreen = False

    def to_dict(self):
        return {"base_conf": str(self.base_conf), "switches": list(self.switches.items()), "run_args": self.run_args,
                "driver_json": self.driver_json, "shot_every_min": self.shot_every_min, "fullscreen": self.fullscreen}

    def load_dict(self, d):
        self.switches = {k: v for k, v in d.get("switches", [])}
        self.run_args = d.get("run_args", "")
        self.driver_json = d.get("driver_json", "")
        self.shot_every_min = str(d.get("shot_every_min", "3"))
        self.fullscreen = bool(d.get("fullscreen", False))

    def set(self, name, value):
        """value None: not set."""
        if value is None:
            self.switches.pop(name, None)
        else:
            self.switches[name] = str(value)

    def problems(self):
        """Reasons the launch cannot go as it is (empty: fine)."""
        out = []
        for k, v in self.switches.items():
            if not re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", k):
                out.append(f"'{k}' is not a switch name.")
            if re.search(r"[\s'\"]", v):
                out.append(f"{k}: values cannot hold spaces or quotes (play.sh splits SWITCHES on spaces).")
        fsr = self.switches.get("VICTORY_FSR_4K", "0")
        if fsr != "0":
            if fsr not in FSR_PRESETS:
                out.append(f"VICTORY_FSR_4K={fsr}: expected quality, balanced or performance.")
            if console_of(self.run_args) != "series-x":
                out.append("FSR 4 needs the Series X profile.")
            d = self.switches.get("VICTORY_FIDELITYFX_DIR", "")
            if not d:
                out.append("FSR 4 needs the folder with AMD's amd_fidelityfx_upscaler_dx12.dll.")
            elif not (Path(win_to_host(d)) / "amd_fidelityfx_upscaler_dx12.dll").is_file():
                out.append(f"No amd_fidelityfx_upscaler_dx12.dll in {win_to_host(d)}.")
        if self.driver_json and not Path(self.driver_json).is_file():
            out.append(f"No Vulkan driver at {self.driver_json}.")
        if not re.fullmatch(r"\d+", self.shot_every_min or ""):
            out.append("Screenshot minutes must be a whole number (0: none).")
        return out

    def conf_text(self):
        q = lambda s: "'" + str(s).replace("'", "'\\''") + "'"
        switches = " ".join(f"{k}={v}" for k, v in self.switches.items())
        name = self.base.get("NAME", "Victory")
        return (
            f"# Written by scripts/linux/launcher.py at {time.strftime('%Y-%m-%d %H:%M:%S')}: the base conf, then what\n"
            f"# was picked in the launcher. Run again with: play.sh {LAUNCH_CONF}\n"
            f". {q(self.base_conf)}\n"
            f"NAME={q(name + ' (launcher)')}\n"
            f"RUN_ARGS={q(self.run_args)}\n"
            f"DRIVER_JSON={q(self.driver_json)}\n"
            f"SHOT_EVERY_MIN={q(self.shot_every_min)}\n"
            f"SWITCHES={q(switches)}\n"
        )

    def command(self, play_sh):
        return [str(play_sh), str(LAUNCH_CONF)]

    def env(self):
        env = dict(os.environ)
        if self.fullscreen:
            env["FULLSCREEN"] = "1"
        else:
            env.pop("FULLSCREEN", None)
        return env

    def write_conf(self):
        LDIR.mkdir(parents=True, exist_ok=True)
        LAUNCH_CONF.write_text(self.conf_text())


def load_settings():
    try:
        return json.loads(SETTINGS.read_text())
    except (OSError, ValueError):
        return {}


def save_settings(data):
    LDIR.mkdir(parents=True, exist_ok=True)
    tmp = SETTINGS.with_suffix(".tmp")
    tmp.write_text(json.dumps(data, indent=1))
    tmp.replace(SETTINGS)


def game_busy():
    """Why the game cannot start now, or None."""
    lock = STATE / "game.lock"
    if lock.exists():
        try:
            return "The game slot is in use: " + lock.read_text()[:200].strip()
        except OSError:
            return "The game slot is in use (game.lock)."
    ps = subprocess.run(["ps", "-eo", "args"], capture_output=True, text=True).stdout
    if re.search(r"^Z:.*victory\.exe run", ps, re.M):
        return "A game is already running."
    return None


def source_docs(repo):
    """{switch: the source's comment about it} for every quoted VICTORY_* name under crates/ and apps/."""
    names, docs = set(), {}
    comment = re.compile(r"^\s*//[/!]?\s?(.*)$")
    for top in ("crates", "apps"):
        for f in sorted(Path(repo, top).rglob("*.rs")):
            try:
                lines = f.read_text(errors="replace").splitlines()
            except OSError:
                continue
            for i, line in enumerate(lines):
                for name in re.findall(r'"((?:VICTORY|RADV_VICTORY)_[A-Z0-9_]+)"', line):
                    names.add(name)
                if "`VICTORY_" not in line or not comment.match(line):
                    continue
                for name in re.findall(r"`(VICTORY_[A-Z0-9_]+)", line):
                    a = i
                    while a > 0 and comment.match(lines[a - 1]):
                        a -= 1
                    b = i
                    while b + 1 < len(lines) and comment.match(lines[b + 1]) and b - a < 30:
                        b += 1
                    text = " ".join(comment.match(lines[j]).group(1).strip() for j in range(a, b + 1))
                    score = (line.lstrip().startswith(("///", "//!")), "default" in text, -len(text))
                    if name not in docs or score > docs[name][0]:
                        docs[name] = (score, text[:900])
    return sorted(names), {k: v[1] for k, v in docs.items()}


SETTING = re.compile(r"^[A-Za-z_][A-Za-z0-9_]*=")


def split_args(argv):
    """(base conf or None, [(NAME, value or None)], {--flags})."""
    flags = {a for a in argv if a.startswith("--")}
    sets = [(a.split("=", 1)[0], a.split("=", 1)[1] or None) for a in argv if SETTING.match(a)]
    rest = [a for a in argv if not a.startswith("--") and not SETTING.match(a)]
    return (Path(rest[0]) if rest else None), sets, flags


def headless_launch(argv):
    base, sets, flags = split_args(argv)
    launch = Launch(base or default_base_conf())
    for name, value in sets:
        launch.set(name, value)
    launch.fullscreen = "--fullscreen" in flags
    return launch


def skip_window(flags):
    """Why no window is shown (empty: show it)."""
    asked = os.environ.get("VICTORY_LAUNCHER", "")
    if "--play" in flags or asked == "skip":
        return "asked (--play or VICTORY_LAUNCHER=skip)"
    if asked == "window":
        return ""
    if os.environ.get("CLAUDECODE") == "1" or os.environ.get("AI_AGENT"):
        return "an agent runs it (CLAUDECODE/AI_AGENT; VICTORY_LAUNCHER=window shows the window anyway)"
    if not (os.environ.get("WAYLAND_DISPLAY") or os.environ.get("DISPLAY")):
        return "no display"
    return ""


def dry_run(argv):
    launch = headless_launch(argv)
    print(launch.conf_text())
    print("problems:", launch.problems() or "none")
    print("command:", ("FULLSCREEN=1 " if launch.fullscreen else "") + " ".join(launch.command(default_play_sh())))
    return 0


def play_now(argv, why):
    """The launch without a window: play.sh in the foreground, its exit code returned."""
    launch = headless_launch(argv)
    problems = launch.problems() + ([game_busy()] if game_busy() else [])
    if problems:
        for p in problems:
            print(f"launcher: {p}", file=sys.stderr)
        return 1
    launch.write_conf()
    changed = [f"{n}={v}" if v is not None else f"{n} unset" for n, v in split_args(argv)[1]]
    print(f"launcher: no window ({why}); {launch.base_conf}" + (f" with {' '.join(changed)}" if changed else "")
          + f"; {default_play_sh()} {LAUNCH_CONF}", file=sys.stderr)
    sys.stderr.flush()
    return subprocess.run(launch.command(default_play_sh()), env=launch.env()).returncode


# ---------------------------------------------------------------------------------------------------------------------
# The window.

def main(argv):
    base_arg, _, flags = split_args(argv)
    args = [str(base_arg)] if base_arg else []
    if "--dry-run" in flags:
        return dry_run(argv)
    why = skip_window(flags)
    if why:
        return play_now(argv, why)
    from PySide6 import QtCore, QtGui, QtWidgets
    Qt = QtCore.Qt

    app = QtWidgets.QApplication(sys.argv[:1])
    app.setApplicationName("Victory launcher")
    app.setDesktopFileName("victory-linux")
    app.setWindowIcon(QtGui.QIcon.fromTheme("applications-games"))

    settings = load_settings()
    settings.pop("last", None)  # older versions reopened on the last choices; the base conf is the default now
    base = Path(args[0]) if args else default_base_conf()
    if not base.is_file():
        QtWidgets.QMessageBox.critical(None, "Victory", f"No launcher settings at {base}.\n"
                                       "Copy scripts/linux/play.conf.example.sh there and edit it.")
        return 1
    launch = Launch(base)
    for name, value in split_args(argv)[1]:
        launch.set(name, value)
    launch.fullscreen = "--fullscreen" in flags
    repo = launch.base.get("REPO") or str(HERE.parent.parent)
    all_names, docs = source_docs(repo)

    win = QtWidgets.QWidget()
    win.setWindowTitle("Victory — launch options")
    outer = QtWidgets.QVBoxLayout(win)

    # Header: what runs.
    exe = Path(launch.base.get("EXE", ""))
    built = time.strftime("%Y-%m-%d %H:%M", time.localtime(exe.stat().st_mtime)) if exe.is_file() else "missing!"
    head = QtWidgets.QLabel(
        f"<b>{launch.base.get('NAME', 'Victory')}</b><br>"
        f"<small>Build: {exe} ({built})<br>Base settings: {base}</small>")
    head.setTextInteractionFlags(Qt.TextSelectableByMouse)
    head.setWordWrap(True)
    outer.addWidget(head)

    # Profiles.
    prow = QtWidgets.QHBoxLayout()
    prow.addWidget(QtWidgets.QLabel("Profile:"))
    profile_box = QtWidgets.QComboBox()
    profile_box.setMinimumWidth(220)
    prow.addWidget(profile_box, 1)
    b_load = QtWidgets.QPushButton("Load")
    b_save = QtWidgets.QPushButton("Save as…")
    b_del = QtWidgets.QPushButton("Delete")
    b_import = QtWidgets.QPushButton("Import a conf…")
    b_reset = QtWidgets.QPushButton("Reset to base")
    b_reset.setToolTip(f"Back to the switches in {base}")
    for b in (b_load, b_save, b_del, b_import, b_reset):
        prow.addWidget(b)
    outer.addLayout(prow)

    tabs = QtWidgets.QTabWidget()
    outer.addWidget(tabs, 1)
    loading = [False]  # True while widgets are filled from the model (their signals must not write back)
    refreshers = []

    def refresh_all():
        loading[0] = True
        try:
            for r in refreshers:
                r()
        finally:
            loading[0] = False
        update_status()

    def guarded(fn):
        def run(*a):
            if not loading[0]:
                fn(*a)
                refresh_all()
        return run

    # ---- Game tab -----------------------------------------------------------------------------------------------
    game = QtWidgets.QWidget()
    gl = QtWidgets.QVBoxLayout(game)
    tabs.addTab(game, "Game")

    # Console profile.
    g_console = QtWidgets.QGroupBox("Console profile")
    cl = QtWidgets.QHBoxLayout(g_console)
    r_x = QtWidgets.QRadioButton("Series X (4K output)")
    r_s = QtWidgets.QRadioButton("Series S (1280x720, upscaled)")
    r_s.setToolTip("Less card memory. On a 16 GB card the Series X profile can run out outdoors.")
    cl.addWidget(r_x)
    cl.addWidget(r_s)
    cl.addStretch(1)
    gl.addWidget(g_console)

    # Upscaling.
    g_up = QtWidgets.QGroupBox("Upscaling and render resolution")
    ul = QtWidgets.QGridLayout(g_up)
    r_fsr4 = QtWidgets.QRadioButton("FSR 4 (AMD's PC FidelityFX, 4K output)")
    r_own = QtWidgets.QRadioButton("The title's own upscaler")
    r_ffx = QtWidgets.QRadioButton("The title's FidelityFX (VICTORY_UPSCALER=7)")
    fsr_preset = QtWidgets.QComboBox()
    for p, s in FSR_PRESETS.items():
        fsr_preset.addItem(f"{p.capitalize()}  ({int(3840 * s)}x{int(2160 * s)})", p)
    ffx_dir = QtWidgets.QLineEdit()
    ffx_dir.setPlaceholderText(r"Z:\home\you\fidelityfx")
    ffx_dir.setToolTip("Windows path (Z: is /) of the folder with amd_fidelityfx_upscaler_dx12.dll (FidelityFX SDK 2.x).")
    ffx_browse = QtWidgets.QPushButton("…")
    ffx_browse.setFixedWidth(32)
    scale = QtWidgets.QSlider(Qt.Horizontal)
    scale.setRange(50, 100)
    scale.setTickInterval(5)
    scale.setTickPosition(QtWidgets.QSlider.TicksBelow)
    scale_set = QtWidgets.QCheckBox("Render scale")
    scale_set.setToolTip("VICTORY_RENDER_SCALE (0.5 to 1.0; unset: the title's 2/3). Series X only. Below 2/3 the "
                         "title's largest render size stays at 2/3.")
    scale_label = QtWidgets.QLabel()
    scale_label.setMinimumWidth(190)
    output = QtWidgets.QComboBox()
    output.addItem("3840x2160 (title's setting)", None)
    for m in MODES[1:]:
        output.addItem(m, m)
    output.setToolTip("VICTORY_OUTPUT: the size the title renders its output and menus for. At 1920x1080 the menus' "
                      "buttons come out oversized.")
    ffx_scale_set = QtWidgets.QCheckBox("FidelityFX scale")
    ffx_scale_set.setToolTip("VICTORY_FFX_SCALE (0.5 to 1.0). Not safe: at 0.5 on Series S the title crashed 49 s in.")
    ffx_scale = QtWidgets.QDoubleSpinBox()
    ffx_scale.setRange(0.5, 1.0)
    ffx_scale.setSingleStep(0.05)
    up_note = QtWidgets.QLabel()
    up_note.setWordWrap(True)
    up_note.setStyleSheet("color: palette(placeholder-text);")
    ul.addWidget(r_fsr4, 0, 0, 1, 2)
    ul.addWidget(QtWidgets.QLabel("Preset"), 1, 0)
    ul.addWidget(fsr_preset, 1, 1)
    ul.addWidget(QtWidgets.QLabel("FidelityFX DLL folder"), 2, 0)
    fl = QtWidgets.QHBoxLayout()
    fl.addWidget(ffx_dir, 1)
    fl.addWidget(ffx_browse)
    ul.addLayout(fl, 2, 1)
    ul.addWidget(r_own, 3, 0, 1, 2)
    ul.addWidget(r_ffx, 4, 0, 1, 2)
    ul.addWidget(scale_set, 5, 0)
    sl = QtWidgets.QHBoxLayout()
    sl.addWidget(scale, 1)
    sl.addWidget(scale_label)
    ul.addLayout(sl, 5, 1)
    ul.addWidget(ffx_scale_set, 6, 0)
    ul.addWidget(ffx_scale, 6, 1)
    ul.addWidget(QtWidgets.QLabel("Output size"), 7, 0)
    ul.addWidget(output, 7, 1)
    ul.addWidget(up_note, 8, 0, 1, 2)
    ul.setColumnStretch(1, 1)
    gl.addWidget(g_up)

    # Frame rate, panel, look.
    g_more = QtWidgets.QGroupBox("Frame rate, display and look")
    ml = QtWidgets.QGridLayout(g_more)
    cap = QtWidgets.QComboBox()
    for label, ms in [("The title's own (30 fps)", None), ("30 fps", "33.333"), ("60 fps", "16.667"),
                      ("120 fps", "8.333"), ("No cap", "0")]:
        cap.addItem(label, ms)
    cap.setToolTip("VICTORY_FRAME_INTERVAL_MS: our frame clock's interval; the title is given the matching rate.")
    fullscreen = QtWidgets.QCheckBox("Fullscreen once the window is up")
    panel = QtWidgets.QCheckBox("Performance panel (FPS, frame times, GPU/CPU; F3 toggles it)")
    panel_scale = QtWidgets.QDoubleSpinBox()
    panel_scale.setRange(0.25, 3.0)
    panel_scale.setSingleStep(0.125)
    panel_scale.setDecimals(3)
    panel_scale.setToolTip("VICTORY_PANEL_SCALE (default 0.75)")
    panel_steps = QtWidgets.QComboBox()
    for s in ("2", "4", "8"):
        panel_steps.addItem(s, s)
    panel_steps.setToolTip("VICTORY_PANEL_STEPS: steps a pixel is cut into (finer sizes with 4 or 8)")
    ambient_set = QtWidgets.QCheckBox("Stand-in ambient light")
    ambient_set.setToolTip("VICTORY_AMBIENT: light where the title's rays find nothing (the structure builder is off).")
    ambient = QtWidgets.QDoubleSpinBox()
    ambient.setRange(0.05, 3.0)
    ambient.setSingleStep(0.05)
    ray_off = QtWidgets.QCheckBox("Skip the ray-tracing passes (VICTORY_RAY_OFF=all)")
    ray_off.setToolTip("They trace empty structures anyway: ~20% faster and no white blotches on floors, at the "
                       "cost of the passes' own look.")
    ml.addWidget(QtWidgets.QLabel("Frame cap"), 0, 0)
    ml.addWidget(cap, 0, 1, 1, 3)
    ml.addWidget(fullscreen, 1, 0, 1, 4)
    ml.addWidget(panel, 2, 0, 1, 4)
    ml.addWidget(QtWidgets.QLabel("   Panel size"), 3, 0)
    ml.addWidget(panel_scale, 3, 1)
    ml.addWidget(QtWidgets.QLabel("steps"), 3, 2, Qt.AlignRight)
    ml.addWidget(panel_steps, 3, 3)
    ml.addWidget(ambient_set, 4, 0)
    ml.addWidget(ambient, 4, 1)
    ml.addWidget(ray_off, 5, 0, 1, 4)
    ml.setColumnStretch(1, 1)
    gl.addWidget(g_more)
    gl.addStretch(1)

    # ---- Driver and sound tab ---------------------------------------------------------------------------------
    drv = QtWidgets.QWidget()
    dl = QtWidgets.QVBoxLayout(drv)
    tabs.addTab(drv, "Driver and sound")
    g_drv = QtWidgets.QGroupBox("Vulkan driver")
    gdl = QtWidgets.QGridLayout(g_drv)
    r_sys = QtWidgets.QRadioButton("The system's RADV")
    r_own_drv = QtWidgets.QRadioButton("Our own driver (the patched RADV from build-radv.sh)")
    drv_path = QtWidgets.QLineEdit()
    drv_path.setPlaceholderText(str(STATE / "mesa-local/share/vulkan/icd.d/radeon_icd.x86_64.json"))
    drv_browse = QtWidgets.QPushButton("…")
    drv_browse.setFixedWidth(32)
    mouths = QtWidgets.QCheckBox("Moving mouths (VICTORY_HALF_VIEWS=1 with RADV_VICTORY_CU_MODE=1)")
    mouths.setToolTip("Needs the patched RADV: on the stock driver the main characters' mouths come out distorted.")
    gdl.addWidget(r_sys, 0, 0, 1, 3)
    gdl.addWidget(r_own_drv, 1, 0, 1, 3)
    gdl.addWidget(QtWidgets.QLabel("   ICD file"), 2, 0)
    gdl.addWidget(drv_path, 2, 1)
    gdl.addWidget(drv_browse, 2, 2)
    gdl.addWidget(mouths, 3, 0, 1, 3)
    gdl.setColumnStretch(1, 1)
    dl.addWidget(g_drv)
    g_snd = QtWidgets.QGroupBox("Sound")
    sdl = QtWidgets.QGridLayout(g_snd)
    phone = QtWidgets.QCheckBox("Phone callers audible (VICTORY_DSP_PASS=4)")
    phone.setToolTip("Their voices go through the audio DSP's phone-speaker convolution, which is left silent; this "
                     "passes it through dry.")
    phone_gain = QtWidgets.QSpinBox()
    phone_gain.setRange(1, 16)
    phone_gain.setSuffix("x louder")
    sdl.addWidget(phone, 0, 0)
    sdl.addWidget(phone_gain, 0, 1)
    sdl.setColumnStretch(2, 1)
    dl.addWidget(g_snd)
    g_shot = QtWidgets.QGroupBox("While you play")
    shl = QtWidgets.QHBoxLayout(g_shot)
    shl.addWidget(QtWidgets.QLabel("Screenshot every"))
    shots = QtWidgets.QSpinBox()
    shots.setRange(0, 120)
    shots.setSuffix(" min")
    shots.setSpecialValueText("never")
    shl.addWidget(shots)
    shl.addWidget(QtWidgets.QLabel("(into play-shots/, only while the game window is active)"))
    shl.addStretch(1)
    dl.addWidget(g_shot)
    g_args = QtWidgets.QGroupBox("Extra arguments for victory.exe run")
    al = QtWidgets.QHBoxLayout(g_args)
    run_extra = QtWidgets.QLineEdit()
    run_extra.setPlaceholderText("e.g. --unimplemented trap")
    al.addWidget(run_extra)
    dl.addWidget(g_args)
    dl.addStretch(1)

    # ---- Switches tab -----------------------------------------------------------------------------------------
    sw = QtWidgets.QWidget()
    swl = QtWidgets.QVBoxLayout(sw)
    tabs.addTab(sw, "Switches")
    frow = QtWidgets.QHBoxLayout()
    view = QtWidgets.QComboBox()
    view.addItem("Common switches", "common")
    view.addItem("Switches that are set", "set")
    view.addItem(f"All {len(all_names)} switches in the source", "all")
    search = QtWidgets.QLineEdit()
    search.setPlaceholderText("Search names and descriptions…")
    search.setClearButtonEnabled(True)
    frow.addWidget(view)
    frow.addWidget(search, 1)
    b_add = QtWidgets.QPushButton("Add a switch…")
    frow.addWidget(b_add)
    swl.addLayout(frow)
    table = QtWidgets.QTableWidget(0, 4)
    table.setHorizontalHeaderLabels(["Set", "Switch", "Value", "What it does"])
    table.verticalHeader().setVisible(False)
    table.setSelectionBehavior(QtWidgets.QAbstractItemView.SelectRows)
    table.setWordWrap(False)
    hh = table.horizontalHeader()
    hh.setSectionResizeMode(0, QtWidgets.QHeaderView.ResizeToContents)
    hh.setSectionResizeMode(1, QtWidgets.QHeaderView.ResizeToContents)
    hh.setSectionResizeMode(2, QtWidgets.QHeaderView.Interactive)
    hh.setSectionResizeMode(3, QtWidgets.QHeaderView.Stretch)
    table.setColumnWidth(2, 150)
    swl.addWidget(table, 1)
    sw_note = QtWidgets.QLabel("Tick a switch to set it; the value is what it is set to. Hover a row for the "
                               "source's notes. Switches greyed out are set on the Game or Driver tab.")
    sw_note.setWordWrap(True)
    sw_note.setStyleSheet("color: palette(placeholder-text);")
    swl.addWidget(sw_note)

    # ---- Preview tab ------------------------------------------------------------------------------------------
    prev = QtWidgets.QPlainTextEdit()
    prev.setReadOnly(True)
    prev.setFont(QtGui.QFontDatabase.systemFont(QtGui.QFontDatabase.FixedFont))
    prev.setLineWrapMode(QtWidgets.QPlainTextEdit.WidgetWidth)
    tabs.addTab(prev, "Preview")

    # ---- Bottom -----------------------------------------------------------------------------------------------
    status = QtWidgets.QLabel()
    status.setWordWrap(True)
    outer.addWidget(status)
    brow = QtWidgets.QHBoxLayout()
    brow.addStretch(1)
    b_quit = QtWidgets.QPushButton("Quit")
    b_play = QtWidgets.QPushButton(QtGui.QIcon.fromTheme("media-playback-start"), "  Play  ")
    b_play.setDefault(True)
    b_play.setAutoDefault(True)
    f = b_play.font()
    f.setBold(True)
    b_play.setFont(f)
    brow.addWidget(b_quit)
    brow.addWidget(b_play)
    outer.addLayout(brow)

    # ---- Model <-> widgets ------------------------------------------------------------------------------------

    def sv(name, default=None):
        return launch.switches.get(name, default)

    def up_mode():
        if sv("VICTORY_FSR_4K", "0") != "0":
            return "fsr4"
        if sv("VICTORY_UPSCALER") == "7":
            return "ffx"
        return "own"

    def fill_game():
        con = console_of(launch.run_args)
        r_x.setChecked(con == "series-x")
        r_s.setChecked(con == "series-s")
        mode = up_mode()
        r_fsr4.setChecked(mode == "fsr4")
        r_own.setChecked(mode == "own")
        r_ffx.setChecked(mode == "ffx")
        r_s.setEnabled(mode != "fsr4")
        r_fsr4.setEnabled(con == "series-x")
        p = sv("VICTORY_FSR_4K", "quality")
        fsr_preset.setCurrentIndex(max(0, fsr_preset.findData(p if p in FSR_PRESETS else "quality")))
        ffx_dir.setText(sv("VICTORY_FIDELITYFX_DIR", ""))
        for w in (fsr_preset, ffx_dir, ffx_browse):
            w.setEnabled(mode == "fsr4")
        rs = sv("VICTORY_RENDER_SCALE")
        scale_set.setChecked(rs is not None)
        try:
            scale.setValue(round(float(rs) * 100) if rs else 67)
        except ValueError:
            scale.setValue(67)
        scale_set.setEnabled(mode == "own" and con == "series-x")
        scale.setEnabled(mode == "own" and con == "series-x" and rs is not None)
        fs = sv("VICTORY_FFX_SCALE")
        ffx_scale_set.setChecked(fs is not None)
        try:
            ffx_scale.setValue(float(fs) if fs else 1.0)
        except ValueError:
            ffx_scale.setValue(1.0)
        ffx_scale_set.setEnabled(mode != "fsr4")
        ffx_scale.setEnabled(mode != "fsr4" and fs is not None)
        out = sv("VICTORY_OUTPUT")
        i = output.findData(out) if out else 0
        output.setCurrentIndex(max(0, i))
        output.setEnabled(mode != "fsr4")
        # What the card renders.
        o = (out or "3840x2160") if mode != "fsr4" else "3840x2160"
        ow, oh = (int(x) for x in o.split("x"))
        if con == "series-s":
            note = "Series S: the title renders 1280x720 and upscales to its output."
        elif mode == "fsr4":
            s = FSR_PRESETS.get(p, 2 / 3)
            note = f"Renders {int(3840 * s)}x{int(2160 * s)}, FSR 4 brings it to 3840x2160."
        elif mode == "own":
            s = float(rs) if rs else 2 / 3
            note = f"Renders {int(ow * s)}x{int(oh * s)} (scale {s:.2f}), the title's upscaler brings it to {o}."
        else:
            note = f"FidelityFX at scale {fs or '1.0 (Series X default)'} to {o}."
        up_note.setText(note)
        scale_label.setText(f"{scale.value() / 100:.2f}  ({int(ow * scale.value() / 100)}x{int(oh * scale.value() / 100)})"
                            if rs is not None else "2/3 (the title's)")
        ms = sv("VICTORY_FRAME_INTERVAL_MS")
        i = cap.findData(ms) if ms is not None else 0
        if i < 0:
            cap.addItem(f"{ms} ms (custom)", ms)
            i = cap.count() - 1
        cap.setCurrentIndex(i)
        fullscreen.setChecked(launch.fullscreen)
        panel.setChecked(sv("VICTORY_PANEL") == "1")
        try:
            panel_scale.setValue(float(sv("VICTORY_PANEL_SCALE", "0.75")))
        except ValueError:
            panel_scale.setValue(0.75)
        panel_steps.setCurrentIndex(max(0, panel_steps.findData(sv("VICTORY_PANEL_STEPS", "2"))))
        panel_scale.setEnabled(panel.isChecked())
        panel_steps.setEnabled(panel.isChecked())
        am = sv("VICTORY_AMBIENT")
        ambient_set.setChecked(am is not None)
        try:
            ambient.setValue(float(am) if am else 1.0)
        except ValueError:
            ambient.setValue(1.0)
        ambient.setEnabled(am is not None)
        ray_off.setChecked(sv("VICTORY_RAY_OFF") == "all")

    def fill_driver():
        own = bool(launch.driver_json)
        r_sys.setChecked(not own)
        r_own_drv.setChecked(own)
        drv_path.setText(launch.driver_json)
        drv_path.setEnabled(own)
        drv_browse.setEnabled(own)
        mouths.setChecked(sv("VICTORY_HALF_VIEWS") == "1")
        phone.setChecked(sv("VICTORY_DSP_PASS") == "4")
        try:
            phone_gain.setValue(int(float(sv("VICTORY_DSP_PASS_GAIN", "4"))))
        except ValueError:
            phone_gain.setValue(4)
        phone_gain.setEnabled(phone.isChecked())
        shots.setValue(int(launch.shot_every_min) if launch.shot_every_min.isdigit() else 3)
        run_extra.setText(re.sub(r"\s*--console[ =]\S+", "", launch.run_args).strip())

    refreshers += [fill_game, fill_driver]

    # Game tab writers.
    def set_console():
        launch.run_args = with_console(launch.run_args, "series-s" if r_s.isChecked() else "series-x")

    def set_mode():
        if r_fsr4.isChecked():
            launch.set("VICTORY_FSR_4K", fsr_preset.currentData() or "quality")
            if not sv("VICTORY_FIDELITYFX_DIR"):
                d = STATE / "fidelityfx"
                if (d / "amd_fidelityfx_upscaler_dx12.dll").is_file():
                    launch.set("VICTORY_FIDELITYFX_DIR", "Z:" + str(d).replace("/", "\\"))
            for n in ("VICTORY_UPSCALER", "VICTORY_RENDER_SCALE", "VICTORY_OUTPUT", "VICTORY_FFX_SCALE"):
                launch.set(n, None)
        else:
            launch.set("VICTORY_FSR_4K", None)
            launch.set("VICTORY_UPSCALER", "7" if r_ffx.isChecked() else None)
            if r_ffx.isChecked():
                launch.set("VICTORY_RENDER_SCALE", None)

    for w in (r_x, r_s):
        w.toggled.connect(lambda on, f=guarded(set_console): on and f())
    for w in (r_fsr4, r_own, r_ffx):
        w.toggled.connect(lambda on, f=guarded(set_mode): on and f())
    fsr_preset.currentIndexChanged.connect(guarded(lambda _: launch.set("VICTORY_FSR_4K", fsr_preset.currentData())))
    ffx_dir.editingFinished.connect(guarded(lambda: launch.set("VICTORY_FIDELITYFX_DIR", ffx_dir.text().strip() or None)))

    def browse_ffx():
        start = win_to_host(ffx_dir.text()) if ffx_dir.text() else str(STATE)
        d = QtWidgets.QFileDialog.getExistingDirectory(win, "Folder with amd_fidelityfx_upscaler_dx12.dll", start)
        if d:
            launch.set("VICTORY_FIDELITYFX_DIR", "Z:" + d.replace("/", "\\"))
            refresh_all()
    ffx_browse.clicked.connect(browse_ffx)
    scale_set.toggled.connect(guarded(lambda on: launch.set("VICTORY_RENDER_SCALE", f"{scale.value() / 100:.2f}" if on else None)))
    scale.valueChanged.connect(guarded(lambda v: launch.set("VICTORY_RENDER_SCALE", f"{v / 100:.2f}")))
    ffx_scale_set.toggled.connect(guarded(lambda on: launch.set("VICTORY_FFX_SCALE", f"{ffx_scale.value():.2f}" if on else None)))
    ffx_scale.valueChanged.connect(guarded(lambda v: launch.set("VICTORY_FFX_SCALE", f"{v:.2f}")))
    output.currentIndexChanged.connect(guarded(lambda _: launch.set("VICTORY_OUTPUT", output.currentData())))
    cap.currentIndexChanged.connect(guarded(lambda _: launch.set("VICTORY_FRAME_INTERVAL_MS", cap.currentData())))

    def set_fullscreen(on):
        launch.fullscreen = on
    fullscreen.toggled.connect(guarded(set_fullscreen))

    def set_panel(on):
        launch.set("VICTORY_PANEL", "1" if on else None)
        if on:
            launch.set("VICTORY_PANEL_SCALE", f"{panel_scale.value():g}")
            launch.set("VICTORY_PANEL_STEPS", panel_steps.currentData())
    panel.toggled.connect(guarded(set_panel))
    panel_scale.valueChanged.connect(guarded(lambda v: launch.set("VICTORY_PANEL_SCALE", f"{v:g}")))
    panel_steps.currentIndexChanged.connect(guarded(lambda _: launch.set("VICTORY_PANEL_STEPS", panel_steps.currentData())))
    ambient_set.toggled.connect(guarded(lambda on: launch.set("VICTORY_AMBIENT", f"{ambient.value():g}" if on else None)))
    ambient.valueChanged.connect(guarded(lambda v: launch.set("VICTORY_AMBIENT", f"{v:g}")))
    ray_off.toggled.connect(guarded(lambda on: launch.set("VICTORY_RAY_OFF", "all" if on else None)))

    # Driver tab writers.
    def set_driver(own):
        if own:
            launch.driver_json = drv_path.text().strip() or drv_path.placeholderText()
        else:
            launch.driver_json = ""
    r_own_drv.toggled.connect(guarded(set_driver))
    drv_path.editingFinished.connect(guarded(lambda: setattr(launch, "driver_json", drv_path.text().strip()) if r_own_drv.isChecked() else None))

    def browse_drv():
        p, _ = QtWidgets.QFileDialog.getOpenFileName(win, "Vulkan ICD file", str(STATE), "ICD (*.json)")
        if p:
            launch.driver_json = p
            refresh_all()
    drv_browse.clicked.connect(browse_drv)

    def set_mouths(on):
        launch.set("VICTORY_HALF_VIEWS", "1" if on else None)
        launch.set("RADV_VICTORY_CU_MODE", "1" if on else None)
    mouths.toggled.connect(guarded(set_mouths))

    def set_phone(on):
        launch.set("VICTORY_DSP_PASS", "4" if on else None)
        launch.set("VICTORY_DSP_PASS_GAIN", str(phone_gain.value()) if on else None)
    phone.toggled.connect(guarded(set_phone))
    phone_gain.valueChanged.connect(guarded(lambda v: launch.set("VICTORY_DSP_PASS_GAIN", str(v))))
    shots.valueChanged.connect(guarded(lambda v: setattr(launch, "shot_every_min", str(v))))

    def set_extra():
        con = console_of(launch.run_args)
        launch.run_args = with_console(run_extra.text().strip(), con)
    run_extra.editingFinished.connect(guarded(set_extra))

    # Switches table.
    common = {c[1]: c for c in COMMON}

    def describe(name):
        short = common[name][3] if name in common else ""
        src = docs.get(name, "")
        if not short and src:
            short = re.split(r"(?<=[.:;])\s", src, maxsplit=1)[0]
        return short, src

    def rows():
        mode = view.currentData()
        if mode == "common":
            names = [c[1] for c in COMMON]
        elif mode == "set":
            names = list(launch.switches)
        else:
            names = sorted(set(all_names) | set(launch.switches))
        q = search.text().strip().lower()
        if q:
            names = [n for n in names if q in n.lower() or q in " ".join(describe(n)).lower()]
        return names

    def fill_table():
        names = rows()
        table.setRowCount(len(names))
        grey = table.palette().color(QtGui.QPalette.PlaceholderText)
        for r, name in enumerate(names):
            on = name in launch.switches
            owned = name in GAME_TAB
            short, src = describe(name)
            tip = (f"{name}\n\n" + (common[name][3] + "\n\n" if name in common else "")
                   + (src or "(no comment found in the source)")
                   + (f"\n\nSuggested values: {common[name][2]}" if name in common else "")
                   + ("\n\nSet on the Game or Driver tab." if owned else ""))
            tip = "\n".join(_wrap(tip, 100))
            c0 = QtWidgets.QTableWidgetItem()
            c0.setFlags(Qt.ItemIsEnabled | Qt.ItemIsUserCheckable | Qt.ItemIsSelectable if not owned else Qt.ItemIsSelectable)
            c0.setCheckState(Qt.Checked if on else Qt.Unchecked)
            c1 = QtWidgets.QTableWidgetItem(name)
            c1.setFlags(Qt.ItemIsEnabled | Qt.ItemIsSelectable)
            c1.setData(Qt.UserRole, name)
            if on:
                fb = c1.font()
                fb.setBold(True)
                c1.setFont(fb)
            default = common[name][2].split(",")[0].strip() if name in common else "1"
            c2 = QtWidgets.QTableWidgetItem(launch.switches.get(name, ""))
            c2.setFlags(Qt.ItemIsEnabled | Qt.ItemIsSelectable | (Qt.ItemIsEditable if not owned else Qt.NoItemFlags))
            c2.setData(Qt.UserRole, default)
            if not on:
                c2.setText("")
            c3 = QtWidgets.QTableWidgetItem((f"[{common[name][0]}] " if name in common and view.currentData() != "common" else "") + short)
            c3.setFlags(Qt.ItemIsEnabled | Qt.ItemIsSelectable)
            for c in (c0, c1, c2, c3):
                c.setToolTip(tip)
                if owned:
                    c.setForeground(grey)
            for col, c in enumerate((c0, c1, c2, c3)):
                table.setItem(r, col, c)
        if view.currentData() == "common":
            # Group headers would need spans; the group goes in the name's tooltip and the description instead.
            pass

    refreshers.append(fill_table)

    def table_changed(item):
        if loading[0]:
            return
        r = item.row()
        name = table.item(r, 1).data(Qt.UserRole) if table.item(r, 1) else None
        if not name or name in GAME_TAB:
            return
        if item.column() == 0:
            if item.checkState() == Qt.Checked:
                launch.set(name, launch.switches.get(name) or table.item(r, 2).data(Qt.UserRole))
            else:
                launch.set(name, None)
        elif item.column() == 2:
            v = item.text().strip()
            launch.set(name, v if v else None)
        refresh_all()

    table.itemChanged.connect(table_changed)
    view.currentIndexChanged.connect(lambda _: refresh_all())
    search.textChanged.connect(lambda _: refresh_all())

    def add_switch():
        text, ok = QtWidgets.QInputDialog.getText(win, "Add a switch", "NAME=value (any environment variable):")
        if ok and text.strip():
            for word in text.split():
                n, _, v = word.partition("=")
                launch.set(n.strip(), v.strip() or "1")
            view.setCurrentIndex(view.findData("set"))
            refresh_all()
    b_add.clicked.connect(add_switch)

    # Status and preview.
    play_sh = default_play_sh()

    def update_status():
        probs = launch.problems()
        busy = game_busy()
        prev.setPlainText(f"# FULLSCREEN={'1' if launch.fullscreen else '0'} {play_sh} {LAUNCH_CONF}\n\n" + launch.conf_text()
                          + "\n# Switches, one a line:\n" + "\n".join(f"#   {k}={v}" for k, v in launch.switches.items()))
        msgs = [f"⚠ {p}" for p in probs] + ([f"⛔ {busy}"] if busy else [])
        status.setText("<br>".join(msgs) if msgs else f"{len(launch.switches)} switches set. Enter plays.")
        status.setStyleSheet("color: #d0453a;" if msgs else "")
        b_play.setEnabled(not probs and not busy)

    # Profiles.
    def fill_profiles(select=None):
        profile_box.blockSignals(True)
        profile_box.clear()
        profile_box.addItem("(pick a saved profile)", None)
        for name in sorted(settings.get("profiles", {})):
            profile_box.addItem(name, name)
        if select:
            profile_box.setCurrentIndex(max(0, profile_box.findData(select)))
        profile_box.blockSignals(False)

    def load_profile():
        name = profile_box.currentData()
        if name:
            d = settings["profiles"][name]
            launch.load_dict(d)
            refresh_all()

    def save_profile():
        name, ok = QtWidgets.QInputDialog.getText(win, "Save profile", "Name:", text=profile_box.currentData() or "")
        if ok and name.strip():
            settings.setdefault("profiles", {})[name.strip()] = launch.to_dict()
            save_settings(settings)
            fill_profiles(name.strip())

    def delete_profile():
        name = profile_box.currentData()
        if name and QtWidgets.QMessageBox.question(win, "Delete profile", f"Delete the profile '{name}'?") == QtWidgets.QMessageBox.Yes:
            settings["profiles"].pop(name, None)
            save_settings(settings)
            fill_profiles()

    def import_conf():
        p, _ = QtWidgets.QFileDialog.getOpenFileName(win, "A play.sh conf", str(STATE), "Conf (*.conf *.sh);;All (*)")
        if not p:
            return
        try:
            c = read_conf(p)
        except subprocess.CalledProcessError as e:
            QtWidgets.QMessageBox.warning(win, "Import", f"Could not read {p}: {e}")
            return
        launch.switches = parse_switches(c.get("SWITCHES", ""))
        launch.run_args = c.get("RUN_ARGS", "")
        launch.driver_json = c.get("DRIVER_JSON", "")
        launch.shot_every_min = c.get("SHOT_EVERY_MIN", "") or "3"
        refresh_all()
        status.setText(f"Imported the switches of {p} (the build and paths stay those of {base.name}).")

    def reset():
        launch.reset()
        refresh_all()

    profile_box.activated.connect(lambda _: load_profile())
    b_load.clicked.connect(load_profile)
    b_save.clicked.connect(save_profile)
    b_del.clicked.connect(delete_profile)
    b_import.clicked.connect(import_conf)
    b_reset.clicked.connect(reset)
    fill_profiles()

    def play():
        set_extra()
        if launch.problems() or game_busy():
            update_status()
            return
        launch.write_conf()
        subprocess.Popen(launch.command(play_sh), env=launch.env(), start_new_session=True,
                         stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        app.quit()

    b_play.clicked.connect(play)
    b_quit.clicked.connect(app.quit)
    QtGui.QShortcut(QtGui.QKeySequence("Return"), win, activated=lambda: b_play.isEnabled() and play())
    QtGui.QShortcut(QtGui.QKeySequence("Escape"), win, activated=app.quit)
    # The lock can change while the window is open.
    timer = QtCore.QTimer(win, interval=2000, timeout=update_status)
    timer.start()

    refresh_all()
    win.resize(980, 760)
    if _test_hook:  # tests drive the widgets and read the model
        return _test_hook(locals())
    if os.environ.get("VICTORY_LAUNCHER_SHOT"):  # tests: a picture of each tab, then quit
        out = Path(os.environ["VICTORY_LAUNCHER_SHOT"])
        win.show()
        for i in range(tabs.count()):
            tabs.setCurrentIndex(i)
            app.processEvents()
            win.grab().save(str(out / f"tab{i}.png"))
        return 0
    win.show()
    return app.exec()


_test_hook = None


def _wrap(text, width):
    out = []
    for para in text.split("\n"):
        line = ""
        for word in para.split(" "):
            if len(line) + len(word) + 1 > width and line:
                out.append(line)
                line = word
            else:
                line = f"{line} {word}" if line else word
        out.append(line)
    return out


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
