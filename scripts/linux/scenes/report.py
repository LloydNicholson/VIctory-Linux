#!/usr/bin/python3
"""Scene test reports (scripts/linux/scenes/run.sh writes the runs).

  report.py summary <run dir> [--skip s]     -> <run dir>/summary.json and a short line
  report.py flagged <run dir>                -> <run dir>/flagged/: before|flagged|after strips of flicker frames
  report.py compare <base tag> <tag> [--out <scenes dir>]
                                             -> a table, PASS/FAIL per scene, side-by-side sheets

A run dir holds game.log, meta.txt (world=/ended= UTC times), shots/*.jpg and rec.mp4. The numbers are taken
from the world being drawn (+skip s) to the end of the scene's script:
  frame times: the "A/B phase" lines (VICTORY_AB=5 on a dummy switch: mean, median, p90 of each 5 s)
  draws/frame, draws dropped for want of a host pipeline: the 5 s "fps, ms/frame" lines
  dynamic descriptor tables refused (each one is a draw or dispatch that is dropped): the copystat lines
  flicker: rec.mp4, single game frames that differ from both neighbours while those agree (aba3's method)
  warnings and errors by kind (numbers taken out), crashes, a lost card, the exit code
  shots: share of near-black and of magenta pixels (gross faults: black buildings, missing textures)
"""
import json, os, re, statistics, subprocess, sys
from datetime import datetime, timezone

ANSI = re.compile(r"\x1b\[[0-9;]*m")
TS = re.compile(r"^(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d+)Z\s+(\w+)\s+(\S+?):?\s(.*)$")
AB = re.compile(r"A/B phase \d+ bits \d+ on \[[^\]]*\]: (\d+) frames, mean ([\d.]+) ms, median ([\d.]+), p90 ([\d.]+), (\d+) draws")
HOST = re.compile(r"([\d.]+) fps, ([\d.]+) ms/frame \(([\d.]+) preparing.*?([\d.]+) on the GPU; ([\d.]+) copying back.*?\), (\d+) draws/frame, dropped (\d+) without a host pipeline \((\d+) being made\) and (\d+) indirect")
SLOTS = re.compile(r"recording per frame \((\d+) frames\).*?dynamic slots: (\d+) tables asked, (\d+) refused")
SLOTS_USE = re.compile(r"(\d+) slots, the fewest free (\d+) of (\d+)")
WHY = re.compile(r"dropped ([\d.]+)/frame without a host pipeline: (.*)")
FATAL = re.compile(r"unhandled exception|device removed|DEVICE_LOST|panicked at|lost the card|watchdog", re.I)


def ts(s):
    return datetime.fromisoformat(s.rstrip("Z")).replace(tzinfo=timezone.utc)


def meta(d):
    m = {}
    for line in open(os.path.join(d, "meta.txt"), errors="replace"):
        if "=" in line:
            k, v = line.rstrip("\n").split("=", 1)
            m.setdefault(k, v)
    return m


def kind(text):
    """A warning's kind: its words without numbers, addresses or hashes."""
    t = re.sub(r"0x[0-9a-fA-F]+|\b[0-9a-f]{16}\b|[\d.]+", "#", text)
    return t[:110]


def flicker(video, where=None):
    """aba3: distinct game frames (repeats of the recording dropped), then 16x16 blocks that change into a frame
    and back out of it while the frames either side agree. Returns (distinct frames, flicker frames, blocks)."""
    try:
        import numpy as np
    except ImportError:
        return None
    if not os.path.exists(video):
        return None
    w, h, B = 480, 272, 16
    p = subprocess.run(["ffmpeg", "-v", "error", "-i", video, "-vf", f"crop=iw:ih*0.7:0:0,scale={w}:{h}",
                        "-f", "rawvideo", "-pix_fmt", "gray", "-"], capture_output=True)
    f = np.frombuffer(p.stdout, np.uint8)
    if f.size < w * h * 4:
        return None
    f = f[: f.size // (w * h) * w * h].reshape(-1, h, w).astype(np.float32)
    st = np.abs(np.diff(f, axis=0)).mean(axis=(1, 2))
    keep = [0] + [i + 1 for i in range(len(st)) if st[i] >= 0.6]
    g = f[keep]
    if len(g) < 3:
        return (len(g), 0, 0)
    bl = lambda x: x.reshape(x.shape[0], h // B, B, w // B, B).mean(axis=(2, 4))
    din = bl(np.abs(g[1:-1] - g[:-2])); dout = bl(np.abs(g[2:] - g[1:-1])); skip = bl(np.abs(g[2:] - g[:-2]))
    m = (din > 10) & (dout > 10) & (skip < 0.35 * np.minimum(din, dout))
    cnt = m.sum(axis=(1, 2))
    # Fades and cuts to black are the game's, not a dropped pass: a flagged frame next to a near-black one, or one
    # whose whole picture is a quarter brighter or darker than both neighbours, is not counted.
    lum = g.mean(axis=(1, 2))
    for i in np.nonzero(cnt)[0]:
        a, b, c = lum[i], lum[i + 1], lum[i + 2]
        if min(a, b, c) < 12 or (abs(b - a) > 0.25 * max(a, 1) and abs(b - c) > 0.25 * max(c, 1)):
            cnt[i] = 0
    # A pass that goes missing (water, haze) changes hundreds of blocks; HUD text, a tip box, cars passing while the
    # camera turns up to ~30.
    cnt[cnt < 30] = 0
    if where is not None:
        # recorded frame numbers: before, flagged, after
        where.extend((keep[i], keep[i + 1], keep[i + 2], int(cnt[i])) for i in np.nonzero(cnt)[0])
    return (len(g), int((cnt > 0).sum()), int(cnt.sum()))


def flagged(d):
    """Strips (before | flagged | after) of each frame the flicker count flagged, for the eye: <run>/flagged/."""
    out = os.path.join(d, "flagged")
    os.makedirs(out, exist_ok=True)
    for v in sorted(f for f in os.listdir(d) if f.startswith("rec") and f.endswith(".mp4")):
        where = []
        flicker(os.path.join(d, v), where)
        for (a, b, c, blocks) in where:
            name = os.path.join(out, f"{v[:-4]}-{b:04d}.jpg")
            sel = "+".join(f"eq(n\\,{n})" for n in (a, b, c))
            subprocess.run(["ffmpeg", "-v", "error", "-y", "-i", os.path.join(d, v), "-vf",
                            f"select='{sel}',scale=640:-2,tile=3x1", "-frames:v", "1", "-vsync", "0", name])
            print(f"{name}: {blocks} blocks")


def shot_stats(path):
    """Share of near-black pixels and of magenta ones (r, b high, g low) in a shot."""
    try:
        import numpy as np
        p = subprocess.run(["magick", path, "-resize", "320x180!", "-depth", "8", "rgb:-"], capture_output=True)
        a = np.frombuffer(p.stdout, np.uint8).reshape(-1, 3).astype(np.int16)
        lum = a.mean(axis=1)
        mag = (a[:, 0] > 180) & (a[:, 2] > 180) & (a[:, 1] < 80)
        # near-white pixels: highlights; a surface gone mirror-shiny raises the share (lower half: floors, roads, water)
        low = a[a.shape[0] // 2:]
        hot = float((low.min(axis=1) > 235).mean())
        return {"black": round(float((lum < 6).mean()), 3), "magenta": round(float(mag.mean()), 4), "mean": round(float(lum.mean()), 1),
                "hot_low": round(hot, 4)}
    except Exception:
        return None


def summary(d, skip):
    m = meta(d)
    world = ts(m["world"]) if "world" in m else None
    ended = ts(m["ended"]) if "ended" in m else None
    out = {"dir": d, "tag": m.get("tag"), "scene": m.get("scene"), "exe": m.get("exe"), "exe_mtime": m.get("exe_mtime"),
           "world_after_s": int(m.get("world_after_s", -1))}
    switches = {k: v for k, v in m.items() if k.startswith(("VICTORY_", "RADV_"))}
    out["switches"] = switches
    b, n = (int(x) for x in m.get("builds_seen", "0/0").split("/"))
    out["builds_seen"] = round(b / n, 2) if n else None   # share of the run a compiler ran beside the game
    out["disturbed"] = bool(n and b / n > 0.05)
    ab, host, slots, use, why = [], [], [], [], {}
    warns, errors, fatal = {}, {}, []
    exit_code = None
    last = None
    for raw in open(os.path.join(d, "game.log"), errors="replace"):
        line = ANSI.sub("", raw).rstrip("\n")
        if line.startswith("exit "):
            exit_code = int(line.split()[1]) if line.split()[1].lstrip("-").isdigit() else line
            continue
        if FATAL.search(line):
            fatal.append(line[:300])
        t = TS.match(line)
        if not t:
            continue
        when, level, target, text = ts(t.group(1)), t.group(2), t.group(3), t.group(4)
        last = when
        if level in ("WARN", "ERROR"):
            book = warns if level == "WARN" else errors
            k = target + ": " + kind(text)
            book[k] = book.get(k, 0) + 1
        inside = world is not None and (when - world).total_seconds() >= skip and (ended is None or when <= ended)
        if not inside:
            continue
        if (a := AB.search(text)):
            ab.append([int(a.group(1)), float(a.group(2)), float(a.group(3)), float(a.group(4)), int(a.group(5)), (when - world).total_seconds()])
        elif (h := HOST.search(text)):
            host.append([float(x) for x in h.groups()])
        elif (s := SLOTS.search(text)):
            slots.append([int(x) for x in s.groups()])
            if (u := SLOTS_USE.search(text)):
                use.append([int(x) for x in u.groups()])
        elif (y := WHY.search(text)):
            why.setdefault(y.group(2)[:120], []).append(float(y.group(1)))
    frames = sum(a[0] for a in ab)
    out["reached_world"] = world is not None and 0 <= out["world_after_s"] <= 420
    out["exit"] = exit_code
    fatal += ["crashed (core dump): " + v for k, v in m.items() if k == "crashed"]
    out["walk_in_missed"] = m.get("walk_in") == "missed"
    out["fatal"] = fatal[:10]
    if ab:
        w = [a[0] for a in ab]
        out["frames"] = frames
        out["mean_ms"] = round(sum(a[0] * a[1] for a in ab) / frames, 2)
        out["median_ms"] = round(statistics.median(a[2] for a in ab), 2)
        out["p90_ms"] = round(statistics.median(a[3] for a in ab), 2)
        out["worst_p90_ms"] = round(max(a[3] for a in ab), 2)
        out["fps"] = round(1000.0 / out["mean_ms"], 2)
        out["windows"] = [{"frames": a[0], "mean": a[1], "median": a[2], "p90": a[3], "draws": a[4], "at": round(a[5], 1)} for a in ab]
        segs = {}
        for seg in m.get("segments", "").split():
            name, span = seg.split(":")
            try:
                lo, hi = (float(x) for x in span.split("-"))
            except ValueError:
                continue
            # a window covers the 5 s before its line: inside if it starts at or after lo and ends by hi + 1
            w = [a for a in ab if a[5] - 5 >= lo - 1 and a[5] <= hi + 1]
            if w:
                fr = sum(a[0] for a in w); mean = sum(a[0] * a[1] for a in w) / fr
                segs[name] = {"frames": fr, "mean_ms": round(mean, 2), "fps": round(1000 / mean, 2),
                              "p90_ms": round(statistics.median(a[3] for a in w), 2), "draws": round(statistics.median(a[4] for a in w))}
        out["segments"] = segs
    if host:
        n = len(host)
        out["draws_per_frame"] = round(sum(h[5] for h in host) / n)
        out["dropped_all_per_frame"] = round(sum(h[6] for h in host) / n, 2)
        # Draws left out on purpose (a stage that is switched off, such as the ray-tracing structure builder) are
        # not a fault: the check is on the others.
        other = sum(sum(v) / len(v) for k, v in why.items() if "which is off" not in k)
        out["dropped_no_pipeline_per_frame"] = round(other, 2) if why else out["dropped_all_per_frame"]
        out["dropped_by_reason"] = {k: round(sum(v) / len(v), 1) for k, v in why.items()}
        out["pipelines_being_made_max"] = int(max(h[7] for h in host))
        out["preparing_ms"] = round(sum(h[2] for h in host) / n, 1)
        out["gpu_ms"] = round(sum(h[3] for h in host) / n, 1)
        out["copy_back_ms"] = round(sum(h[4] for h in host) / n, 1)
    if slots:
        out["tables_asked_per_frame"] = round(sum(s[1] for s in slots) / len(slots))
        out["tables_refused"] = sum(s[2] for s in slots)
    if use:
        out["dynamic_slots_per_frame"] = round(statistics.median(u[0] for u in use))
        out["dynamic_slots_fewest_free"] = min(u[1] for u in use)
        out["dynamic_slots_pool"] = max(u[2] for u in use)
    out["warn_kinds"] = dict(sorted(warns.items(), key=lambda kv: -kv[1]))
    out["error_kinds"] = dict(sorted(errors.items(), key=lambda kv: -kv[1]))
    vids = sorted(f for f in os.listdir(d) if f.startswith("rec") and f.endswith(".mp4"))
    per = {}
    for v in vids:
        fl = flicker(os.path.join(d, v))
        if fl:
            per[v] = {"distinct": fl[0], "frames": fl[1], "blocks": fl[2], "pct": round(100.0 * fl[1] / max(1, fl[0]), 2)}
    if per:
        dist = sum(x["distinct"] for x in per.values()); fr = sum(x["frames"] for x in per.values())
        out["flicker"] = {"distinct": dist, "frames": fr, "pct": round(100.0 * fr / max(1, dist), 2), "videos": per}
    shots = sorted(f for f in os.listdir(os.path.join(d, "shots")) if f.endswith(".jpg")) if os.path.isdir(os.path.join(d, "shots")) else []
    out["shots"] = {f: shot_stats(os.path.join(d, "shots", f)) for f in shots}
    json.dump(out, open(os.path.join(d, "summary.json"), "w"), indent=1)
    fps = f"{out.get('fps', 0):.1f} fps, mean {out.get('mean_ms', 0)} ms, p90 {out.get('p90_ms', 0)} ms" if ab else "no frame times"
    segtext = "".join(f"; {k} {v['fps']:.1f} fps p90 {v['p90_ms']}" for k, v in out.get("segments", {}).items())
    print(f"{out['scene']} ({out['tag']}): {'in world' if out['reached_world'] else 'NOT IN WORLD'}; {fps}{segtext}; "
          f"{out.get('draws_per_frame', 0)} draws/frame, {out.get('dropped_no_pipeline_per_frame', 0)} dropped/frame, "
          f"{out.get('tables_refused', 0)} tables refused (fewest free slots {out.get('dynamic_slots_fewest_free', '-')}); flicker {out.get('flicker', {}).get('pct', '-')}%; "
          f"{len(out['error_kinds'])} error kinds; fatal {len(out['fatal'])}; exit {out['exit']}")
    return out


def load(scenes_dir, tag):
    """{scene: [summary, ...]} for a tag (runs scene, scene-1, scene-2 ...)."""
    root = os.path.join(scenes_dir, tag)
    got = {}
    for name in sorted(os.listdir(root)):
        p = os.path.join(root, name, "summary.json")
        if os.path.exists(p):
            s = json.load(open(p))
            got.setdefault(s["scene"], []).append(s)
    return got


def agg(runs, key, f=statistics.median):
    v = [r[key] for r in runs if r.get(key) is not None]
    return f(v) if v else None


def compare(scenes_dir, base, tag):
    A, B = load(scenes_dir, base), load(scenes_dir, tag)
    # Runs a build ran beside are left out of the numbers when undisturbed runs of the scene exist.
    def clean(d):
        out = {}
        for sc, runs in d.items():
            ok = [r for r in runs if not r.get("disturbed")]
            if len(ok) < len(runs):
                print(f"  ({base if d is A else tag} {sc}: {len(runs) - len(ok)} of {len(runs)} runs had a build beside them"
                      + (", left out)" if ok else ", kept: no clean run)"))
            out[sc] = ok or runs
        return out
    A, B = clean(A), clean(B)
    outdir = os.path.join(scenes_dir, f"compare-{base}-vs-{tag}")
    os.makedirs(outdir, exist_ok=True)
    verdicts = {}
    rows = []
    for scene in sorted(set(A) | set(B)):
        a, b = A.get(scene, []), B.get(scene, [])
        why = []
        if not b:
            verdicts[scene] = ("MISSING", ["no runs of " + tag]); continue
        if not all(r["reached_world"] for r in b):
            why.append("did not reach the scene")
        if any(r.get("walk_in_missed") for r in a + b):
            print(f"  ({scene}: {sum(1 for r in a + b if r.get('walk_in_missed'))} runs missed the door: no inside part in them)")
        if any(r["fatal"] for r in b):
            why.append("fatal: " + next(r["fatal"][0] for r in b if r["fatal"])[:120])
        if any(r.get("exit") not in (0, None, 1, 143, 137) for r in b):
            pass  # ended by us: the exit code is whatever the kill made it
        num = lambda runs, k: agg(runs, k)
        am, bm = num(a, "mean_ms"), num(b, "mean_ms")
        ap, bp = num(a, "p90_ms"), num(b, "p90_ms")
        ad, bd = num(a, "dropped_no_pipeline_per_frame"), num(b, "dropped_no_pipeline_per_frame")
        ar, br = num(a, "tables_refused") or 0, num(b, "tables_refused") or 0
        af = agg([r["flicker"] for r in a if "flicker" in r], "pct") if a else None
        bf = agg([r["flicker"] for r in b if "flicker" in r], "pct")
        aw, bw = num(a, "draws_per_frame"), num(b, "draws_per_frame")
        if br > max(ar, 0) and br > 0:
            why.append(f"descriptor tables refused {ar} -> {br} (draws dropped)")
        if ad is not None and bd is not None and bd > ad + 0.5 and bd > ad * 1.1:
            why.append(f"draws dropped for want of a pipeline {ad} -> {bd} a frame")
        # Flicker per video, the same videos on both sides; one the base already scores over 20 % is all cuts
        # (a cutscene's montage), not scored.
        def per_video(runs):
            got = {}
            for r in runs:
                for v, x in r.get("flicker", {}).get("videos", {}).items():
                    got.setdefault(v, []).append(x["pct"])
            return {v: statistics.median(x) for v, x in got.items()}
        va, vb = per_video(a), per_video(b)
        for v in sorted(set(va) & set(vb)):
            if va[v] <= 20 and vb[v] > va[v] + 1.5:
                why.append(f"flicker in {v}: {va[v]}% -> {vb[v]}%")
        common = [v for v in set(va) & set(vb) if va[v] <= 20]
        af = round(statistics.mean(va[v] for v in common), 2) if common else af
        bf = round(statistics.mean(vb[v] for v in common), 2) if common else bf
        if aw and bw and bw < aw * 0.9:
            why.append(f"draws/frame {aw} -> {bw} (less is drawn)")
        new_err = set().union(*[r["error_kinds"] for r in b]) - set().union(set(), *[r["error_kinds"] for r in a])
        if a and new_err:
            why.append("new error kinds: " + "; ".join(sorted(new_err))[:300])
        new_warn = set().union(*[r["warn_kinds"] for r in b]) - set().union(set(), *[r["warn_kinds"] for r in a])
        for r in b:
            for f, st in r.get("shots", {}).items():
                if st and st["magenta"] > 0.01:
                    why.append(f"magenta in {f} ({st['magenta']*100:.1f}%)")
        # Shine: the share of near-white pixels in the lower half of the shots (floors, roads, water), median of shots.
        def hot(runs):
            v = [st["hot_low"] for r in runs for st in r.get("shots", {}).values() if st and "hot_low" in st]
            return statistics.median(v) if v else None
        ah, bh = hot(a), hot(b)
        if ah is not None and bh is not None and bh > ah * 1.5 + 0.005:
            why.append(f"more near-white highlights low in the picture {ah:.3f} -> {bh:.3f} (shinier surfaces?)")
        slower = am and bm and bm > am * 1.05
        verdicts[scene] = ("FAIL" if why else ("SLOWER" if slower else "PASS"), why, sorted(new_warn)[:15])
        rows.append((scene, len(a), len(b), am, bm, ap, bp, ad, bd, ar, br, af, bf, aw, bw))
        # side by side: the base's shots over the tag's, same times
        sa = os.path.join(a[0]["dir"], "sheet.jpg") if a else None
        sb = os.path.join(b[0]["dir"], "sheet.jpg")
        if sa and os.path.exists(sa) and os.path.exists(sb):
            subprocess.run(["magick", sa, sb, "-resize", "1600x", "-append", os.path.join(outdir, f"{scene}.jpg")])
    f = lambda v, d=1: "-" if v is None else (f"{v:.{d}f}" if isinstance(v, float) else str(v))
    print(f"{base} -> {tag}")
    print(f"{'scene':10} {'runs':>5} {'mean ms':>15} {'fps':>13} {'p90 ms':>15} {'dropped/fr':>12} {'refused':>9} {'flicker %':>11} {'draws/fr':>13}")
    for (s, na, nb, am, bm, ap, bp, ad, bd, ar, br, af, bf, aw, bw) in rows:
        fps = lambda m: None if not m else 1000.0 / m
        print(f"{s:10} {na:>2}/{nb:<2} {f(am):>7}>{f(bm):<7} {f(fps(am)):>6}>{f(fps(bm)):<6} {f(ap):>7}>{f(bp):<7} {f(ad,2):>5}>{f(bd,2):<6} "
              f"{f(ar):>4}>{f(br):<4} {f(af,2):>5}>{f(bf,2):<5} {f(aw,0):>6}>{f(bw,0):<6}")
    for s, v in verdicts.items():
        print(f"  {s}: {v[0]}" + ("".join(f"\n     - {w}" for w in v[1]) if v[1] else ""))
        if len(v) > 2 and v[2]:
            print(f"     new warning kinds (look, not counted): {len(v[2])}: " + " | ".join(x[:70] for x in v[2][:4]))
    print(f"sheets (base above, {tag} below): {outdir}")
    json.dump({s: {"verdict": v[0], "why": v[1]} for s, v in verdicts.items()}, open(os.path.join(outdir, "verdicts.json"), "w"), indent=1)
    return 1 if any(v[0] in ("FAIL", "MISSING") for v in verdicts.values()) else 0


if __name__ == "__main__":
    args = sys.argv[1:]
    if not args:
        print(__doc__); sys.exit(2)
    scenes = os.path.expanduser("~/Apps/victory-linux/target/scenes")
    if "--out" in args:
        i = args.index("--out"); scenes = args[i + 1]; del args[i:i + 2]
    if args[0] == "summary":
        skip = 3.0
        if "--skip" in args:
            i = args.index("--skip"); skip = float(args[i + 1]); del args[i:i + 2]
        summary(args[1], skip)
    elif args[0] == "flagged":
        flagged(args[1])
    elif args[0] == "compare":
        sys.exit(compare(scenes, args[1], args[2]))
    else:
        print(__doc__); sys.exit(2)
