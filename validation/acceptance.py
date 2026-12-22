"""Run an offline Windows package against reference data with external runtimes disabled."""
from pathlib import Path
import hashlib,json,sys,os,subprocess,time,csv

exe=Path(sys.argv[1]).resolve(strict=True)
root=Path(sys.argv[2]).resolve(strict=True)
test=root/("accept-"+str(time.time_ns()))
test.mkdir()
names=["bio3","bio4","bio7","bio11","bio12"]
models="GLM SRE CTA RF RFd GBM XGBOOST GAM MARS FDA ANN DNN MAXNET MAXENT".split()
project={"observations":str(root/"observations.csv"),"response":"binary","weights":"uniform","cv":"user","models":models,
         "layers":[str(root/"current"/(v+".tif")) for v in names],"scenarios":{"next":[str(root/"future"/(v+".tif")) for v in names]},
         "ridge":0,"importance_reps":1}
(test/"project.json").write_text(json.dumps(project),encoding="utf8")
env={**os.environ,"PATH":"","PYTHONPATH":"","R_HOME":"","JAVA_HOME":"","CLASSPATH":""}
for key in ("JAVA_TOOL_OPTIONS","_JAVA_OPTIONS","JDK_JAVA_OPTIONS"):
    env.pop(key,None)
def run(*argv):
    t=time.perf_counter()
    r=subprocess.run([str(exe),*argv],cwd=test,env=env,timeout=1200)
    print("run",argv[0],r.returncode,round(time.perf_counter()-t,3),flush=True)
    r.check_returncode()
def sha(p):return hashlib.sha256(p.read_bytes()).hexdigest()
print("Testing",exe,sha(exe),test,flush=True)
out=test/"output"
run("--project",test/"project.json",out)
meta=json.loads((out/"metrics.json").read_bytes())
model=json.loads((out/"models.json").read_bytes())
audit=json.loads((out/"audit.json").read_bytes())
assert audit["status"]=="complete" and audit["model_sha256"]==sha(out/"models.json")
assert set(model["names"])==set(models) and len(model["fits"])==14
for name in models:
    assert len(meta[name]["folds"])==5 and meta[name]["out_of_fold"]["raw"]["AUCroc"]>.5
    for s in ["current","next"]:assert (out/s/(name+".tif")).stat().st_size>0
for path in ["curves.csv","importance.csv","samples.csv","residuals.csv","report.md","report.html","next/change.tif","next/range.json"]:
    assert (out/path).stat().st_size>0
with (out/"samples.csv").open(encoding="utf-8") as stream:
    records=list(csv.DictReader(stream))
assert len(records)==2488
assert all(0.<=float(row["oof_"+n])<=1. for row in records for n in models)
second=test/"reloaded"
run("--forecast",out,second,*reversed(project["layers"]))
for name in models+["probability","filtered","weighted","binary","clamping"]:
    assert sha(out/"current"/(name+".tif"))==sha(second/"current"/(name+".tif")),name
print("ALL BINARY MODELS VERIFIED",len(models),len(records),flush=True)
