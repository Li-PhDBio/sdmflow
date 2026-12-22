"""Validate every binary training-mask entry, including tied spatial boundaries."""
import csv
import json
from pathlib import Path
import subprocess
import sys
import time

if not __debug__:
    raise RuntimeError("Assertions required")
exe, source, work = (Path(p).resolve(strict=True) for p in sys.argv[1:])
job = work / ("space-" + str(time.time_ns()))
job.mkdir()
print(job, flush=True)


def read(path):
    with path.open(encoding="utf-8-sig", newline="") as stream:
        return list(csv.DictReader(stream))


total = bad = runs = ineligible = 0
for ordering in ("source", "reversed"):
    masks = read(source / f"masks-{ordering}.csv")
    inputs = source / f"inputs-{ordering}.csv"
    raw = read(inputs)
    assert len(raw) == len(masks) == 2488
    groups = dict.fromkeys(k.rsplit("_", 1)[0] for k in masks[0])
    assert len(groups) == 29
    for key in groups:
        if key == "block":
            k, strategy, balance = 4, "block", "presences"
        else:
            method, field, value, count = key.split("_")
            k = int(count)
            strategy = f"strat_{field}" if method == "strat" else f"env:{field}"
            balance = "absence" if value == "absences" else "presences"
        out = job / (ordering + "-" + key)
        params = dict(models=[], observations=str(inputs), response="binary", cv=strategy,
                      folds=k, balance=balance, table_columns=["bio3", "bio4", "bio7", "bio11", "bio12"])
        config = out.with_suffix(".json")
        config.write_text(json.dumps(params, indent=2), encoding="utf8")
        result = subprocess.run([exe, "--prepare", config, out], cwd=job, capture_output=True, timeout=90)
        if result.returncode:
            raise RuntimeError((key, result.returncode, result.stderr.decode("utf8", "replace")[:240]))
        assert not (out / "models.json").exists() and not (out / "metrics.json").exists()
        summary = json.loads((out / "preparation.json").read_bytes())
        assert summary["status"] == "prepared"
        samples = read(out / "samples.csv")
        splits = read(out / "calibration.csv")
        assert len(samples) == len(splits) == len(raw)
        differences = 0
        valid = True
        for j in range(1, k+1):
            held = [int(row[f"{key}_{j}"]) for row in masks]
            observed = [{int(row["response"]) for row, flag in zip(raw, held) if flag == state} for state in (0, 1)]
            valid &= all(s == {0, 1} for s in observed)
            for i, row in enumerate(splits):
                assert int(samples[i]["source_row"]) == i+2
                assert row[f"_allData_RUN{j}"] in ("TRUE", "FALSE")
                differences += int((row[f"_allData_RUN{j}"] == "FALSE") != bool(held[i]))
            total += len(held)
        if not valid:
            ineligible += 1
        if valid != summary["validation_ready"]:
            print("eligibility differs", ordering, key, valid, flush=True)
            bad += 1
        bad += differences
        runs += 1
        print(ordering, key, "different", differences, "ready", valid, flush=True)
print("Checked", runs, "designs", total, "mask entries", ineligible, "ineligible designs", bad, "differences")
assert runs == 58 and total == 2488 * 232 and bad == 0
