"""Compare nonbinary training masks against biomod2's explicit subset methods."""
import csv
import json
from pathlib import Path
import subprocess
import sys
import tempfile

if not __debug__:
    raise RuntimeError("Assertions required")
exe, source, reference, work = (Path(p).resolve(strict=True) for p in sys.argv[1:])
job = Path(tempfile.mkdtemp(dir=work, prefix="spatial-stoc-"))
print(job, flush=True)


def read(path):
    with path.open(encoding="utf-8-sig", newline="") as stream:
        return list(csv.DictReader(stream))


bad = runs = entries = unfit = 0
for kind in ("count", "abundance", "relative", "ordinal", "multiclass"):
    masks = read(reference / f"masks-{kind}.csv")
    inputs = source / kind / "stoc.csv"
    raw = read(inputs)
    assert len(masks) == len(raw) > 1000
    groups = dict.fromkeys(k.rsplit("_", 1)[0] for k in masks[0])
    assert len(groups) == 49
    categorical = kind in ("ordinal", "multiclass")
    for key in groups:
        if key == "block":
            k, strategy, balance = 4, "block", "presences"
        else:
            method, field, value, count = key.split("_")
            k = int(count)
            strategy = f"strat_{field}" if method == "strat" else f"env:{field}"
            balance = "absence" if value == "absences" else value
        out = job / (kind + "-" + key)
        params = dict(models=[], observations=str(inputs), response=kind, cv=strategy,
                      folds=k, balance=balance, weights="uniform",
                      ensemble="EMmode" if categorical else "EMmean",
                      table_columns=["temp", "precip", "cover_agri", "cover_water", "cover_wet", "sdiv_hab"])
        config = out.with_suffix(".json")
        config.write_text(json.dumps(params), encoding="utf8")
        result = subprocess.run([exe, "--prepare", config, out], cwd=job, capture_output=True, timeout=90)
        if result.returncode:
            raise RuntimeError((kind, key, result.returncode, result.stderr.decode("utf8", "replace")[:240]))
        summary = json.loads((out / "preparation.json").read_bytes())
        assert summary["status"] == "prepared"
        samples = read(out / "samples.csv")
        splits = read(out / "calibration.csv")
        assert len(samples) == len(splits) == len(raw)
        valid = True
        diff = 0
        for j in range(1, k + 1):
            held = [int(row[f"{key}_{j}"]) for row in masks]
            for state in (0, 1):
                labels = {r["response"] for r, flag in zip(raw, held) if flag == state}
                valid &= len(labels) == 3 if categorical else bool(labels)
            for i, row in enumerate(splits):
                assert int(samples[i]["source_row"]) == i+2
                assert row[f"_allData_RUN{j}"] in ("TRUE", "FALSE")
                diff += int((row[f"_allData_RUN{j}"] == "FALSE") != bool(held[i]))
            entries += len(held)
        unfit += int(not valid)
        if valid != summary["validation_ready"]:
            print("eligibility mismatch", kind, key, valid)
            bad += 1
        runs += 1
        if diff:
            print(kind, key, diff, flush=True)
            bad += diff
    print("Completed", kind, runs, entries, bad, flush=True)
print("SPATIAL", runs, entries, unfit, "ineligible", bad, "mismatches")
assert runs == 245 and bad == 0
