"""Check projected and periodic sampling against independent geographic controls."""
import csv
import json
import sys
import time
from pathlib import Path
import subprocess

if not __debug__:
    raise RuntimeError("Assertions required")
app, root, work = (Path(s).resolve(strict=True) for s in sys.argv[1:])
job = work / ("dateline-" + str(time.time_ns()))
job.mkdir()
print(job, flush=True)


def read(path):
    with path.open(encoding="utf8", newline="") as stream:
        return list(csv.DictReader(stream))


def run(name, config, mode="--project"):
    cfg = job / (name+".json")
    dst = job / name
    cfg.write_text(json.dumps(config), encoding="utf8")
    proc = subprocess.run([app, mode, cfg, dst], cwd=job, capture_output=True, timeout=120)
    assert not proc.returncode, (name, proc.stderr.decode("utf8","replace"))
    return dst


for code in (32601, 32660, 32701, 32760):
    d = root / str(code)
    expected = read(d/"records.csv")
    assert len(expected) == 336
    for method in ("nearest", "bilinear"):
        config = dict(response="binary", observations=str(d/"records.csv"), models=["GLM"],
                      layers=[str(d/(n+".tif")) for n in ("anchor","utm","world")],
                      cv="user", weights="uniform", importance_reps=0, alignment=method)
        out = run(f"{code}-{method}",config)
        actual = read(out/"samples.csv")
        assert len(actual)==len(expected)
        errors=[]
        for i,(a,r) in enumerate(zip(actual,expected)):
            assert int(a["pixel_id"])==i and int(a["source_row"])==i+2
            errors.append(abs(float(a["var_utm"])-float(r[method])))
            lon=float(r["longitude"])
            assert abs(float(a["longitude"])-lon)<1e-9
            u=lon+180
            start=int((u-.5)//1)
            frac=u-.5-start
            value=(start%360+1)*(1-frac)+((start+1)%360+1)*frac
            if method=="nearest":
                value=int(u)+1
            assert abs(float(a["var_world"])-value)<1e-7,(a,value)
        assert max(errors)<1e-7
        print(code,method,len(actual),max(errors),flush=True)
    config["layers"]=[str(d/"utm.tif")]
    out=run(f"{code}-auto",config)
    assert len(read(out/"samples.csv"))==336
    bounds=json.loads((out/"current/layers.json").read_bytes())["extent"]
    assert 2 < bounds[2]-bounds[0] < 5 and bounds[0] < 180 < bounds[2]
    config.update(cv="strat_x",folds=3,layers=[str(d/"anchor.tif")])
    table=read(run(f"{code}-cv",config,"--prepare")/"samples.csv")
    assert [int(r["fold"]) for r in table[:24]]==sorted(int(r["fold"]) for r in table[:24])
print("DATELINE VERIFIED")
