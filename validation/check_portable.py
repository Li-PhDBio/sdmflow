"""Check relocatable projects with matching variable names in two different periods."""
from pathlib import Path
import hashlib
import json
import os
import shutil
import subprocess
import sys
import time

if not __debug__:
    raise RuntimeError("Assertions required")
exe, base, work = (Path(p).resolve(strict=True) for p in sys.argv[1:])
root = work / ("portable-" + str(time.time_ns()))
root.mkdir()
source = root / "original"
source.mkdir()
variables = ["bio3", "bio4", "bio7", "bio11", "bio12"]
obs = source / "observations.csv"
shutil.copyfile(base / obs.name, obs)
for period in ("current", "future"):
    (source / period).mkdir()
    for v in variables:
        shutil.copyfile(base / period / (v+".tif"), source / period / (v+".tif"))


def run(*args, fail=False):
    child = subprocess.run([exe, *args], cwd=root, timeout=300, capture_output=True,
                           env={**os.environ, "PATH": "", "JAVA_HOME": "", "R_HOME": "", "PYTHONPATH": ""})
    assert (child.returncode != 0) == fail, (args, child.returncode, child.stderr[:240])


def sha(p):
    with p.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


paths = {period: [str(source / period / (k+".tif")) for k in variables] for period in ("current", "future")}
config = dict(observations=str(obs), layers=paths["current"], scenarios={"future": paths["future"], "inputs": paths["current"]},
              response="binary", models=["GLM", "SRE"], cv="user", weights="uniform", ridge=0,
              importance_reps=0)
settings = root / "study.json"
settings.write_text(json.dumps(config), encoding="utf8")
fit = root / "fit"
run("--project", settings, fit)
unrelated = fit / "notes.md"
unrelated.write_text("study notes", encoding="utf8")
package = root / "bundle"
run("--portable", fit, package)
assert not (package / unrelated.name).exists()
assert sha(fit/"inputs/GLM.tif") == sha(package/"inputs/GLM.tif")
moved = root / "移动 后的工程"
package.rename(moved)
source.rename(root / "hidden_source")
saved = moved / "project.json"
rel = json.loads(saved.read_bytes())
input_paths = [rel["observations"], *rel["layers"], *rel["scenarios"]["future"]]
assert len(set(input_paths)) == 11
for item in input_paths:
    assert not Path(item).is_absolute()
    assert (moved / item).resolve(strict=True).is_relative_to(moved)
replayed = root / "refit"
run("--project", saved, replayed)
run("--forecast", moved, root/"forecast", *reversed([moved / p for p in rel["scenarios"]["future"]]))
assert sha(fit/"samples.csv") == sha(replayed/"samples.csv")
checked = 0
for period in ("current", "future", "inputs"):
    for original in (fit / period).glob("*.tif"):
        assert sha(original) == sha(replayed / period / original.name)
        checked += 1
for item in ["GLM", "SRE", "mean", "probability", "binary", "filtered"]:
    assert sha(fit / "future" / (item+".tif")) == sha(root / "forecast/current" / (item+".tif"))
assert checked >= 60
(moved / rel["layers"][0]).write_bytes(b"damaged copy")
run("--project", saved, root/"rejected", fail=True)
assert not (root/"rejected").exists()
replacement = root / "hidden_source"
renamed = replacement / "更名后.csv"
(replacement / "observations.csv").rename(renamed)
backups = [renamed, *sorted(replacement.rglob("*.tif"), reverse=True)]
assert len(backups) == 11
# A missing subdirectory and a damaged raster must both be repaired from backups.
missing_dir = (moved / rel["scenarios"]["future"][-1]).parent
missing_dir.rename(root / "unavailable")
before = {p: sha(p) for tree in (fit, moved, replacement) for p in tree.rglob("*") if p.is_file()}
recovered = root / "恢复的外部数据"
run("--recover", fit, recovered, *backups[1:], fail=True)
assert not recovered.exists()
run("--recover", fit, recovered, *backups)
run("--recover", fit, recovered, *backups, fail=True)
assert not (recovered / unrelated.name).exists()
repaired = root / "修复的迁移副本"
run("--recover", moved, repaired, renamed, fail=True)
assert not repaired.exists()
run("--recover", moved, repaired, *backups)
assert sha(repaired / "artifacts.json") == sha(moved / "artifacts.json")
for n, folder in enumerate([recovered, repaired]):
    config = json.loads((folder / "project.json").read_bytes())
    assert Path(config["observations"]).name == "observations.csv"
    fresh = root / f"fresh-{n}"
    run("--project", folder / "project.json", fresh)
    assert sha(fit / "samples.csv") == sha(fresh / "samples.csv")
    for period in ("current", "future", "inputs"):
        for original in (fit / period).glob("*.tif"):
            assert sha(original) == sha(fresh / period / original.name)
    run("--forecast", folder, root / f"future-{n}", *[folder / p for p in config["scenarios"]["future"]])
    for item in ["GLM", "SRE", "mean", "probability", "binary", "filtered"]:
        assert sha(fit / "future" / (item+".tif")) == sha(root / f"future-{n}/current" / (item+".tif"))
assert before == {p: sha(p) for tree in (fit, moved, replacement) for p in tree.rglob("*") if p.is_file()}
assert not list(root.glob(".partial-portable-*"))
(moved / "models.json").write_bytes(b"modified model")
run("--recover", moved, root / "must-fail", *backups, fail=True)
assert not (root / "must-fail").exists()
print("RECOVERY VERIFIED", len(before), "files preserved, wrong inputs and model tampering rejected")
print("PORTABLE VERIFIED", len(input_paths), "inputs", checked, "refitted rasters, 6 forecast checks, corruption rejected")
