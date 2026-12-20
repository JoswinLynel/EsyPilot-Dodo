"""Summarises scripts/measure.ps1 output: the self-test's checks and, per measured phase, CPU and memory as median and
range. Usage: python -I scripts/summarise.py <folder written by measure.ps1>"""
import csv
import json
import statistics
import sys
from pathlib import Path

sys.stdout.reconfigure(encoding='utf-8')  # results hold names like Löschen and test text with emoji

folder = Path(sys.argv[1])
result = json.loads((folder / "selftest.json").read_text(encoding="utf-8"))
rows = list(csv.DictReader(open(folder / "samples.csv", encoding="ascii")))

for c in result["checks"]:
    mark = "INFO" if c["name"].startswith("diag_") else {True: "PASS", False: "FAIL", None: "SKIP"}[c["pass"]]
    print(f"{mark}  {c['name']}: {c['detail']}")
print()
print("| Phase | Seconds | CPU % of machine, median (range) | Working set MB, median (range) | Private MB, median (range) | Processes |")
print("|---|---|---|---|---|---|")
for p in result["phases"]:
    inside = [r for r in rows if p["start_ms"] <= int(r["unix_ms"]) <= p["end_ms"]]
    if not inside:
        continue
    def col(name):
        v = [float(r[name]) for r in inside]
        return f"{statistics.median(v):.2f} ({min(v):.2f} to {max(v):.2f})" if name.startswith("cpu") else f"{statistics.median(v):.0f} ({min(v):.0f} to {max(v):.0f})"
    procs = sorted({r["processes"] for r in inside})
    print(f"| {p['name']} | {len(inside)} | {col('cpu_pct_of_machine')} | {col('working_set_mb')} | {col('private_mb')} | {', '.join(procs)} |")
