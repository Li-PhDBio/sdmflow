"""Compare every fitted forest's training, holdout, and full-data votes."""
import csv
import json
from pathlib import Path
import sys

if not __debug__:
    raise RuntimeError("Assertions required")
source, standard, bigboss, default_runs, boss_runs = (Path(p).resolve(strict=True) for p in sys.argv[1:])


def read(path):
    with path.open(encoding="utf-8-sig", newline="") as stream:
        return list(csv.DictReader(stream))


obs = read(source / "observations.csv")
assert len(obs) == 2488
total = 0
for algo in ("RF", "RFd"):
    for seed in (42, 314, 2718):
        for strategy in ("default", "bigboss"):
            if strategy == "default":
                folder = default_runs / f"fit-{seed}"
                ref = standard / f"{algo}_{seed}-pred.csv"
            else:
                folder = boss_runs / f"{algo}-{seed}"
                ref = bigboss / algo / f"bigboss{seed}-pred.csv"
            truth = {(r["run"], int(r["points"])): float(r["pred"])/1000 for r in read(ref)}
            assert len(truth) == 6*len(obs)
            metrics = json.loads((folder / "metrics.json").read_bytes())[algo]
            assert metrics["effective_settings"]["tree"]["rf_reference"]
            diff = 0
            for fold in range(6):
                run = f"RUN{fold}" if fold else "allRun"
                root = folder / "folds" / run / algo if fold else folder
                votes = read(root / f"{algo}_votes.csv")
                predictions = read(root / ("predictions.csv" if fold else "samples.csv"))
                assert len(votes) == len(predictions) == len(obs)
                info = (metrics["folds"][fold-1] if fold else metrics)["forest"]
                assert info["seed"] == seed and info["balanced_bootstrap"] == (algo == "RFd")
                for i, (v, row) in enumerate(zip(votes, predictions)):
                    assert int(v["source_row"]) == int(row["source_row"]) == i+2
                    assert v["partition"] == ("validation" if int(obs[i]["fold"]) == fold else "calibration")
                    assert int(v["votes_0"]) + int(v["votes_1"]) == info["trees"] == 500
                    p = float(row["prediction" if fold else "full_"+algo])
                    assert p == int(v["votes_1"])/500 == float(v["raw_probability"])
                    diff += int(p != truth[run, i+1])
                    total += 1
            print(algo, seed, strategy, len(truth), "differences", diff, flush=True)
            assert diff == 0
print("BINARY FOREST VERIFIED", total)
assert total == 179136
