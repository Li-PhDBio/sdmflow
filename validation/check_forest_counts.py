"""Audit every retained RF vote and numeric prediction against reference folds."""
import csv
import json
import math
from pathlib import Path
import sys

if not __debug__:
    raise RuntimeError("Assertions required")
reference, results = [Path(v).resolve(strict=True) for v in sys.argv[1:3]]
kinds = sys.argv[3:] or ["count", "abundance", "relative", "ordinal", "multiclass"]


def rows(file):
    with file.open(encoding="utf-8-sig", newline="") as stream:
        return list(csv.DictReader(stream))


errors = 0
for kind in kinds:
    factor = kind in ("ordinal", "multiclass")
    inputs = rows(reference/kind/"stoc.csv")
    assert len(inputs) == (1911 if kind == "multiclass" else 2006)
    for seed in (42, 314, 2718):
        prefix = f"RF-default-{seed}"
        folder = results/f"{kind}-RF-profile-{seed}"
        stats = json.loads((folder/"metrics.json").read_bytes())["RF"]
        assert stats["effective_settings"]["tree"]["rf_reference"] is True
        truth = {(r["run"], int(r["points"])): float(r["pred"])
                 for r in rows(reference/kind/(prefix+"-pred.csv"))}
        assert len(truth) == 6*len(inputs)
        diff = ties = tie_diff = repairs = 0
        max_error = 0
        for fold in range(6):
            run = f"RUN{fold}" if fold else "allRun"
            sub = folder/"folds"/run/"RF" if fold else folder
            counts = (stats["folds"][fold-1] if fold else stats)["forest"]
            assert counts["trees"] == 500 and counts["seed"] == seed
            predictions = rows(sub/("predictions.csv" if fold else "samples.csv"))
            assert len(predictions) == len(inputs)
            if factor:
                native = rows(sub/"RF_votes.csv")
                expected = rows(reference/kind/f"{prefix}-STOC_allData_{run}_RF-votes.csv")
                assert len(native) == len(expected) == len(inputs)
            else:
                repairs += counts["boundary_repairs"]
            for i, row in enumerate(predictions):
                assert int(row["source_row"]) == i+2
                y = float(row["prediction" if fold else "full_RF"])
                target = truth[run, i+1]
                assert math.isfinite(y) and math.isfinite(target)
                if factor:
                    vote = native[i]
                    assert int(vote["source_row"]) == i+2
                    assert vote["partition"] == ("validation" if int(inputs[i]["fold"]) == fold else "calibration")
                    obs = [int(vote[f"votes_{j}"]) for j in range(3)]
                    ref = [int(expected[i][str(j+1)]) for j in range(3)]
                    assert sum(obs) == sum(ref) == 500
                    assert vote["tie"] == str(obs.count(max(obs)) > 1).lower()
                    assert y == obs.index(max(obs))
                    if obs != ref:
                        diff += 1
                    if ref.count(max(ref)) > 1:
                        ties += 1
                        tie_diff += int(y != target)
                    if ref[int(target)] != max(ref):
                        diff += 1
                else:
                    max_error = max(max_error, abs(target-y))
                    diff += int(abs(target-y) > 1e-10)
        print(kind, seed, len(truth), "different", diff, "max_numeric", max_error,
              "ties", ties, "other_tie_winner", tie_diff, "boundary_repairs", repairs, flush=True)
        errors += diff
assert not errors, errors
