#!/usr/bin/env python3
import argparse
import hashlib
import json
import os
import pathlib
import platform
import statistics
import time

from gui_harness import Desktop, ROOT

parser = argparse.ArgumentParser()
parser.add_argument("--runs", type=int, default=10)
parser.add_argument("--idle-seconds", type=float, default=60)
args = parser.parse_args()
assert args.runs >= 1 and args.idle_seconds > 0


def memory(pid):
    lines = pathlib.Path(f"/proc/{pid}/smaps_rollup").read_text().splitlines()
    fields = {line.split(":")[0]: int(line.split()[1]) for line in lines if line.startswith(("Rss:", "Pss:"))}
    return {key.lower() + "_mb": round(value * 1024 / 1_000_000, 3) for key, value in fields.items()}


def ticks(pid):
    values = pathlib.Path(f"/proc/{pid}/stat").read_text().rsplit(")", 1)[1].split()
    return int(values[11]) + int(values[12])


with Desktop() as desktop:
    startup = []
    wall = []
    for index in range(args.runs):
        began = time.monotonic()
        startup.append(desktop.start())
        wall.append((time.monotonic() - began) * 1000)
        if index != args.runs - 1:
            desktop.stop()
    time.sleep(2)
    pid = desktop.process.pid
    before = ticks(pid)
    began = time.monotonic()
    time.sleep(args.idle_seconds)
    elapsed = time.monotonic() - began
    cpu = (ticks(pid) - before) / os.sysconf("SC_CLK_TCK") / elapsed * 100
    result = {
        "host": platform.platform(), "display": "Xvfb 1280x900, X11, Iced/wgpu Vulkan",
        "scope": "warm cache; isolated test session bus without service activation; no active model",
        "startup_first_frame_ms": startup,
        "startup_median_ms": round(statistics.median(startup), 3),
        "startup_max_ms": round(max(startup), 3),
        "external_launch_to_observed_ready_ms": [round(value, 3) for value in wall],
        "idle_seconds": round(elapsed, 3), "idle_cpu_one_core_percent": round(cpu, 4),
        **memory(pid),
        "binary_bytes": (ROOT / "target/release/qyroq").stat().st_size,
        "binary_sha256": hashlib.sha256((ROOT / "target/release/qyroq").read_bytes()).hexdigest(),
        "package_bytes": max((ROOT / "dist").glob("qyroq_*_amd64.deb"), key=lambda p:p.stat().st_mtime).stat().st_size,
        "cold_cache": "not measured", "real_desktop": "recorded separately",
    }
    result["targets"] = {
        "package_le_15_mb": result["package_bytes"] <= 15_000_000,
        "pss_le_50_mb": result["pss_mb"] <= 50,
        "rss_le_50_mb": result["rss_mb"] <= 50,
        "startup_median_lt_500_ms": result["startup_median_ms"] < 500,
        "idle_cpu_lt_half_percent": result["idle_cpu_one_core_percent"] < 0.5,
    }
    (ROOT / "output").mkdir(exist_ok=True)
    (ROOT / "output/benchmark.json").write_text(json.dumps(result, indent=2) + "\n")
    print(json.dumps(result, indent=2))
