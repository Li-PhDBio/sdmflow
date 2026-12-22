"""Verify weighted probit scaling without fitting on any held-out labels."""
import csv
import json
import math
import os
from pathlib import Path
import subprocess
import sys
import time

if not __debug__:
    raise RuntimeError("Assertions must be enabled")
exe, base, ref, work = (Path(p).resolve(strict=True) for p in sys.argv[1:])
job = work / ("scale-" + str(time.time_ns()))
job.mkdir()


def rows(file):
    with file.open(encoding="utf-8-sig", newline="") as stream:
        return list(csv.DictReader(stream))


params = {(round(100*float(row["prevalence"])), int(row["fold"])): row
          for row in rows(ref / "coefficients.csv")}
assert len(params) == 24
print("Output", job, flush=True)
n = 0
for percentage in (10, 30, 50, 75):
    targets = {(int(r["source_row"]), int(r["fold"])): r
               for r in rows(ref / f"scale-{percentage}.csv")}
    assert len(targets) == 2488 * 6
    for scaled in (False, True):
        out = job / f"glms-{percentage}-{int(scaled)}"
        config = dict(observations=str(base / "observations.csv"), models=["GLM"],
                      layers=[str(base / "current" / (name + ".tif"))
                              for name in ("bio3", "bio4", "bio7", "bio11", "bio12")],
                      response="binary", cv="user", weights="balanced", prevalence=percentage/100,
                      scale_models=scaled, importance_reps=0, ridge=0, formula="simple")
        f = out.with_suffix(".json")
        f.write_text(json.dumps(config, indent=2), encoding="utf8")
        subprocess.run([str(exe), "--project", str(f), str(out)], cwd=job,
                       env={**os.environ, "PATH": "", "R_HOME": "", "JAVA_HOME": ""},
                       timeout=120, check=True)
        worst = 0
        for k in range(6):
            path = out / "folds" / f"RUN{k}" / "GLM" if k else out
            item = json.loads((path / "models.json").read_bytes())["fits"][0]
            parameter = params[(percentage, k)]
            if scaled:
                c = item["curve"]
                assert item["kind"] == "Calibrated"
                assert int(parameter["n"]) == c["samples"]
                for key in ("intercept", "slope"):
                    assert abs(c[key] - float(parameter[key])) < 1e-6, (percentage, k, key, c, parameter)
            else:
                assert item["kind"] == "GLM"
            if k:
                metrics = json.loads((path / "metrics.json").read_bytes())
                for col in ("positive", "negative"):
                    assert metrics["class_weights"][col] == float(parameter[col])
            data = rows(path / ("predictions.csv" if k else "samples.csv"))
            assert len(data) == len({r["source_row"] for r in data}) == 2488
            for row in data:
                target = targets[int(row["source_row"]), k]
                value = float(row["prediction" if k else "full_GLM"])
                assert math.isfinite(value)
                if k:
                    assert (row["partition"] == "calibration") == (target["training"] == "TRUE")
                worst = max(worst, abs(value - float(target["scaled" if scaled else "raw"])))
                n += 1
        print(percentage, scaled, worst, flush=True)
        assert worst < 1e-6
assert n == 119424
print("SCALING VERIFIED", n)
