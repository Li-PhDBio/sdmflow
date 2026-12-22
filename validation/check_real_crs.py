"""Cross-check projected climate extraction and held-out GLM predictions."""
from pathlib import Path
import sys, json, subprocess, csv, time

if not __debug__:
    raise RuntimeError("Assertions required")
exe, base, data = [Path(p).resolve(strict=True) for p in sys.argv[1:]]
obs = data / "observations.csv"
out = data / ("fit-" + str(time.time_ns()))
settings = out.with_suffix(".json")
cfg = dict(observations=str(obs), response="binary", cv="user", weights="uniform",
           models=["GLM"], ridge=0, importance_reps=0, alignment="nearest",
           layers=[str(base/"current"/"bio3.tif"), str(data/"bio4.tif")])
settings.write_text(json.dumps(cfg),encoding="utf8")
subprocess.run([exe, "--project", settings, out], cwd=data, timeout=180, check=True)
with obs.open(encoding="utf8") as f:
    reference = list(csv.DictReader(f))
with (out/"samples.csv").open(encoding="utf8") as f:
    actual = list(csv.DictReader(f))
assert len(reference)==len(actual)>1000
errors = []
for i,(r,a) in enumerate(zip(reference,actual)):
    assert int(a["source_row"])==i+2 and a["fold"]==r["fold"]
    for v in ("bio3","bio4"):
        assert abs(float(r[v])-float(a["var_"+v]))<1e-8
    errors.append(abs(float(a["oof_GLM"])-float(r["expected"])))
assert max(errors)<1e-6
print("REAL CRS VERIFIED",len(errors),"max error",max(errors))
