"""Compare per-model Bigboss mappings with fixed folds and visible failure criteria."""
import csv
import json
import hashlib
import math
import os
from pathlib import Path
import statistics
import subprocess
import sys
import tempfile
import time

if not __debug__:
    raise RuntimeError("Assertions required")
exe, base, ref, work = (Path(v).resolve(strict=True) for v in sys.argv[1:5])
algos = sys.argv[5:] or ["GLM", "CTA", "GBM", "SRE", "MARS", "XGBOOST", "RF", "RFd"]
job = Path(tempfile.mkdtemp(dir=work, prefix="bigboss-"))
print(job, flush=True)

def rows(f):
    with f.open("r",encoding="utf-8-sig",newline="") as stream:
        return list(csv.DictReader(stream))

def auc(obs,p):
    order=sorted(range(len(obs)),key=p.__getitem__)
    n=sum(obs)
    score=0
    i=0
    while i<len(obs):
        j=i+1
        while j<len(obs) and p[order[i]]==p[order[j]]:
            j+=1
        score+=sum(obs[k] for k in order[i:j])*(i+j+1)/2
        i=j
    return (score-n*(n+1)/2)/(n*(len(obs)-n))


obs = rows(base / "observations.csv")
labels = [int(r["presence"]) for r in obs]
assert len(labels) == 2488
checks = []
for algo in algos:
    for seed in ([42, 314, 2718] if algo in ("GBM", "RF", "RFd", "XGBOOST") else [42]):
        truth = {}
        for row in rows(ref / algo / f"bigboss{seed}-pred.csv"):
            k = (row["run"], int(row["points"]))
            assert k not in truth and row["algo"] == algo
            truth[k] = float(row["pred"])/1000
        assert len(truth) == len(obs)*6
        cfg = dict(observations=str(base / "observations.csv"), response="binary",
                   layers=[str(base / "current" / (v+".tif")) for v in ["bio3","bio4","bio7","bio11","bio12"]],
                   bigboss_options=True, weights="uniform", models=[algo], cv="user", seed=seed, importance_reps=0)
        out = job / f"{algo}-{seed}"
        path = out.with_suffix(".json")
        path.write_text(json.dumps(cfg), encoding="utf8")
        start = time.perf_counter()
        subprocess.run([exe, "--project", path, out], check=True, cwd=job, timeout=1800,
                       env={**os.environ, "PATH":"", "JAVA_HOME":"", "R_HOME":"", "PYTHONPATH":""})
        sample = rows(out / "samples.csv")
        assert len(sample) == len(obs)
        assert all(int(t["source_row"]) == i+2 and t["fold"] == obs[i]["fold"] for i,t in enumerate(sample))
        stats = json.loads((out / "metrics.json").read_bytes())[algo]
        assert stats["effective_settings"]["strategy"] == "bigboss"
        if algo == "GBM":
            iterations = [r["gbm_selection"] for r in [*stats["folds"], stats]]
            assert len(iterations) == 6 and all(r["inner_folds"] == 3 and 1 <= r["selected_trees"] <= 2500
                    and math.isfinite(r["validation_loss"]) for r in iterations)
            print("GBM", seed, "trees", [r["selected_trees"] for r in iterations], flush=True)
        if seed == 42:
            replay = job / f"reload-{algo}"
            subprocess.run([exe, "--forecast", out, replay, *reversed(cfg["layers"])], cwd=job, check=True, timeout=90)
            def digest(file):
                return hashlib.sha256(file.read_bytes()).digest()
            for layer in (algo, "probability", "binary", "filtered"):
                assert digest(out / "current" / (layer + ".tif")) == digest(replay / "current" / (layer + ".tif"))
        for subset in ["oof", "full"]:
            expected = [truth[("RUN"+r["fold"] if subset=="oof" else "allRun", i+1)] for i,r in enumerate(obs)]
            native = [float(r[subset+"_"+algo]) for r in sample]
            assert all(0 <= v <= 1 for v in expected+native)
            delta = abs(auc(labels, expected)-auc(labels, native))
            corr = statistics.correlation(expected, native)
            error = max(abs(x-y) for x,y in zip(expected,native))
            passed = (error == 0 if algo in ("RF","RFd","SRE") else
                      error <= .000501 if algo in ("GLM","CTA","XGBOOST") else corr >= .90 and delta <= .03)
            print(algo, seed, subset, corr, delta, error, passed, round(time.perf_counter()-start,2), flush=True)
            checks.append([algo,seed,subset,corr,delta,error,passed])
with (job / "results.csv").open("w", encoding="utf8", newline="") as f:
    writer = csv.writer(f)
    writer.writerow(["algo","seed","subset","correlation","auc_difference","max_absolute_error","passed"])
    writer.writerows(checks)
print("Cases", len(checks), "failed", sum(not r[-1] for r in checks))
assert checks and all(r[-1] for r in checks)
