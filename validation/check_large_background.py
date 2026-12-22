"""Check every selected cell on the 5,760 by 2,256 WGS84 case."""
import csv
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import time

if not __debug__:
    raise RuntimeError("Assertions must be enabled")
exe, base, grid, reference, work = (Path(p).resolve(strict=True) for p in sys.argv[1:])
inp = base / "presences.csv"
layers = sorted((grid / "inputs").glob("*.tif"))
assert len(layers) == 5
job = work / ("big-pa-" + str(time.time_ns()))
job.mkdir()
source = [inp, *layers]


def hashes():
    result = []
    for path in source:
        with path.open("rb") as stream:
            result.append(hashlib.file_digest(stream, "sha256").hexdigest())
    return result


def read(path):
    with path.open(encoding="utf-8-sig", newline="") as f:
        return list(csv.DictReader(f))


settings = dict(observations=str(inp), layers=[str(p) for p in layers], response="presence",
                models=[], pa_repetitions=2, background=5000, seed=42,
                reference_sampling=True, cv="biomod_kfold", folds=5)
config = job / "large.json"
config.write_text(json.dumps(settings, indent=2), encoding="utf8")
out = job / "prepared"
before = hashes()
start = time.perf_counter()
subprocess.run([exe, "--prepare", config, out], env={**os.environ, "PATH": "", "R_HOME": "",
               "JAVA_HOME": "", "PYTHONPATH": ""}, cwd=job, timeout=1200, check=True)
print("Elapsed", time.perf_counter() - start, "output", out)
assert before == hashes()
audit = json.loads((out / "preparation.json").read_bytes())
assert audit["status"] == "prepared" and audit["validation_ready"]
for i in [1, 2]:
    samples = read(out / f"PA{i}_RUN1/background.csv")
    ids = {int(r["pixel_id"]) for r in samples if r["response"] == "0"}
    expected = {int(r["pixel_id"]) for r in read(reference / f"large{i}.csv")}
    assert len(ids) == len(expected) == 5000 and len(samples) == 5661
    print(i, "different cells", len(ids ^ expected))
    assert ids == expected
print("LARGE BACKGROUND VERIFIED")
