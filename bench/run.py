"""Times each bench/*.fox with the `profiling` build: best and median of --runs runs, in ms.

--save records the medians as the baseline (target/bench-baseline.csv) that later runs compare to.
"""

import argparse
import csv
import subprocess
import sys
import time
from pathlib import Path

bench = Path(__file__).resolve().parent
root = bench.parent
exe = root / "target" / "profiling" / ("fox.exe" if sys.platform == "win32" else "fox")
base_file = root / "target" / "bench-baseline.csv"

ap = argparse.ArgumentParser(description="Time the bench/*.fox workloads.")
ap.add_argument("filter", nargs="?", default="", help="only scripts whose name contains this")
ap.add_argument("--runs", type=int, default=5, help="repetitions per script (default 5)")
ap.add_argument("--save", action="store_true", help="record the medians as the baseline")
args = ap.parse_args()

base = {}
if base_file.exists():
    with base_file.open(newline="") as f:
        base = {r["name"]: float(r["median"]) for r in csv.DictReader(f)}

rows = []
for script in sorted(bench.glob("*.fox")):
    if args.filter not in script.stem:
        continue
    times = []
    for _ in range(args.runs):
        start = time.perf_counter()
        code = subprocess.run([exe, script], stdout=subprocess.DEVNULL).returncode
        times.append((time.perf_counter() - start) * 1000)
        if code != 0:
            sys.exit(f"{script.name} failed (exit {code})")
    times.sort()
    median = round(times[args.runs // 2])
    delta = f"{(median / base[script.stem] - 1) * 100:+.0f}%" if script.stem in base else ""
    rows.append((script.stem, round(times[0]), median, delta))

header = ("name", "best", "median", "vs_base")
widths = [max(len(str(r[i])) for r in [header, *rows]) for i in range(len(header))]
for r in [header, *rows]:
    print("  ".join(str(v).ljust(w) for v, w in zip(r, widths)).rstrip())

if args.save:
    with base_file.open("w", newline="") as f:
        w = csv.writer(f)
        w.writerow(("name", "median"))
        w.writerows((r[0], r[2]) for r in rows)
    print(f"baseline saved to {base_file}")
