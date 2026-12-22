"""Validate univariate and bivariate curves against the fixed R implementation."""
import csv
import json
import statistics
import subprocess
import sys
from collections import defaultdict
from pathlib import Path

exe, data, reference, out = [Path(t).resolve(strict=True) for t in sys.argv[1:]]
variables = ["bio3","bio4","bio7","bio11","bio12"]
config = dict(
    observations=str(data / "observations.csv"),
    layers=[str(data / "current" / (v+".tif")) for v in variables],
    models=["GLM","SRE"], response="binary", weights="uniform", cv="user", ridge=0,
    bivariate=True, importance_reps=20, curve_fixed="mean", surface_points=25,
    curve_points=100, seed=42, sre_quantile=0.025
)
settings = out / "settings.json"
settings.write_text(json.dumps(config, indent=2), encoding="utf-8")
native = out / "native"
subprocess.run([str(exe),"--project",str(settings),str(native)], cwd=out, check=True, timeout=300)

def read(path):
    with path.open(encoding="utf-8-sig", newline="") as stream:
        return list(csv.DictReader(stream))

def curve(groups, m, name, v, p):
    groups[(m.split("_")[-1],name)].append((float(v),float(p)))

def curves():
    ref=defaultdict(list)
    generated=defaultdict(list)
    for row in read(reference/"curves.csv"):
        curve(ref,row["pred.name"],row["expl.name"],row["expl.val"],row["pred.val"])
    for row in read(native/"curves.csv"):
        curve(generated,row["model"],row["variable"],row["value"],row["prediction"])
    assert len(ref)==10 and ref.keys()==generated.keys()
    for key,target in ref.items():
        actual=generated[key]
        assert len(actual)==len(target)==100
        for a,b in zip(sorted(actual), sorted(target)):
            assert abs(a[0]-b[0])<1e-8
            yield abs(a[1]-b[1])

def surfaces():
    ref=defaultdict(dict)
    generated=defaultdict(list)
    for row in read(reference/"surface.csv"):
        key=(row["pred.name"].split("_")[-1],row["comb"],row["id"])
        ref[key][row["expl.name"]]=float(row["expl.val"])
        ref[key]["response"]=float(row["pred.val"])
    assert len(ref)==12500
    ordered=defaultdict(list)
    for (name,pair,idx),coords in ref.items():
        x,y=pair.split("+")
        ordered[name,x,y].append((coords[x],coords[y],coords["response"]))
    for row in read(native/"bivariate.csv"):
        generated[row["model"],row["x_variable"],row["y_variable"]].append(
            (float(row["x"]),float(row["y"]),float(row["prediction"])))
    assert len(ordered)==20 and ordered.keys()==generated.keys()
    for key,values in ordered.items():
        assert len(generated[key])==len(values)==625
        for a,b in zip(sorted(values),sorted(generated[key])):
            assert max(abs(a[0]-b[0]),abs(a[1]-b[1]))<1e-8
            yield abs(a[2]-b[2])

c=list(curves())
s=list(surfaces())
print("Curves",len(c),max(c),"surfaces",len(s),max(s))
assert max(c)<1e-6 and max(s)<1e-6

observations=read(data/"observations.csv")
reference_rows=read(reference/"diagnostic-tab.residuals.csv")
results=read(native/"model_analysis.csv")
by_id={(r["model"],int(r["source_row"])-1):r for r in results if r["run"]=="allRun"}
assert len(reference_rows)==len(by_id)==2*len(observations)
issues=set()
for r in reference_rows:
    i=int(r["points"])
    expected_label=float(observations[i-1]["presence"])
    result=by_id[(r["algo"],i)]
    assert float(result["observed"])==expected_label
    assert abs(float(r["pred"])-float(result["predicted"]))<=0.000501
    assert abs(float(result["residual"])-(expected_label-float(result["predicted"])))<1e-12
    if float(r["obs"])!=expected_label:
        issues.add(i)
    else:
        assert abs(float(result["residual"])-float(r["residuals"]))<=0.000501
print("Reference rows with observation-order conflict",len(issues),
      "original source labels verified for",len(by_id),"model predictions")

left=read(reference/"odmap.csv")
right=read(native/"ODMAP.csv")
assert len(left)==len(right)==84
assert all(all(a[k]==b[k] for k in ("section","subsection","element")) for a,b in zip(left,right))
assert right[6]["value"]=="GuloGulo" and int(right[30]["value"])==len(observations)
print("ODMAP fields verified",len(left))

imp=read(native/"importance.csv")
assert len(imp)==200
for algo in config["models"]:
    baseline=read(reference/("GuloGulo_allData_allRun_"+algo+"-importance.csv"))
    assert len(baseline)==100
    for v in variables:
        a=[float(r["var.imp"]) for r in baseline if r["expl.var"]==v]
        b=[float(r["one_minus_correlation"]) for r in imp if r["model"]==algo and r["variable"]==v]
        assert len(a)==len(b)==20
        delta=abs(statistics.mean(a)-statistics.mean(b))
        print(algo,v,"mean importance delta",delta)
        assert delta<0.02
print("ANALYSIS VERIFIED")
