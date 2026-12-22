"""Compare native sample identifiers with the pinned R run across repeated splits."""
import csv
import json
import os
from pathlib import Path
import subprocess
import sys
import time

if not __debug__:
    raise RuntimeError("Validation requires assertions")
exe, base, reference, work = (Path(arg).resolve(strict=True) for arg in sys.argv[1:])
root = work / ("sampling-" + str(time.time_ns()))
root.mkdir()


def rows(path):
    with path.open(encoding="utf-8-sig", newline="") as stream:
        return list(csv.DictReader(stream))


checked = 0
errors = []
for seed in [42, 314, 2718]:
    expected = rows(reference / f"fold-{seed}.csv")
    assert len(expected) == 2488 * 3
    for method in ["kfold", "random", "sample"]:
        config = dict(
            observations=str(base / "observations.csv"),
            layers=[str(base / "current" / f"{n}.tif")
                    for n in ["bio3", "bio4", "bio7", "bio11", "bio12"]],
            models=["GLM"], response="binary", weights="uniform", ridge=0,
            seed=seed, folds=5, cv_repetitions=3, training_fraction=0.7,
            cv=f"biomod_{method}", importance_reps=0,
        )
        out = root / f"{method}-{seed}"
        settings = out.with_suffix(".json")
        settings.write_text(json.dumps(config, indent=2), encoding="utf8")
        subprocess.run([str(exe), "--project", str(settings), str(out)],
                       env={**os.environ, "PATH": "", "R_HOME": "", "JAVA_HOME": ""},
                       check=True, cwd=root, timeout=300)
        for run in range(1, 4):
            sample = rows(out / f"PA1_RUN{run}" / "samples.csv")
            truth = {r["source_row"]: r[method] for r in expected if int(r["run"]) == run}
            assert len(sample) == len(truth) == len({r["source_row"] for r in sample}) == 2488
            differences = sum(r["fold"] != truth[r["source_row"]] for r in sample)
            print(seed, method, run, "different", differences, flush=True)
            if differences:
                errors.append((seed, method, run, differences))
            checked += len(sample)
assert checked == 67176
if errors:
    raise ValueError(errors)
print("VERIFIED", checked, "sample assignments")
