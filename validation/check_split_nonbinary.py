"""Compare random and K-fold training masks row by row using the full reference interface."""
import csv
import json
from pathlib import Path
import subprocess
import sys
import tempfile

if not __debug__:
    raise RuntimeError("Assertions required")
exe, source, reference, work = (Path(p).resolve(strict=True) for p in sys.argv[1:])
job = Path(tempfile.mkdtemp(dir=work, prefix="split-stoc-"))
print(job, flush=True)


def rows(path):
    with path.open(encoding="utf-8-sig", newline="") as stream:
        return list(csv.DictReader(stream))


bad = count = runs = 0
for kind in ("count", "abundance", "relative", "ordinal", "multiclass"):
    inputs = source / kind / "stoc.csv"
    data = rows(inputs)
    for method in ("random", "kfold", "categories"):
        for seed in (42, 314, 2718):
            name = f"{kind}-{method}-{seed}"
            out = job / name
            expected = rows(reference / (name + ".csv"))
            width = 5 if method == "kfold" else 1
            assert len(expected) == len(data) > 1000
            params = dict(models=[], observations=str(inputs), response=kind, cv="biomod_" + method,
                          cv_repetitions=3, training_fraction=.73, seed=seed, folds=5, weights="uniform",
                          ensemble="EMmode" if kind in ("ordinal", "multiclass") else "EMmean",
                          table_columns=["temp", "precip", "cover_agri", "cover_water", "cover_wet", "sdiv_hab"])
            if method == "categories":
                params.update(observations=str(reference / f"{kind}-categories.csv"), cv="biomod_random",
                              categorical=["wet", "thermal"])
                params["table_columns"].extend(["thermal", "wet"])
            path = out.with_suffix(".json")
            path.write_text(json.dumps(params), encoding="utf8")
            subprocess.run([exe, "--prepare", path, out], cwd=job, check=True, timeout=120)
            assert json.loads((out / "preparation.json").read_bytes())["validation_ready"]
            diff = 0
            for rep in range(3):
                folder = out / f"PA1_RUN{rep+1}"
                actual = rows(folder / "calibration.csv")
                sample = rows(folder / "samples.csv")
                assert len(actual) == len(expected) == len(sample)
                for i, (row, truth) in enumerate(zip(actual, expected)):
                    assert int(sample[i]["source_row"]) == i + 2
                    for j in range(1, width+1):
                        flag = row[f"_allData_RUN{j}"]
                        target = truth[f"_allData_RUN{rep*width+j}"]
                        assert flag in ("TRUE", "FALSE") and target in ("1", "0")
                        diff += int((flag == "TRUE") != (target == "1"))
                        count += 1
                runs += 1
            bad += diff
            print(name, diff, flush=True)
print("SPLITS", runs, count, bad, "mismatches")
assert runs == 135 and bad == 0
