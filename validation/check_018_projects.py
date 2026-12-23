"""Check 0.17 -> 0.18 project loading and reject reverse writes and divergent runs."""
import csv
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

if not __debug__:
    raise RuntimeError("Assertions required")
previous, current, source, work = (Path(p).resolve(strict=True) for p in sys.argv[1:])
job = Path(tempfile.mkdtemp(dir=work, prefix="compat018-"))
env = dict(os.environ, PATH="", JAVA_HOME="", R_HOME="", PYTHONPATH="")


def run(exe, config, label, success=True):
    dest = job / label
    child = subprocess.run([exe, "--project", config, dest], cwd=job, env=env,
                           capture_output=True, timeout=180)
    assert (child.returncode == 0) == success, (label, child.stderr[:500])
    if not success:
        assert not dest.exists() and not list(job.glob(".partial-*"))
    return dest


def digest(file):
    return hashlib.sha256(file.read_bytes()).hexdigest()


base = json.loads((source / "project.json").read_bytes())
base.update(models=["GLM", "SRE"], importance_reps=0)
config = job / "input.json"
config.write_text(json.dumps(base), encoding="utf8")
old = run(previous, config, "saved-old")
backup = digest(old / "project.json")
new = run(current, old / "project.json", "opened-old")
assert digest(old / "project.json") == backup
assert json.loads((new / "project.json").read_bytes())["dnn_recipe"] == "inherit"
assert digest(new / "samples.csv") == digest(old / "samples.csv")
maps = list(old.rglob("*.tif"))
assert maps and all(digest(item) == digest(new / item.relative_to(old)) for item in maps)
run(previous, new / "project.json", "reverse", False)
print("Old project opened, maps matched", len(maps), "reverse rejected")

# Deliberate out-of-range responses only for the failure path.
table = job / "stress.csv"
with table.open("w", newline="", encoding="utf8") as stream:
    writer = csv.writer(stream)
    writer.writerow(["species", "response", "fold", "var_x", "var_y"])
    for i in range(90):
        writer.writerow(["example", "1e30" if i % 2 else "0", i % 3 + 1, i % 7, i % 11])
cfg = dict(observations=str(table), models=["DNN"], dnn_recipe="cito_default", cv="user",
           weights="uniform", response="abundance", table_columns=["var_x", "var_y"])
stress = job / "stress.json"
stress.write_text(json.dumps(cfg), encoding="utf8")
before = digest(table)
run(current, stress, "invalid", False)
assert digest(table) == before
print("Divergent training rejected with no published or temporary output")
