#!/usr/bin/python3
"""Steers the player by what is on screen (timed stick pushes do not turn or walk the same amount twice).

  walk.py face <pad.txt> <ref.png> [--thr 0.6] [--max 48]
      small camera turns (RX) until the picture looks like <ref.png> (64x36 grey, normalised correlation >= thr)
  walk.py prompt <pad.txt> <template.png> [--step "LX=-1"] [--thr 0.8] [--max 14]
      small steps (<step>, then a nudge forward so he faces what is ahead) until <template.png> (a button prompt
      as a 960x540 grab shows it) is on screen
  walk.py score <ref.png> <template.png> <image...>     (offline: the two scores of saved shots)

Exit code 0 when found, 1 when not. Each step is printed (seconds, score).
"""
import subprocess, sys, time
import numpy as np


def pad(path, words):
    with open(path + ".tmp", "w") as f:
        f.write(words + "\n")
    import os
    os.replace(path + ".tmp", path)


def push(path, words, secs, rest):
    pad(path, words); time.sleep(secs); pad(path, ""); time.sleep(rest)


def window():
    out = subprocess.run(["wmctrl", "-l"], capture_output=True, text=True).stdout
    for line in out.splitlines():
        if "| VIctory" in line:
            return line.split()[0]
    return None


def grab(w, h):
    wid = window()
    if not wid:
        return None
    raw = subprocess.run(["ffmpeg", "-hide_banner", "-loglevel", "error", "-f", "x11grab", "-window_id", wid, "-i", ":0.0",
                          "-frames:v", "1", "-vf", f"scale={w}:{h},format=gray", "-f", "rawvideo", "-"], capture_output=True).stdout
    if len(raw) < w * h:
        return None
    return np.frombuffer(raw[: w * h], np.uint8).reshape(h, w).astype(np.float32)


def load(p, size=None):
    args = ["magick", p] + (["-resize", f"{size[0]}x{size[1]}!"] if size else []) + ["-colorspace", "gray", "-depth", "8", "gray:-"]
    raw = subprocess.run(args, capture_output=True).stdout
    if size:
        w, h = size
    else:
        w, h = map(int, subprocess.run(["identify", "-format", "%w %h", p], capture_output=True, text=True).stdout.split())
    return np.frombuffer(raw, np.uint8).reshape(h, w).astype(np.float32)


def ncc(a, b):
    a = a - a.mean(); b = b - b.mean()
    return float((a * b).sum() / (np.sqrt((a * a).sum() * (b * b).sum()) + 1e-6))


def match(img, t):
    """Best normalised correlation of template t anywhere in img (FFT products, sliding sums for the norms)."""
    th, tw = t.shape
    tz = t - t.mean(); tn = np.sqrt((tz * tz).sum())
    num = np.fft.irfft2(np.fft.rfft2(img) * np.fft.rfft2(tz[::-1, ::-1], s=img.shape), s=img.shape)[th - 1:, tw - 1:]
    c1 = np.cumsum(np.cumsum(np.pad(img, ((1, 0), (1, 0))), 0), 1)
    c2 = np.cumsum(np.cumsum(np.pad(img * img, ((1, 0), (1, 0))), 0), 1)
    box = lambda c: c[th:, tw:] - c[:-th, tw:] - c[th:, :-tw] + c[:-th, :-tw]
    n = th * tw; s1, s2 = box(c1), box(c2)
    var = np.maximum(s2 - s1 * s1 / n, 1e-6)
    r = num / (np.sqrt(var) * tn + 1e-6)
    r[var / n < 100] = 0   # flat patches (sky, a white wall): no shape to match
    return float(r.max())


def prompt_score(img, tpl):
    return match(img[int(img.shape[0] * 0.3):], tpl)   # prompts are low on the screen


def opt(args, name, default, kind=str):
    if name in args:
        i = args.index(name); v = kind(args[i + 1]); del args[i:i + 2]; return v
    return default


def main():
    a = sys.argv[1:]
    if not a:
        print(__doc__); return 2
    cmd = a[0]
    if cmd == "score":
        ref, tpl = load(a[1]), load(a[2])
        for p in a[3:]:
            print(f"{p}: facing {ncc(load(p, (64, 36)), ref):.2f}  prompt {prompt_score(load(p, (960, 540)), tpl):.2f}")
        return 0
    t0 = time.time()
    if cmd == "face":
        thr, most = opt(a, "--thr", 0.6, float), opt(a, "--max", 48, int)
        padf, ref = a[1], load(a[2])
        best, last = -1.0, None
        for i in range(most):
            img = grab(64, 36)
            if img is None:
                return 1
            s = ncc(img, ref)
            print(f"face {time.time() - t0:5.1f}s step {i}: {s:.2f}", flush=True)
            if s >= thr:
                return 0
            # past a clear peak: turn back the other way, in the same small steps
            if best > 0.35 and s < best - 0.15:
                push(padf, "RX=1", 0.25, 0.35); continue
            best = max(best, s)
            push(padf, "RX=-1", 0.25, 0.35)   # short pushes: the turn does not speed up
        return 1
    if cmd == "prompt":
        thr, most, step = opt(a, "--thr", 0.8, float), opt(a, "--max", 14, int), opt(a, "--step", "LX=-1")
        padf, tpl = a[1], load(a[2])
        for i in range(most):
            img = grab(960, 540)
            if img is None:
                return 1
            s = prompt_score(img, tpl)
            print(f"prompt {time.time() - t0:5.1f}s step {i}: {s:.2f}", flush=True)
            if s >= thr:
                return 0
            push(padf, step, 0.3, 0.2)
            push(padf, "LY=1", 0.3, 0.5)   # face what is ahead: the prompt shows when he faces the handle
        return 1
    print(__doc__); return 2


if __name__ == "__main__":
    sys.exit(main())
