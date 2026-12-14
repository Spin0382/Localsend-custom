#!/usr/bin/env python3
"""Run both LocalSend builds under a virtual X display and compare frame timings."""
import os
import statistics
import subprocess
import time

DISPLAY = os.environ.get("DISPLAY", ":99")

def frames(path):
    rows = []
    if not os.path.exists(path):
        return rows
    with open(path) as f:
        for line in f:
            p = line.split()
            # The probe writes: frame <buildMs> <rasterMs> <totalMs>; the first line is the header.
            if len(p) == 4 and p[0] == "frame":
                try:
                    rows.append((float(p[1]), float(p[2]), float(p[3])))
                except ValueError:
                    continue
    return rows

def pct(vals, q):
    vals = sorted(vals)
    return vals[min(len(vals) - 1, int(round(q * (len(vals) - 1))))] if vals else float("nan")

def window_geometry(wid):
    out = subprocess.run(["xdotool", "getwindowgeometry", "--shell", str(wid)], capture_output=True, text=True).stdout
    g = {}
    for line in out.splitlines():
        if "=" in line:
            k, v = line.split("=", 1)
            g[k] = int(v)
    return g

def drive(binary, i):
    log = f"measurements/frames-{os.path.basename(os.path.dirname(binary))}-{i}.log"
    env = dict(os.environ, DISPLAY=DISPLAY, LOCALSEND_FRAME_LOG=os.path.abspath(log), GDK_BACKEND="x11")
    proc = subprocess.Popen([binary], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, cwd=os.path.dirname(os.path.abspath(binary)))
    wid = None
    for _ in range(150):
        time.sleep(0.1)
        out = subprocess.run(["xdotool", "search", "--name", "LocalSend"], capture_output=True, text=True).stdout.split()
        if out:
            wid = out[-1]
            break
    if not wid:
        proc.kill()
        print(f"{binary}: no window")
        return log, []
    time.sleep(3.0)
    g = window_geometry(wid)
    y = g["Y"] + g["HEIGHT"] - 35
    third = g["WIDTH"] / 3.0
    for seq in (1, 2, 0, 1, 0, 2):
        x = g["X"] + third * (seq + 0.5)
        subprocess.run(["xdotool", "mousemove", str(int(x)), str(int(y)), "click", "1"], env=dict(os.environ, DISPLAY=DISPLAY))
        time.sleep(1.2)
    proc.terminate()
    try:
        proc.wait(timeout=5)
    except subprocess.TimeoutExpired:
        proc.kill()
    return log, frames(log)

os.makedirs("measurements", exist_ok=True)
summary = []
for variant in ("base", "fixed"):
    for i in (1, 2):
        log, rows = drive(os.path.abspath(f"{variant}/localsend_app"), i)
        if not rows:
            print(f"{variant} run {i}: no frames")
            continue
        build = [r[0] for r in rows]
        raster = [r[1] for r in rows]
        total = [r[2] for r in rows]
        slow = sum(1 for t in total if t > 16.7)
        line = (f"{variant} run {i}: frames={len(rows)} "
                f"build p50={pct(build,.5):.2f} p95={pct(build,.95):.2f} max={max(build):.2f} | "
                f"raster p50={pct(raster,.5):.2f} p95={pct(raster,.95):.2f} | "
                f"total p50={pct(total,.5):.2f} p95={pct(total,.95):.2f} slow={slow} ({100*slow/len(rows):.1f}%)")
        print(line)
        summary.append(line)

with open("measurements/summary.txt", "w") as f:
    f.write("\n".join(summary) + "\n")
