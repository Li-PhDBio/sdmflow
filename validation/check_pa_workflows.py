"""Cross-check PA membership, per-group masks and model-to-group assignments."""
from pathlib import Path
import csv
import json
import os
import subprocess
import sys
import time

if not __debug__:
    raise RuntimeError("Assertions required")
exe, base, reference, work = (Path(s).resolve(strict=True) for s in sys.argv[1:5])
job = work / ("pa-workflows-" + str(time.time_ns()))
job.mkdir()
print("Output", job, flush=True)
features = ["bio3", "bio4", "bio7", "bio11", "bio12"]
plans = {"one": [200], "equal": [200, 200, 200], "different": [120, 80, 120, 70]}


def read(file):
    with file.open(encoding="utf-8-sig", newline="") as stream:
        return list(csv.DictReader(stream))


def project(sizes, strategy, reps):
    return dict(observations=str(base / "presences.csv"), response="presence",
                layers=[str(base / "current" / (x+".tif")) for x in features],
                background_sizes=sizes, pa_repetitions=len(sizes), reference_sampling=True,
                seed=42, weights="uniform", cv=strategy, folds=3, cv_repetitions=reps,
                training_fraction=.7, importance_reps=0, ridge=0, models=[])


def run(config, name, command="--prepare"):
    path = job / f"{name}.json"
    out = job / name
    path.write_text(json.dumps(config, indent=2), encoding="utf8")
    task = subprocess.run([exe, command, path, out], cwd=job, timeout=900, capture_output=True,
                          env={**os.environ, "PATH": "", "JAVA_HOME": "", "R_HOME": ""})
    if task.returncode:
        raise RuntimeError((name, task.stderr.decode("utf8", "replace")[:250]))
    return out


def order(sizes):
    # The reference orders PA columns by first appearance of each requested size.
    return [j+1 for n in dict.fromkeys(sizes) for j, value in enumerate(sizes) if value == n]


misses = total = merged = 0
for kind, sizes in plans.items():
    source = read(reference / f"masks-{kind}.csv")
    for method, cv, reps, k in [("kfold", "biomod_kfold", 2, 3), ("random", "biomod_random", 2, 1),
                                ("block", "block", 1, 4), ("strat", "strat_x", 1, 3), ("env", "env:1", 1, 3)]:
        dest = run(project(sizes, cv, reps), f"{kind}-{method}")
        if reps*len(sizes)>1:
            joined = {int(x["pixel_id"]): x for x in read(dest/"calibration.csv")}
            universe = {int(x["cell"]): x for x in source}
            assert joined.keys() == universe.keys()
            assert (dest/"pa_table.csv").is_file()
            for pixel,row in joined.items():
                truth = universe[pixel]
                for r,g in enumerate(order(sizes),1):
                    member = truth[f"PA{r}"] == "TRUE"
                    assert row[f"_PA{g}_allRun"] == ("TRUE" if member else "NA")
                    for j in range(1,reps*k+1):
                        expected_flag = truth[f"{method}_PA{r}_RUN{j}"]
                        assert row[f"_PA{g}_RUN{j}"] == expected_flag, (pixel, method,g,j)
                        merged += 1
        for r, native_group in enumerate(order(sizes), 1):
            pa = "PA" + str(r)
            expected = {int(s["cell"]): s for s in source if s[pa] == "TRUE"}
            assert len(expected) == 661 + sizes[native_group-1]
            for rep in range(1, reps+1):
                folder = dest if reps*len(sizes) == 1 else dest/f"PA{native_group}_RUN{rep}"
                masks = read(folder / "calibration.csv")
                assert len(expected) == len(masks) and set(expected) == {int(row["pixel_id"]) for row in masks}
                delta = 0
                for row in masks:
                    reference_row = expected[int(row["pixel_id"])]
                    for j in range(1, k+1):
                        flag = reference_row[f"{method}_{pa}_RUN{(rep-1)*k+j}"]
                        assert flag in ("TRUE", "FALSE")
                        delta += int(flag != row[f"_PA{native_group}_RUN{j}"])
                        total += 1
                misses += delta
                if delta:
                    print("MASK DIFFERENCE", kind, method, native_group, rep, delta, flush=True)
print("MASKS",total,"joined",merged,"differences",misses,flush=True)

sizes = plans["different"]
assigned = project(sizes, "biomod_kfold", 1)
assigned.update(models=["GLM", "SRE"], models_pa={"GLM": [1, 3, 4], "SRE": [1, 2]}, em_by="algo")
out = run(assigned, "assigned", "--project")
mapping = order(sizes)
calibration = read(reference / "assigned-calibration.csv")
reference_rows = read(reference / "masks-different.csv")
lookup = {int(row["cell"]): j for j, row in enumerate(reference_rows)}
all_pred = read(reference / "assigned-predictions.csv")
by_key = {(r["PA"], r["run"], r["algo"], int(r["points"])-1): float(r["pred"])/1000
          for r in all_pred if r["pred"] != "NA"}
scores = read(reference / "assigned-scores.csv")
assert len(scores) == 30 and len({k[:3] for k in by_key}) == 15
bad_masks = bad_scores = bad_preds = predictions = fitted = 0
for r, i in enumerate(mapping, 1):
    # Prediction indices in the fitted object are relative to the corresponding PA.
    # Calibration columns retain the full union of occurrences and pseudo-absences.
    local_index = {point: idx for idx, point in enumerate(
        j for j, row in enumerate(reference_rows) if row[f"PA{r}"] == "TRUE")}
    folder = out / f"PA{i}_RUN1"
    stats = json.loads((folder / "metrics.json").read_bytes())
    catalog = json.loads((folder / "catalog.json").read_bytes())
    models = {key for key, groups in assigned["models_pa"].items() if i in groups}
    assert models == {entry["algo"] for entry in catalog["members"]}
    for algo in models:
        for j in range(1, 4):
            fitted += 1
            part = stats[algo]["folds"][j-1]
            for rec in read(folder / f"folds/RUN{j}/{algo}/predictions.csv"):
                point = lookup[int(rec["pixel_id"])]
                truth = calibration[point][f"_PA{r}_RUN{j}"]
                assert truth in ("TRUE", "FALSE")
                bad_masks += int((rec["partition"] == "calibration") != (truth == "TRUE"))
                pred = by_key[f"PA{r}", f"RUN{j}", algo, local_index[point]]
                bad_preds += int(abs(pred-float(rec["prediction"])) > (0 if algo=="SRE" else .000501))
                predictions += 1
            for metric in ("AUCroc", "TSS"):
                expected, = [v for v in scores if (v["PA"],v["run"],v["algo"],v["metric.eval"]) ==
                             (f"PA{r}", f"RUN{j}", algo, metric)]
                field = "auc" if metric == "AUCroc" else "tss"
                for subset in ("validation", "calibration"):
                    bad_scores += int(abs(part["selection"][field][subset]-float(expected[subset])) > 1e-9)
print("Assigned models", fitted, "predictions", predictions, "errors", bad_masks, bad_preds, bad_scores)
assert fitted == 15 and predictions == 11445 and total == 116604 and merged > 0
assert not (misses or bad_masks or bad_preds or bad_scores)
