"""Binary cito checks on fixed folds. Use the existing binary neural screening thresholds."""
from pathlib import Path
import csv
import json
import math
import os
import statistics
import subprocess
import sys
import tempfile

if not __debug__:
    raise RuntimeError("Assertions required")
exe, inputs, reference, work = [Path(p).resolve(strict=True) for p in sys.argv[1:5]]
seeds = [int(x) for x in sys.argv[5:]] or [42, 314, 2718]
assert len(set(seeds)) == len(seeds)
job = Path(tempfile.mkdtemp(dir=work, prefix="binary-net-"))
print(job, flush=True)


def read(file):
    with file.open(encoding="utf-8-sig", newline="") as f:
        return list(csv.DictReader(f))


def auc(y, p):
    order = sorted(range(len(y)), key=p.__getitem__)
    weight = i = 0
    while i < len(y):
        j = i+1
        while j < len(y) and p[order[j]] == p[order[i]]:
            j += 1
        weight += sum(y[v] for v in order[i:j]) * (i+j+1) / 2
        i = j
    n = sum(y)
    return (weight-n*(n+1)/2)/(n*(len(y)-n))


obs = read(inputs/"observations.csv")
assert len(obs) == 2488
y = [int(r["presence"]) for r in obs]
scores = []
fold_checks = []
for recipe in ("cito_default", "cito_lower"):
    for seed in seeds:
        key = f"{recipe}-{seed}"
        config = dict(observations=str(inputs/"observations.csv"), response="binary",
                      layers=[str(inputs/"current"/(name+".tif")) for name in ("bio3","bio4","bio7","bio11","bio12")],
                      cv="user", weights="uniform", seed=seed, models=["DNN"], dnn_recipe=recipe,
                      importance_reps=0, workers=4)
        cfg = job/(key+".json")
        cfg.write_text(json.dumps(config), encoding="utf8")
        out = job/key
        subprocess.run([exe, "--project", cfg, out], cwd=job, timeout=600, check=True,
                       env={**os.environ, "PATH":"", "JAVA_HOME":"", "PYTHONPATH":"", "R_HOME":""})
        info = json.loads((out/"metrics.json").read_bytes())["DNN"]
        actual = read(out/"samples.csv")
        assert len(actual) == len(obs)
        expected = {}
        for row in read(reference/(key+".csv")):
            fold, i = int(row["fold"]), int(row["point"])-1
            assert 0 <= fold <= 5 and 0 <= i < len(obs)
            assert row["species"] == obs[i]["species"] and int(row["response"]) == y[i]
            assert (int(obs[i]["fold"]) == fold) == (row["held"] == "TRUE")
            assert int(actual[i]["fold"]) == int(obs[i]["fold"]) and int(actual[i]["source_row"]) == i+2
            part = info if fold == 0 else info["folds"][fold-1]
            assert part["effective_settings"]["parameters"]["dnn_layers"] == [50,50]
            assert part["dnn_training"]["seed"] == seed + fold == int(row["seed"])
            assert part["dnn_training"]["batch_size"] == int(row["batch"])
            assert part["dnn_training"]["learning_rate"] == float(row["lr"])
            assert (fold, i) not in expected
            expected[fold, i] = float(row["prediction"])
        assert len(expected) == len(y)*6
        for k in range(1,6):
            raw = read(out/f"folds/RUN{k}/DNN/predictions.csv")
            assert len(raw) == len(y)
            assert all(int(r["source_row"]) == i+2 for i,r in enumerate(raw))
            fold_checks.append(max(abs(float(r["prediction"])-expected[k,i]) for i,r in enumerate(raw)))
        for mode in ("oof","full"):
            r = [expected[int(row["fold"]) if mode=="oof" else 0, i] for i,row in enumerate(obs)]
            a = [float(row[mode+"_DNN"]) for row in actual]
            assert len(r)==len(a) and all(math.isfinite(v) and 0 <= v <= 1 for v in r+a)
            correlation=statistics.correlation(r,a)
            delta=abs(auc(y,r)-auc(y,a))
            largest=max(abs(v-w) for v,w in zip(r,a))
            scores.append((obs[0]["species"],recipe,seed,mode,correlation,auc(y,r),auc(y,a),delta,largest,
                           correlation>=.90 and delta<=.03))
            print(*scores[-1],flush=True)
with (job/"results.csv").open("w", encoding="utf8", newline="") as f:
    writer=csv.writer(f)
    writer.writerow(["species","recipe","seed","subset","correlation","reference_auc","native_auc",
                     "auc_difference","max_difference","passed"])
    writer.writerows(scores)
print("Cases", len(scores), "failed", sum(not x[-1] for x in scores), "max over retained folds", max(fold_checks))
assert len(scores) == 4*len(seeds) and all(x[-1] for x in scores)
