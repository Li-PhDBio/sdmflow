"""Fit and replay full CTA projects; independently compare held and refitted predictions."""
import csv
import json
import math
from pathlib import Path
import subprocess
import sys
import tempfile

if not __debug__:
    raise RuntimeError("Assertions required")
exe, source, reference, work = (Path(p).resolve(strict=True) for p in sys.argv[1:])
job = Path(tempfile.mkdtemp(dir=work, prefix="models-stoc-"))
print(job, flush=True)


def read(path):
    with path.open(encoding="utf-8-sig", newline="") as stream:
        return list(csv.DictReader(stream))


total = bad = jobs = 0
for kind in ("count", "abundance", "relative", "ordinal", "multiclass"):
    data = source / kind / "stoc.csv"
    raw = read(data)
    categorical = kind in ("ordinal", "multiclass")
    for method in ("kfold", "random", "block"):
        cfg = dict(models=["CTA"], observations=str(data), response=kind, weights="uniform",
                   reference_options=True, importance_reps=0, folds=5, seed=42,
                   cv=method if method == "block" else "biomod_" + method,
                   cv_repetitions=1 if method == "block" else 3, training_fraction=.73,
                   ensemble="EMmode" if categorical else "EMmean",
                   table_columns=["temp", "precip", "cover_agri", "cover_water", "cover_wet", "sdiv_hab"])
        out = job / (kind + "-" + method)
        path = out.with_suffix(".json")
        path.write_text(json.dumps(cfg), encoding="utf8")
        subprocess.run([exe, "--project", path, out], check=True, cwd=job, timeout=240)
        truth = {}
        for row in read(reference / kind / (method + ".csv")):
            key = row["run"], int(row["points"])
            assert key not in truth
            truth[key] = float(row["pred"])
        width = {"block": 4, "kfold": 5, "random": 1}[method]
        assert len(truth) == len(raw) * (1 + width * cfg["cv_repetitions"])
        errors = []
        for rep in range(cfg["cv_repetitions"]):
            folder = out if method == "block" else out / f"PA1_RUN{rep+1}"
            rows = read(folder / "samples.csv")
            assert len(rows) == len(raw)
            for i, row in enumerate(rows, 1):
                assert int(row["source_row"]) == i+1
                errors.append(abs(float(row["full_CTA"]) - truth["allRun", i]))
                fold = int(row["fold"])
                if fold:
                    errors.append(abs(float(row["oof_CTA"]) - truth[f"RUN{rep*width+fold}", i]))
                else:
                    assert method == "random" and not row["oof_CTA"]
            if rep == 1:
                replay = job / ("replay-" + kind + "-" + method)
                subprocess.run([exe, "--project", folder / "project.json", replay], check=True, cwd=job, timeout=240)
                for filename in ["samples.csv", "calibration.csv"]:
                    assert (folder / filename).read_bytes() == (replay / filename).read_bytes()
            jobs += 1
        diff = sum(not math.isfinite(e) or e > (0 if categorical else 1e-6) for e in errors)
        print(kind, method, len(errors), max(errors), diff, flush=True)
        total += len(errors)
        bad += diff
print("CTA", jobs, total, bad, "mismatches")
assert jobs == 35 and not bad
