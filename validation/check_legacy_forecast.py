"""Replay an earlier acceptance build on the same layers without re-fitting."""
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile

if not __debug__:
    raise RuntimeError("Assertions required")
exe, baseline, work = (Path(p).resolve(strict=True) for p in sys.argv[1:])
project = json.loads((baseline / "project.json").read_bytes())
assert len(project["layers"]) == 5
output = baseline / "output"
reference = baseline / "reloaded"
model = json.loads((output / "models.json").read_bytes())
assert len(model["names"]) == 14 and all(k in model["names"] for k in ["XGBOOST", "GBM", "MAXENT"])
job = Path(tempfile.mkdtemp(dir=work, prefix="legacy-"))
target = job / "result"


def hashes(root, glob):
    return {p.relative_to(root): hashlib.sha256(p.read_bytes()).hexdigest()
            for p in root.rglob(glob) if p.is_file()}


before = hashes(output, "*")
subprocess.run([exe, "--forecast", output, target, *reversed(project["layers"])],
               cwd=job, check=True, timeout=180)
assert before == hashes(output, "*")
a, b = hashes(reference, "*.tif"), hashes(target, "*.tif")
assert len(a) == 57 and a == b
print("VERIFIED", len(a), "legacy rasters,", len(before), "source files unchanged")
