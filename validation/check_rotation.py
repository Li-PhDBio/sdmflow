"""Compare two-period GLM/SRE workflows across longitude conventions."""
from pathlib import Path
import csv
import json
import subprocess
import sys
import time

if not __debug__:
    raise RuntimeError("Assertions required")
exe, base, shifted, work = (Path(s).resolve(strict=True) for s in sys.argv[1:])
job=work/("rotation-"+str(time.time_ns()))
job.mkdir()
names=["bio3","bio4","bio7","bio11","bio12"]
runs=[]
for source in (base,shifted):
    config=dict(observations=str(source/"observations.csv"),models=["GLM","SRE"],weights="uniform",
                response="binary",ridge=0,cv="user",importance_reps=0,
                layers=[str(source/"current"/(n+".tif")) for n in names],
                scenarios={"future":[str(source/"future"/(n+".tif")) for n in names]})
    out=job/f"run-{len(runs)}"
    cfg=out.with_suffix(".json")
    cfg.write_text(json.dumps(config), encoding="utf8")
    subprocess.run([exe,"--project",cfg,out],check=True,cwd=job,timeout=120)
    with (out/"samples.csv").open(encoding="utf8") as f:
        runs.append(list(csv.DictReader(f)))
assert len(runs[0])==len(runs[1])==2488
for a,b in zip(*runs):
    for name in a:
        if name=="pixel_id":
            row,col=divmod(int(a[name]),120)
            assert int(b[name])==row*120+(col+60)%120
        else:
            assert a[name]==b[name],(name,a[name],b[name])
for name in ("models.json","metrics.json","future/range.json"):
    left,right=[json.loads((job/f"run-{j}"/name).read_bytes()) for j in (0,1)]
    assert left==right,name
print("ROTATION VERIFIED",len(runs[0]),"rows, model, metrics and range comparison")
