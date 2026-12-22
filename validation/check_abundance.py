"""Check temporal pairs kept together, prediction replay and held-out performance on DataSTOC."""
import csv
import json
import math
import os
from pathlib import Path
import statistics
import subprocess
import sys
import time
from collections import defaultdict

exe, source, baseline = (Path(s).resolve(strict=True) for s in sys.argv[1:4])
requested=sys.argv[4:] or ["GLM","CTA","MARS","GAM","RF","GBM","XGBOOST","DNN"]
stochastic={"RF","GBM","XGBOOST","DNN"}
job=baseline/("stoc-"+str(time.time_ns()))
job.mkdir()
def rows(path):
    with path.open(encoding="utf-8-sig",newline="") as input:
        return list(csv.DictReader(input))

raw=rows(source/"stoc.csv")
assert len(raw)==2006
sites=defaultdict(set)
for r in raw:
    sites[r["site"]].add(r["fold"])
assert len(sites)==1003 and all(len(v)==1 for v in sites.values())
keys=["temp","precip","cover_agri","cover_water","cover_wet","sdiv_hab"]
y=[float(r["response"]) for r in raw]

def rmse(pred):
    return math.sqrt(statistics.mean((v-t)**2 for v,t in zip(pred,y,strict=True)))

failures=[]
summaries=[]
for model in requested:
    seeds=[42,314,2718] if model in stochastic else [42]
    for seed in seeds:
        reference=source/f"{model}-{seed}-pred.csv"
        if not reference.is_file():
            failures.append([model,seed,"missing reference"])
            continue
        expected={}
        for row in rows(reference):
            key=(row["run"],int(row["points"]))
            assert key not in expected
            expected[key]=float(row["pred"])
        assert len(expected)==6*len(y)
        params=dict(observations=str(source/"stoc.csv"),response="abundance",cv="user",weights="uniform",ridge=0,
                    models=[model],table_columns=keys,seed=seed,importance_reps=0)
        if model=="DNN" and (source/"controlled.txt").is_file():
            params["parameters"]={"regression_loss":"mse","decay":0.0,"epochs":30,"learning_rate":0.01,"batch":32,"dnn_layers":[16,8]}
        if model=="RF":
            params["tree"]={"trees":500,"depth":20,"min_leaf":1,"mtry":1}
        if model=="XGBOOST":
            params["tree"]={"trees":4,"depth":6,"min_leaf":1,"subsample":1.0,"shrinkage":0.3,"lambda":1.0,"gamma":0.0}
        target=job/f"{model}-{seed}"
        config=target.with_suffix(".json")
        config.write_text(json.dumps(params,indent=2),encoding="utf8")
        proc=subprocess.run([str(exe),"--project",str(config),str(target)],cwd=job,
                            env={**os.environ,"PATH":"","JAVA_HOME":"","PYTHONPATH":"","R_HOME":""},timeout=900)
        if proc.returncode:
            failures.append([model,seed,"native execution"])
            continue
        data=rows(target/"samples.csv")
        assert len(data)==len(raw)
        for i,(src,native) in enumerate(zip(raw,data,strict=True)):
            assert int(native["source_row"])==i+2
            assert src["fold"]==native["fold"]
            assert abs(float(native["response"])-y[i])<1e-12
        for sample in ["validation","calibration"]:
            fold=sample=="validation"
            ref=[expected[("RUN"+r["fold"] if fold else "allRun",i+1)]for i,r in enumerate(raw)]
            pred=[float(r[("oof_" if fold else "full_")+model]) for r in data]
            assert all(math.isfinite(v) for v in ref+pred)
            error=max(abs(a-b) for a,b in zip(ref,pred))
            corr=statistics.correlation(ref,pred) if statistics.pstdev(ref)*statistics.pstdev(pred)>0 else 0
            diff=abs(rmse(pred)-rmse(ref))/max(rmse(ref),1e-12)
            passed=error<=1e-6 if model in {"GLM","CTA"} else corr>=.90 and diff<=.10
            result=[model,seed,sample,error,corr,rmse(ref),rmse(pred),diff,passed]
            print(*result,flush=True)
            summaries.append(result)
            if not passed:
                failures.append([model,seed,sample])
with (job/"scores.csv").open("w",encoding="utf8",newline="") as file:
    writer=csv.writer(file)
    writer.writerow(["model","seed","subset","max_difference","correlation","rmse_reference","rmse_native","rmse_relative_difference","passed"])
    writer.writerows(summaries)
print("Output",job)
if failures:
    print("NOT VERIFIED",failures)
    sys.exit(1)
print("STOC VERIFIED")
