"""Paired family validation using real STOC-derived response variables."""
import argparse
import csv
import json
import math
import os
from pathlib import Path
import statistics
import subprocess
import time

FAMILIES = {
    "count": "GLM CTA GAM MARS GBM XGBOOST RF DNN",
    "abundance": "GLM CTA GAM MARS GBM XGBOOST RF DNN",
    "relative": "GLM CTA GAM MARS GBM XGBOOST RF DNN",
    "multiclass": "CTA FDA MARS XGBOOST RF DNN",
    "ordinal": "CTA GLM GAM FDA MARS XGBOOST RF DNN",
}
KEYS = ["temp", "precip", "cover_agri", "cover_water", "cover_wet", "sdiv_hab"]
SEEDS = (42, 314, 2718)
STOCHASTIC = {"GBM", "XGBOOST", "RF", "DNN"}


def rows(path):
    with path.open(encoding="utf-8-sig", newline="") as stream:
        return list(csv.DictReader(stream))


def classification_scores(obs, pred):
    correct = [sum(y == p == j for y, p in zip(obs, pred, strict=True)) for j in range(3)]
    # This comparison reports per-class F1 averaged over classes with a nonzero denominator.
    f1 = statistics.mean(2 * correct[j] / (obs.count(j) + pred.count(j))
                         for j in range(3) if obs.count(j) + pred.count(j))
    return sum(correct) / len(obs), f1


def compare(y, target, predicted, factor, algo):
    assert len(y) == len(target) == len(predicted) > 0
    assert all(math.isfinite(v) for v in target + predicted)
    delta = max(abs(x - p) for x, p in zip(target, predicted))
    if factor:
        assert all(v in (0, 1, 2) for v in y + target + predicted)
        agreement = sum(x == p for x, p in zip(target, predicted)) / len(target)
        a, f = classification_scores(y, target)
        b, g = classification_scores(y, predicted)
        passed = (agreement >= .90 and abs(a - b) <= .05 and abs(f - g) <= .05)
        if algo in {"CTA", "GLM"}:
            passed = delta == 0
        return [delta, agreement, a, b, abs(a - b), abs(f - g), passed]
    corr = (statistics.correlation(target, predicted) if
            statistics.pstdev(target) and statistics.pstdev(predicted) else None)
    def rmse(p):
        return math.sqrt(statistics.mean((x - t)**2 for x, t in zip(p, y)))
    a, b = rmse(target), rmse(predicted)
    diff = abs(a - b) / max(a, 1e-12)
    passed = delta <= 1e-6 if algo in {"GLM", "CTA"} else corr is not None and corr >= .9 and diff <= .1
    return [delta, corr, a, b, diff, None, passed]


def check(exe, base, job, kind, algo, mode, seed, raw, cito=None):
    categorical = kind in ("multiclass", "ordinal")
    option = "linear" if algo == "GLM" and mode == "linear" else "default"
    paired = mode != "default"
    filename = base / kind / f"{algo}-{option}-{seed}-pred.csv"
    if mode == "profile" and (algo == "DNN" or (algo == "XGBOOST" and categorical)):
        filename = base.parent / "controlled" / kind / f"{algo}-paired-{seed}-pred.csv"
    if mode == "cito":
        filename = cito / kind / f"seed{seed}.csv"
    if not filename.is_file():
        raise ValueError("reference unavailable")
    truth = {}
    for r in rows(filename):
        if mode == "cito":
            fold = int(r["fold"])
            key = ("allRun" if fold == 0 else f"RUN{fold}", int(r["points"]))
            assert 0 <= fold <= 5 and 1 <= key[1] <= len(raw)
        else:
            key = r["run"], int(r["points"])
            assert r["algo"] == algo
        assert key not in truth
        truth[key] = float(r["pred"])
    assert len(truth) == 6 * len(raw)
    settings = dict(observations=str(base / kind / "stoc.csv"), response=kind,
                    cv="user", weights="uniform", table_columns=KEYS, models=[algo],
                    seed=seed, importance_reps=0, ensemble="EMmode" if categorical else "EMmean")
    if mode == "cito":
        settings["dnn_recipe"] = "cito_lower"
    elif mode == "profile":
        settings["reference_options"] = True
    elif paired:
        if kind == "ordinal" and algo in {"GLM", "GAM"}:
            settings["parameters"] = {"ordinal_method": "link"}
        if algo == "GLM":
            settings.update(ridge=0, formula="simple" if mode == "linear" else "quadratic")
        if algo == "RF":
            settings["tree"] = dict(trees=500, depth=20, min_leaf=1, mtry=1)
        if algo == "XGBOOST":
            settings["tree"] = dict(trees=4, depth=6, min_leaf=1, subsample=1., shrinkage=.3)
    out = job / f"{kind}-{algo}-{mode}-{seed}"
    config = out.with_suffix(".json")
    config.write_text(json.dumps(settings, indent=2), encoding="utf8")
    with out.with_suffix(".log").open("wb") as stream:
        subprocess.run([str(exe), "--project", str(config), str(out)], cwd=job, check=True,
                       env={**os.environ, "PATH": "", "JAVA_HOME": "", "R_HOME": "", "PYTHONPATH": ""},
                       timeout=1200, stdout=stream, stderr=subprocess.STDOUT)
    if mode == "cito":
        metrics = json.loads((out / "metrics.json").read_bytes())["DNN"]
        assert len(metrics["folds"]) == 5
        for k, part in enumerate([metrics, *metrics["folds"]]):
            fit = part["dnn_training"]
            assert fit["batch_size"] == round(sum(int(r["fold"]) != k for r in raw)*.1)
            assert fit["activation"] == "selu" and fit["optimizer"] == "sgd"
            assert fit["epochs"] == 100 and fit["learning_rate"] == .001 and fit["seed"] == seed+k
            assert part["effective_settings"]["parameters"]["dnn_layers"] == [50,50]
    data = rows(out / "samples.csv")
    y = [float(r["response"]) for r in raw]
    for i, (src, dst) in enumerate(zip(raw, data, strict=True)):
        assert int(dst["source_row"]) == i + 2 and src["fold"] == dst["fold"]
        assert abs(float(dst["response"]) - y[i]) <= 1e-12
        assert all(abs(float(src[k]) - float(dst["var_" + k])) <= 1e-10 for k in KEYS)
    if (mode == "profile" or mode == "linear") and algo in ("GLM", "CTA"):
        scores = json.loads((out / "metrics.json").read_bytes())[algo]
        fields = ["Accuracy", "Recall", "Precision", "F1"] if categorical else [
            "MSE", "MAE", "RMSE", "Rsquared", "Rsquared_aj", "Max_error"]
        examined = set()
        for score in rows(base / kind / f"{algo}-{option}-{seed}-scores.csv"):
            metric = score["metric.eval"]
            assert metric in fields
            run = score["run"]
            fold = 0 if run == "allRun" else int(run[3:])
            part = scores["folds"][fold - 1] if fold else scores
            if fold:
                assert part["fold"] == fold
            for dataset in ("calibration", "validation") if fold else ("calibration",):
                token = (fold, metric, dataset)
                assert token not in examined
                examined.add(token)
                rust = part[dataset]["raw"][metric]
                r = score[dataset]
                if r in ("NA", "NaN"):
                    assert rust is None, (token, r, rust)
                else:
                    assert rust is not None and abs(float(r) - rust) <= .0005001, (token, r, rust)
        assert len(examined) == len(fields) * 11
        print("METRICS", kind, algo, mode, len(examined), flush=True)
    for split in ("validation", "calibration"):
        held = split == "validation"
        target = [truth[("RUN" + r["fold"] if held else "allRun", i + 1)] for i, r in enumerate(raw)]
        pred = [float(row[("oof_" if held else "full_") + algo]) for row in data]
        yield [kind, algo, mode, seed, split, *compare(y, target, pred, categorical, algo)]


def main():
    if not __debug__:
        raise RuntimeError("Run without -O")
    parser = argparse.ArgumentParser()
    for item in ("exe", "source", "work"):
        parser.add_argument(item, type=lambda v: Path(v).resolve(strict=True))
    parser.add_argument("--families", nargs="+", choices=FAMILIES, default=list(FAMILIES))
    parser.add_argument("--models", nargs="+")
    parser.add_argument("--modes", nargs="+", choices=["default", "matched", "linear","profile"],
                        default=["default", "matched", "linear"])
    parser.add_argument("--seeds", nargs="+", type=int, default=list(SEEDS))
    parser.add_argument("--cito", type=lambda v: Path(v).resolve(strict=True),
                        help="Run the complete 14-check cito_lower matrix against dnn_fold_reference.R")
    args = parser.parse_args()
    if args.cito:
        args.families, args.models, args.modes = list(FAMILIES), ["DNN"], ["cito"]
    job = args.work / ("family-" + str(time.time_ns()))
    job.mkdir()
    print("Output", job, flush=True)
    failures = []
    totals = 0
    with (job / "scores.csv").open("w", encoding="utf-8", newline="") as stream:
        writer = csv.writer(stream)
        writer.writerow(["family", "model", "mode", "seed", "subset", "max_difference",
                         "correlation_or_agreement", "reference_rmse_or_accuracy", "native_rmse_or_accuracy",
                         "relative_rmse_or_accuracy_difference", "macro_f1_difference", "passed"])
        for kind in args.families:
            raw = rows(args.source / kind / "stoc.csv")
            assert len(raw) == len({r["source_id"] for r in raw})
            assert len(raw) == 2006 or kind == "multiclass" and 0 < len(raw) < 2006
            sites = {}
            for row in raw:
                assert sites.setdefault(row["site"], row["fold"]) == row["fold"]
            assert set(sites.values()) == set("12345")
            for algo in FAMILIES[kind].split():
                if args.models and algo not in args.models:
                    continue
                for mode in args.modes:
                    if mode == "linear" and algo != "GLM":
                        continue
                    if mode == "matched" and algo not in {"RF", "XGBOOST", "GLM"} and not (kind=="ordinal" and algo=="GAM"):
                        continue
                    seeds = args.seeds if algo in STOCHASTIC else [42]
                    if mode == "cito":
                        seeds = SEEDS if kind == "abundance" else [42]
                    for seed in seeds:
                        case = (kind, algo, mode, seed)
                        try:
                            for result in check(args.exe, args.source, job, *case, raw, args.cito):
                                print(*result, flush=True)
                                writer.writerow(result)
                                totals += 1
                                if not result[-1]:
                                    failures.append(result[:5])
                            stream.flush()
                        except Exception as exc:
                            print("ERROR", *case, repr(exc), flush=True)
                            failures.append([*case, repr(exc)])
    print("Cases", totals, "not verified", len(failures))
    (job / "failures.json").write_text(json.dumps(failures, indent=2), encoding="utf-8")
    if failures or not totals or (args.cito and totals != 14):
        raise SystemExit(1)


if __name__ == "__main__":
    main()
