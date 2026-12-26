"""Audit the native plot data against biomod2 and merge independent batch statistics."""
import csv
import json
import math
import statistics
import subprocess
import sys
import tempfile
from pathlib import Path

if not __debug__:
    raise RuntimeError("Assertions required")
exe, source, reference, work = (Path(x).resolve(strict=True) for x in sys.argv[1:])
root = Path(tempfile.mkdtemp(dir=work, prefix="grouped-"))
print(root, flush=True)


def read(path):
    with path.open(encoding="utf-8-sig", newline="") as f:
        return list(csv.DictReader(f))


def run(name, config):
    folder = root / name
    inp = folder.with_suffix(".json")
    inp.write_text(json.dumps(config), encoding="utf8")
    subprocess.run([exe, "--project", inp, folder], check=True, cwd=root, timeout=240)
    return folder


cfg = dict(observations=str(source/"observations.csv"),
           layers=[str(source/"current"/(v+".tif")) for v in ("bio3", "bio4", "bio7", "bio11", "bio12")],
           response="binary", weights="uniform", cv="user", ridge=0, seed=42,
           models=["GLM", "SRE"], importance_reps=5, workers=4)
result = run("single", cfg)
ideal = {r["metric"]: float(r["target"]) for r in read(reference/"targets.csv")}
guide = read(result/"metric_guide.csv")
assert len(ideal) == 16 and ideal == {r["metric"]: float(r["target"]) for r in guide}
print("Reference targets", len(ideal), flush=True)
actual = read(result/"evaluation_summary.csv")
summary = {(r["group_by"], r["group"], r["partition"], r["metric"]): r
           for r in actual if r["scope"] == "all" and r["scale"] == "selection"}
assert len(summary) == sum(r["scope"] == "all" and r["scale"] == "selection" for r in actual)
n = 0
for partition in ["calibration", "validation"]:
    for group in ["algo", "PA", "run", "full.name"]:
        for r in read(reference/f"{partition}-{group}.csv"):
            for i, metric in enumerate(("AUCroc", "TSS"), 1):
                key = group, r["name"], partition, metric
                for field in ["mean", "sd"]:
                    expected = r[field + str(i)]
                    native = summary.get(key, {}).get(field, "")
                    if expected == "":
                        assert native == "", (key, field, native)
                    else:
                        assert abs(float(native) - float(expected)) < 1e-10, (key, native, expected)
                        n += 1
print("Matched reference means and sample standard deviations", n, flush=True)
importance = read(result/"permutation.csv")
ref = read(reference/"importance.csv")
values = {(r["full_name"], r["variable"], int(r["replicate"])): float(r["importance"]) for r in importance}
assert len(ref) == len(values) == len(importance) == 300
errors = [abs(values[r["full_name"], r["expl.var"], int(r["rand"])] - float(r["var.imp"])) for r in ref]
print("Compared", len(errors), "permutations, maximum error", max(errors), flush=True)
assert max(errors) <= 1.00001e-6
batch = run("batch", dict(cfg, cv="biomod_kfold", folds=3, cv_repetitions=2, importance_reps=2))
all_rows = read(batch/"evaluation_summary.csv")
assert len(read(batch/"permutation.csv")) == 2*2*4*5*2
for folder in [result, batch]:
    html = (folder/"statistics.html").read_text(encoding="utf8")
    assert "statistics.html" in (folder/"report.html").read_text(encoding="utf8")
    assert "<svg" in html and "AUCroc" in html and "TSS" in html and "置换" in html
    assert "NaN" not in html and "undefined" not in html
    assert "evaluation_summary.csv" in html and "metric_guide.csv" in html
    assert set(["statistics.html", "evaluation_summary.csv", "importance_summary.csv",
                "metric_guide.csv", "permutation.csv"]) <= set(json.loads((folder/"artifacts.json").read_bytes()))
for algo in cfg["models"]:
    raw = []
    perm = []
    for rep in (1, 2):
        directory = batch/f"PA1_RUN{rep}"
        raw += [float(r["raw"]) for r in read(directory/"evaluations.csv")
                if r["model"] == algo and r["partition"] == "validation" and r["metric"] == "AUCroc"]
        perm += [float(r["importance"]) for r in read(directory/"permutation.csv")
                 if r["model"] == algo and r["variable"] == "bio3" and r["run"] != "allRun"]
    row, = [r for r in all_rows if r["scope"] == "folds" and r["scale"] == "raw" and r["group_by"] == "algo"
            and r["group"] == algo and r["partition"] == "validation" and r["metric"] == "AUCroc"]
    assert len(raw) == int(row["count"]) == 6
    assert abs(statistics.mean(raw)-float(row["mean"])) < 1e-12 and abs(statistics.stdev(raw)-float(row["sd"])) < 1e-12
    item, = [r for r in read(batch/"importance_summary.csv") if r["scope"] == "folds" and r["group_by"] == "algo"
             and r["group"] == algo and r["variable"] == "bio3"]
    assert len(perm) == int(item["count"]) == 12
    assert abs(statistics.mean(perm)-float(item["mean"])) < 1e-12
print("GROUPED STATISTICS VERIFIED")