"""Compare categorical representatives and supplied PA masks on actual site records."""
import csv
import json
from pathlib import Path
import subprocess
import sys
import time

if not __debug__:
    raise RuntimeError("Assertions required")
exe, base, work = (Path(p).resolve(strict=True) for p in sys.argv[1:])
job = work / ("levels-" + str(time.time_ns()))
job.mkdir()


def read(path):
    with path.open(encoding="utf-8-sig", newline="") as stream:
        return list(csv.DictReader(stream))


def run(config, name):
    output = job / name
    path = output.with_suffix(".json")
    path.write_text(json.dumps(config), encoding="utf8")
    subprocess.run([exe, "--prepare", path, output], check=True, cwd=job, timeout=60)
    assert not (output / "models.json").exists()
    return output


config = dict(response="presence", observations=str(base/"factors.csv"),
              table_columns=["bio3", "bio4", "thermal", "moisture"],
              categorical=["thermal", "moisture"], background=2, reference_sampling=True,
              models=[], folds=3)
total = 0
for seed in [42, 314, 2718]:
    for order in ["plain", "preferred"]:
        priority = ["first", "second"] if order == "preferred" else []
        name = f"{order}-{seed}"
        root = run(dict(config, seed=seed, factor_priority=priority), name)
        raw = read(root / "background.csv")
        sampled = [r for r in raw if r["response"] == "0"]
        assert len(sampled) == 2
        assert {r["source_row"] for r in sampled} == {r["source_row"] for r in read(base/f"{name}.csv")}
        assert all(r["training_only_for_level"] == "true" for r in sampled)
        # The two rows must not become holdouts. The design now has no validation negatives.
        assert not json.loads((root / "preparation.json").read_bytes())["validation_ready"]
        total += len(sampled)
path = run(dict(config, observations=str(base/"user.csv"), reference_sampling=False,
                categorical=[], table_columns=["bio3", "bio4"], pseudo_absence="user", pa_repetitions=2),
           "manual")
original = read(base/"user.csv")
used = 0
for i in [1, 2]:
    selected = {str(j) for j, r in enumerate(original, 2) if r[f"PA{i}"] == "TRUE"}
    records = read(path / f"PA{i}_RUN1" / "samples.csv")
    assert {r["source_row"] for r in records} == selected and len(selected) == len(records)
    used += len(selected)
print("Verified", total, "rare-level assignments and", used, "source rows across both PA columns")
