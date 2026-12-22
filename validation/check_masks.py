"""Check per-cell level selection against the pinned biomod2 mask.in reference."""
import csv
import json
from pathlib import Path
import subprocess
import sys
import tempfile

if not __debug__:
    raise RuntimeError("Assertions required")
exe, base, work = (Path(p).resolve(strict=True) for p in sys.argv[1:])
job = Path(tempfile.mkdtemp(dir=work, prefix="mask-order-"))


def read(path):
    with path.open(encoding="utf-8-sig", newline="") as stream:
        return list(csv.DictReader(stream))


total = 0
for seed in [42, 314, 2718]:
    outcomes = []
    for order, masks in [("east", ["east", "north"]), ("north", ["north", "east"]), ("plain", [])]:
        name = f"{order}-{seed}"
        expected = sorted(int(r["pixel_id"]) for r in read(base / f"{name}.csv"))
        assert len(expected) == 2
        config = dict(observations=str(base / "presence.csv"), layers=[str(base / "thermal.tif")],
                      response="presence", categorical=["thermal"], reference_sampling=True,
                      priority_masks=[str(base / (m + ".tif")) for m in masks],
                      background=len(expected), seed=seed, folds=3, models=[])
        path = job / f"{name}.json"
        path.write_text(json.dumps(config), encoding="utf8")
        dest = job / name
        subprocess.run([exe, "--prepare", path, dest], cwd=job, check=True, timeout=60)
        result = read(dest / "background.csv")
        actual = sorted(int(r["pixel_id"]) for r in result if r["origin"] == "grid")
        assert actual == expected, (name, expected, actual)
        outcomes.append(actual)
        total += len(actual)
    assert outcomes[0] != outcomes[1]
print("MASK ORDER VERIFIED", total, "representatives in 9 runs")
