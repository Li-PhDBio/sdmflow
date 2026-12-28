"""用内置 CHELSA 工程复核投影、训练阈值、反向范围变化和已有预测栈。"""
import csv
import hashlib
import json
from pathlib import Path
import subprocess
import sys

import numpy as np
import rasterio

exe = Path(sys.argv[1]).resolve(strict=True)
work = Path(sys.argv[2]).resolve()
work.mkdir(exist_ok=False)
if not __debug__:
    raise RuntimeError("Enable assertions")


def run(*args):
    subprocess.run([exe, *args], cwd=work, check=True)


def read(path):
    return json.loads(path.read_text(encoding="utf-8"))


def save(path, obj):
    path.write_text(json.dumps(obj, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")


def layer(file):
    with rasterio.open(file) as data:
        assert data.crs.to_epsg() == 4326
        return data.read(1, masked=True)


def compare(a, b, tol=0.0):
    assert np.array_equal(np.ma.getmaskarray(a), np.ma.getmaskarray(b))
    np.testing.assert_allclose(a.compressed(), b.compressed(), atol=tol, rtol=0.0)


run("--example", "Abies-alba")
example = work / "Abies-alba"
original = read(example / "project.json")
run("--project", "Abies-alba/project.json", "Models")
run("--projection-catalog", "Models", "catalog.json")
ids = ["base", "PA1_RUN1_GLM", "PA1_allRun_SRE"]
assert set(ids) <= set(read(work / "catalog.json"))
current = ["Abies-alba/" + x for x in original["layers"]]
scenarios = {}
for delta in [1, 2]:
    key = f"Plus{delta}C"
    location = work / key
    location.mkdir()
    with rasterio.open(work / current[0]) as src:
        assert src.scales == (1.0,) and src.offsets == (0.0,)
        with rasterio.open(location / "bio01.tif", "w", **src.profile) as dst:
            dst.write((src.read(1, masked=True) + delta).filled(src.nodata), 1)
    scenarios[key] = [key + "/bio01.tif", *current[1:]][::-1]

pairs = [["current", "Plus1C"], ["Plus1C", "Plus2C"], ["Plus2C", "Plus1C"]]
settings = dict(
    layers=current,
    scenarios=scenarios,
    projection_members=ids,
    binary_metrics=["TSS", "AUCroc"],
    filter_metrics=["KAPPA", "MPA"],
    range_pairs=pairs,
)
save(work / "batch.json", settings)
run("--project-batch", "Models", "batch.json", "Batch")
scenes = ["current", *scenarios]
stack = {s: [f"Batch/jobs/J001/{s}/{name}.tif" for name in original["models"]] for s in scenes}
save(work / "stack.json", dict(
    prediction_stacks=stack, projection_members=["base"],
    binary_metrics=settings["binary_metrics"], filter_metrics=settings["filter_metrics"],
    range_pairs=pairs,
))
run("--project-batch", "Models", "stack.json", "Stack")
products = rows = pixels = 0
for source in ["Batch", "Stack"]:
    out = work / source
    manifest = read(out / "projection.json")
    assert manifest["status"] == "complete"
    assert [j["id"] for j in manifest["jobs"]] == (ids if source == "Batch" else ["base"])
    with (out / "projection/ranges.csv").open(encoding="utf-8") as f:
        combined = list(csv.DictReader(f))
    total = 0
    for job in manifest["jobs"]:
        path = out / job["path"]
        index = read(path / "projection/index.json")
        cuts = read(path / "projection/thresholds.json")
        assert cuts["ensemble"]["n"] > 0
        if job["id"] == "base":
            assert cuts == read(work / "Models/projection/thresholds.json")
        for s in scenes:
            if source == "Stack":
                compare(layer(path / s / "probability.tif"),
                        layer(work / stack[s][0]) * 0.5 + layer(work / stack[s][1]) * 0.5, 1e-7)
            for spec in index["products"]:
                target = spec["target"]
                group = cuts["ensemble"] if target == "ensemble" else cuts["members"][target]
                cut = group["metrics"][spec["metric"]]["cutoff"]
                assert cut == spec["cutoff"]
                key = "probability" if target == "ensemble" else target
                pred = layer(path / s / f"{key}.tif").astype(np.float64)
                expected = np.ma.where(pred >= cut, pred if spec["filtered"] else 1, 0)
                compare(expected, layer(path / s / (spec["output"] + ".tif")))
                pixels += int(pred.count())
                products += 1
        for row in index["ranges"]:
            assert [row["from"], row["to"]] in pairs
            assert row["status"] == "ok"
            key = "" if row["target"] == "ensemble" else row["target"] + "_"
            metric = "" if row["metric"] == "default" else "_" + row["metric"]
            filename = key + "binary" + metric + ".tif"
            a = layer(path / row["from"] / filename)
            b = layer(path / row["to"] / filename)
            diff = b - 2 * a
            compare(diff, layer(path / "projection" / row["folder"] / "change.tif"))
            assert row["common_cells"] == diff.count()
            for code, field in enumerate(["Loss", "Stable_Pres", "Stable_Abs", "Gain"], start=-2):
                assert row[field] == int((diff == code).sum())
            rows += 1
            total += 1
    assert total == len(combined)
    for key, digest in read(out / "artifacts.json").items():
        assert hashlib.sha256((out / key).read_bytes()).hexdigest() == digest.lower()
print(f"PASS {products} products, {pixels} cells, {rows} changes")
