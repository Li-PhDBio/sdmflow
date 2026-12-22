"""Compare pseudo-absence membership with bm_PseudoAbsences, including repeated sets."""
from collections import defaultdict
import csv
import json
import os
from pathlib import Path
import subprocess
import sys
import time

if not __debug__:
    raise RuntimeError("Assertions must be enabled")
exe, base, ref, work = (Path(p).resolve(strict=True) for p in sys.argv[1:5])
job = work / ("background-" + str(time.time_ns()))
job.mkdir()
print("Output", job, flush=True)
variables = ["bio3", "bio4", "bio7", "bio11", "bio12"]
cases = {
    "raster": ("random", [200, 200, 200], 42),
    "varying": ("random", [120, 80, 120, 70], 314),
    "masked": ("random", [100, 200], 2718),
    "sre": ("sre", [180, 180, 180], 42),
    "band": ("disk", [13, 16], 42),
    "outside": ("disk", [350, 350], 42),
    "coarser": ("random", [100, 100], 42),
    "coarse3": ("random", [35, 35], 42),
    "points": ("random", [200, 200], 42),
    "pointsizes": ("random", [100, 130, 100], 314),
    "single": ("random", [300], 42),
    "points_sre": ("sre", [140, 140], 42),
}


def read(path):
    with path.open(encoding="utf-8-sig", newline="") as stream:
        return list(csv.DictReader(stream))


raw = read(base / "reference_continuous.csv")
errors = []
total = runs = 0
for case in sys.argv[5:] or cases:
    strategy, sizes, seed = cases[case]
    points = case.startswith("points")
    config = dict(observations=str(ref / "candidates.csv" if points else base / "presences.csv"),
                  response="presence", pseudo_absence=strategy, pa_repetitions=len(sizes),
                  reference_sampling=True, background_sizes=sizes, background=sizes[0],
                  weights="uniform", models=["GLM"], folds=3, seed=seed, importance_reps=0,
                  sre_quantile=.1)
    if points:
        config["table_columns"] = variables
    else:
        config["layers"] = [str(base / "current" / (v+".tif")) for v in variables]
    if case in ("coarser", "coarse3"):
        config["aggregation"] = 2 if case == "coarser" else 3
    if case == "masked":
        config["mask"] = str(ref / "mask.tif")
    if case == "band":
        config.update(min_km=120, max_km=210)
    if case == "outside":
        config["min_km"] = 250
    path = job / (case + ".json")
    path.write_text(json.dumps(config, indent=2), encoding="utf8")
    output = job / case
    proc = subprocess.run([exe, "--project", path, output], cwd=job, capture_output=True,
                          env={**os.environ, "PATH": "", "R_HOME": "", "JAVA_HOME": ""}, timeout=300)
    if proc.returncode:
        print("ERROR", case, proc.returncode, proc.stderr.decode("utf8", "replace")[:160], flush=True)
        errors.append(case)
        continue
    expected = defaultdict(set)
    for row in read(ref / (case + ".csv")):
        expected[int(row["run"])].add(int(row["cell"]))
    assert len(expected) == len(sizes)
    for i, count in enumerate(sizes, 1):
        folder = output / f"PA{i}_RUN1" if len(sizes) > 1 else output
        samples = read(folder / "samples.csv")
        audit = json.loads((folder / "audit.json").read_bytes())
        assert audit["status"] == "complete" and audit["requested_background"] == count
        obs = {}
        for row in samples:
            index = int(raw[int(row["source_row"]) - 2]["id"]) if points else int(row["pixel_id"])
            assert index not in obs
            obs[index] = row
        ids = {key for key, row in obs.items() if int(float(row["response"])) == 0}
        assert len(ids) == len(expected[i]) == count
        delta = len(ids.symmetric_difference(expected[i]))
        if case.startswith("coarse"):
            full = {int(r["cell"]): r for r in read(ref / f"{case}-full-{i}.csv")}
            delta += len(obs.keys() ^ full.keys())
            for pixel in obs.keys() & full.keys():
                if any(abs(float(obs[pixel]["var_"+v])-float(full[pixel][v])) > 1e-7 for v in variables):
                    delta += 1
        else:
            assert len(samples) == 661 + count
        print(case, i, count, "mismatches", delta, flush=True)
        if delta:
            errors.append([case, i, delta])
        runs += 1
        total += count
print("Sets", runs, "selected", total, "errors", errors)
if errors or runs == 0:
    sys.exit(1)
