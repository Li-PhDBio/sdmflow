"""Offline paired comparison of held-out predictions, for a single benchmark dataset."""
import csv
import json
from pathlib import Path
import os
import statistics
import subprocess
import sys
import time

if not __debug__:
    raise RuntimeError("Assertions required")
exe=Path(sys.argv[1]).resolve(strict=True)
root=Path(sys.argv[2]).resolve(strict=True)
refs=Path(sys.argv[3]).resolve(strict=True)
use_profile="--profile" in sys.argv[4:]
algos=[v for v in sys.argv[4:] if v!="--profile"] or ["CTA","RF","RFd","GBM","XGBOOST"]
seeds=[42,314,2718]
def rows(f):
    with f.open("r",encoding="utf-8-sig",newline="") as stream:
        return list(csv.DictReader(stream))

def auc(obs,p):
    order=sorted(range(len(obs)),key=p.__getitem__)
    n=sum(obs)
    score=0
    i=0
    while i<len(obs):
        j=i+1
        while j<len(obs) and p[order[i]]==p[order[j]]:
            j+=1
        score+=sum(obs[k] for k in order[i:j])*(i+j+1)/2
        i=j
    return (score-n*(n+1)/2)/(n*(len(obs)-n))

obs=rows(root/"observations.csv")
labels=[int(r["presence"]) for r in obs]
data=[]
run_dir=root/("comparison-"+str(time.time_ns()))
run_dir.mkdir()
for seed in seeds:
    cfg={"observations":str(root/"observations.csv"),"response":"binary",
        "layers":[str(root/"current"/(v+".tif")) for v in ["bio3","bio4","bio7","bio11","bio12"]],
        "reference_options":use_profile,"weights":"uniform","models":algos,"cv":"user","seed":seed,"importance_reps":0}
    inp=run_dir/f"config-{seed}.json"
    out=run_dir/f"fit-{seed}"
    inp.write_text(json.dumps(cfg),encoding="utf8")
    start=time.perf_counter()
    subprocess.run([str(exe),"--project",str(inp),str(out)],check=True,cwd=root,timeout=900,
                   env={**os.environ,"PATH":"","JAVA_HOME":"","R_HOME":"","PYTHONPATH":""})
    table=rows(out/"samples.csv")
    assert len(table)==len(obs)
    assert all(int(t["source_row"])==i+2 and int(t["fold"])==int(obs[i]["fold"]) for i,t in enumerate(table))
    print("run",seed,round(time.perf_counter()-start,3),flush=True)
    for algo in algos:
        key=f"{algo}_{seed}"
        if not (refs/f"{key}-complete.txt").exists():
            print("missing reference",key,flush=True)
            continue
        ref=[None]*len(obs)
        for p in rows(refs/f"{key}-pred.csv"):
            i=int(p["points"])-1
            if p["run"]==f"RUN{obs[i]['fold']}":
                assert ref[i] is None
                ref[i]=float(p["pred"])/1000
        if None in ref:
            print("incomplete reference",key,flush=True)
            continue
        native=[float(row["oof_"+algo]) for row in table]
        if use_profile and algo in ("RF","RFd"):
            for subset in ["oof","full"]:
                scores={int(r["points"]): float(r["pred"])/1000 for r in rows(refs/f"{key}-pred.csv")
                        if r["run"] == ("allRun" if subset=="full" else "RUN"+obs[int(r["points"])-1]["fold"])}
                assert len(scores)==len(obs)
                largest=max(abs(scores[i+1]-float(r[subset+"_"+algo])) for i,r in enumerate(table))
                print("RF pointwise",algo,seed,subset,largest,flush=True)
                assert largest==0
        if use_profile and algo=="XGBOOST":
            errors=[abs(a-b) for a,b in zip(ref,native)]
            print("XGBOOST pointwise",seed,len(errors),max(errors),flush=True)
            if not all(err<=0.000501 for err in errors):
                raise ValueError("Prediction differs from the thousandth-scale reference")
        corr=statistics.correlation(ref,native)
        a,b=auc(labels,ref),auc(labels,native)
        data.append((algo,seed,a,b,abs(a-b),corr))
        print(algo,seed,"AUC",round(a,5),round(b,5),"corr",round(corr,4),flush=True)
with (run_dir/"comparison.csv").open("w",encoding="utf-8",newline="") as stream:
    w=csv.writer(stream)
    w.writerow(["model","seed","ref_auc","native_auc","abs_diff","pearson"])
    w.writerows(data)
print("Results",run_dir)
failed=[]
for algo in algos:
    group=[row for row in data if row[0]==algo]
    if len(group)!=len(seeds) or statistics.mean(r[4] for r in group)>.03 or min(r[5] for r in group)<.90:
        failed.append(algo)
if failed:
    print("NOT VERIFIED",failed)
    sys.exit(1)
print("COMPARISON PASSED")
