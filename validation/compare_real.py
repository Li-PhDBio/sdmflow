from pathlib import Path
import csv
import json
import math
import os
import subprocess
import sys
import time

if not __debug__:
    raise RuntimeError("Assertions required")
exe = Path(sys.argv[1]).resolve(strict=True)
base = Path(sys.argv[2]).resolve(strict=True)
species = sys.argv[3] if len(sys.argv)>3 else "GuloGulo"
names = ["bio3","bio4","bio7","bio11","bio12"]
config = {"observations":"observations.csv","layers":["current/"+x+".tif" for x in names],
          "scenarios":{"future":["future/"+x+".tif" for x in names]},
          "models":["GLM","SRE"],"response":"binary","cv":"user","ridge":0,
          "weights":"uniform","sre_quantile":0.025,"cutoff":0.5}
project = base/"comparison.json"
if not project.exists():
    project.write_text(json.dumps(config,indent=2),encoding="utf-8")
assert json.loads(project.read_bytes())==config
out=base/("native-"+str(time.time_ns()))
print(out,flush=True)
t=time.perf_counter()
status=subprocess.run([str(exe),"--project",str(project),str(out)],cwd=base,timeout=180,env={**os.environ,"PATH":"","R_HOME":"","PYTHONPATH":""})
status.check_returncode()
print("elapsed",time.perf_counter()-t)
def read(p):
    with p.open(encoding="utf-8",newline="") as stream:
        return list(csv.DictReader(stream))
samples=read(out/"samples.csv")
ref=read(base/"reference_continuous.csv")
pred=read(base/"reference_predictions.csv")
assert len(samples)==len(ref)>0
assert all(math.isfinite(float(r[key])) for r in samples for key in ["oof_GLM","full_GLM","full_SRE"]+["var_"+v for v in names])
sre={int(r["points"]):float(r["pred"]) for r in pred if r["algo"]=="SRE" and r["run"]=="allRun"}
assert len(sre)==len(samples)
# get_predictions stores the binary scale either as flags or as thousandths.
# Detect only these two encodings and reject any mixture or intermediate score.
levels=set(sre.values())
if levels <= {0.,1.}:
    scale=1.
elif levels <= {0.,1000.}:
    scale=1000.
else:
    raise ValueError(f"Invalid SRE reference encoding {sorted(levels)[:10]}")
assert sum(r["algo"]=="SRE" and r["run"]=="allRun" for r in pred)==len(sre)
print("SRE reference scale",scale)
errors={"predictor":0.,"oof_GLM":0.,"full_GLM":0.,"full_SRE":0.}
for i,(a,b) in enumerate(zip(samples,ref),1):
    assert (int(a["source_row"]),int(a["pixel_id"]),int(a["fold"]),float(a["response"]))==(i+1,int(b["id"]),int(b["fold"]),float(b["resp"]))
    errors["predictor"]=max(errors["predictor"],*(abs(float(a["var_"+v])-float(b[v])) for v in names))
    errors["oof_GLM"]=max(errors["oof_GLM"],abs(float(a["oof_GLM"])-float(b[species+"_allData_RUN"+b["fold"]+"_GLM"])))
    errors["full_GLM"]=max(errors["full_GLM"],abs(float(a["full_GLM"])-float(b[species+"_allData_allRun_GLM"])))
    errors["full_SRE"]+=int(float(a["full_SRE"])!=sre[i]/scale)
print("rows",len(samples),"errors",errors)
ranges=json.loads((out/"future/range.json").read_bytes())
print(ranges)
summary={k:v for k,v in ranges.items() if k!="km2"}
with (base/(out.name+"-range.csv")).open("x",encoding="utf8",newline="") as handle:
    writer=csv.DictWriter(handle,fieldnames=list(summary))
    writer.writeheader()
    writer.writerow(summary)
assert errors["predictor"]<1e-8
assert errors["oof_GLM"]<1e-6 and errors["full_GLM"]<1e-6
assert errors["full_SRE"]==0
print("VERIFIED")
