"""Perturb only outer-fold responses to detect leakage into inner tree selection."""
import csv
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

if not __debug__:
    raise RuntimeError("Assertions required")
exe, base, work = (Path(p).resolve(strict=True) for p in sys.argv[1:])
job = Path(tempfile.mkdtemp(dir=work, prefix="gbm-isolation-"))
with (base / "observations.csv").open(encoding="utf-8-sig", newline="") as f:
    data = list(csv.DictReader(f))
assert len(data) == 2488
runs = []
for case in ("original", "holdout-flipped"):
    obs = job / (case + ".csv")
    with obs.open("x", newline="", encoding="utf8") as f:
        writer = csv.DictWriter(f, fieldnames=list(data[0]))
        writer.writeheader()
        for row in data:
            if case != "original" and row["fold"] == "1":
                row = dict(row, presence=1-int(row["presence"]))
            writer.writerow(row)
    cfg = dict(observations=str(obs), response="binary", models=["GBM"], weights="uniform",
               layers=[str(base / "current" / "bio3.tif")], cv="user", seed=42, importance_reps=0,
               tree=dict(trees=120, gbm_cv_folds=3, gbm_depth=4, gbm_shrinkage=.3))
    settings = obs.with_suffix(".json")
    settings.write_text(json.dumps(cfg), encoding="utf8")
    out = job / case
    subprocess.run([exe, "--project", settings, out], cwd=job, check=True, timeout=120,
                   env={**os.environ, "PATH":"", "R_HOME":"", "PYTHONPATH":""})
    report = json.loads((out / "metrics.json").read_bytes())["GBM"]
    first = report["folds"][0]
    assert first["fold"] == 1 and first["n_train"] == sum(row["fold"] != "1" for row in data)
    selection = first["gbm_selection"]
    assert 1 <= selection["selected_trees"] < 120
    model = json.loads((out / "folds/RUN1/GBM/models.json").read_bytes())["fits"]
    assert len(model[0]["forest"]) == selection["selected_trees"]
    runs.append((selection, model, first["validation"], (out / "models.json").read_bytes()))
assert runs[0][:2] == runs[1][:2]
assert runs[0][2] != runs[1][2] and runs[0][3] != runs[1][3]
print("ISOLATED", runs[0][0], "held labels changed, fitted fold unchanged")
