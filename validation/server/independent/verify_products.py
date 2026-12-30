"""Recheck the two owned server ZIP archives independently with rasterio."""
from driver import *
from zipfile import ZipFile
from functools import lru_cache
import sys
source=Path(sys.argv.pop(1)).resolve()
assert source.resolve().parent==ROOT and source.is_dir()
cfg, a = new_case("values")
import numpy as np
from rasterio.io import MemoryFile
runs=json.loads((source/"checks.json").read_text())["steps"]

def archive(key):
    rid = runs[key]["id"]
    data = a.get("/api/runs/"+rid+"/archive",raw=True)
    z=ZipFile(io.BytesIO(data))
    assert z.testzip() is None
    names=[k for k in z.namelist() if k.endswith("artifacts.json")]
    key=min(names,key=len)
    prefix=key[:-len("artifacts.json")]
    index=json.loads(z.read(key))
    assert all(sha(z.read(prefix+p))==s.lower() for p,s in index.items())
    a.data[key+"-"+str(len(index))]=dict(files=len(index),sha256=sha(data))
    return lambda path:z.read(prefix+path)

def train():
    read=archive("train")
    sample=read_csv(read("samples.csv"))
    ids={r["pixel_id"] for r in sample}
    assert len(sample)==len(ids)==1234
    count=0
    for name in ("GLM","SRE"):
        held=set()
        for i in range(1,6):
            rows=read_csv(read(f"folds/RUN{i}/{name}/predictions.csv"))
            fitted={r["pixel_id"] for r in rows if r["partition"]=="calibration"}
            test={r["pixel_id"]:float(r["prediction"]) for r in rows if r["partition"]=="validation"}
            assert len(rows)==len(fitted)+len(test) and fitted.isdisjoint(test)
            assert held.isdisjoint(test) and fitted|set(test)==ids
            assert set(test)=={r["pixel_id"] for r in sample if r["fold"]==str(i)}
            assert all(float(r["oof_"+name])==test[r["pixel_id"]] for r in sample if r["fold"]==str(i))
            held.update(test)
            count+=len(test)
        assert ids==held
    assert count==2468
    return dict(disjoint=10,oof=count)

def projection():
    read=archive("projection")
    base="jobs/J001/"
    @lru_cache(maxsize=4)
    def layer(name):
        with MemoryFile(read(base+"current/"+name+".tif")) as f, f.open() as ds:
            assert ds.crs.to_epsg()==4326 and ds.shape==(120,150)
            return ds.read(1,masked=True).astype(np.float64)
    cuts=json.loads(read(base+"projection/thresholds.json"))
    idx=json.loads(read(base+"projection/index.json"))
    assert len(idx["products"])==94 and len(idx["unavailable"])==2
    seen=set()
    count=0
    for p in idx["products"]:
        target=p["target"]
        g=cuts["ensemble"] if target=="ensemble" else cuts["members"][target]
        c=g["metrics"][p["metric"]]["cutoff"]
        assert c==p["cutoff"]
        pred=layer("probability" if target=="ensemble" else target)
        actual=layer(p["output"])
        expected=np.ma.where(pred>=c,pred if p["filtered"] else 1,0)
        assert np.array_equal(np.ma.getmaskarray(actual),np.ma.getmaskarray(expected))
        np.testing.assert_array_equal(actual.compressed(),expected.compressed())
        count+=int(pred.count())
        seen.add((target,p["metric"],p["filtered"]))
    missing={(p["target"],p["metric"],p["kind"]=="filtered") for p in idx["unavailable"] if p["reason"]=="undefined_optimum"}
    assert len(seen)==94 and len(missing)==2 and len(seen|missing)==96
    assert count==486544
    return dict(verified_products=len(seen),valid_values=count,skipped=len(missing))
a.test("folds",train)
a.test("products",projection)
sys.exit(a.finish())
