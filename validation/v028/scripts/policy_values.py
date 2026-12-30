"""Evaluate every published policy, member vote and diagnostic difference field."""
from driver import *
import sys,zipfile
src=Path(sys.argv.pop(1)).resolve()
ref=json.loads((src/"checks.json").read_text())
assert ref["base"]==BASE and ref["status"]=="passed" and src.parent==ROOT
cfg,a=new_case("policyval")
import numpy as np
from rasterio.io import MemoryFile
def verify():
    rid=ref["train_id"]
    raw=a.get("/api/runs/"+rid+"/archive",raw=True)
    with zipfile.ZipFile(io.BytesIO(raw)) as z:
        assert z.testzip() is None
        prefix="ensembles/all/"
        details=json.loads(z.read(prefix+"members.json"))
        metrics=json.loads(z.read("metrics.json"))
        policy=read_csv(z.read(prefix+"ensemble_policy.csv"))
        results=read_csv(z.read(prefix+"projection/ensemble_differences.csv"))
        assert len(policy)==10 and len(results)==2
        assert [item["member"] for item in policy]==details["members"]
        assert set(row["algorithm"] for row in policy)=={"GLM","SRE"}
        assert all(r["included"]=="true" and r["metric"]=="AUCroc" and r["dataset"]=="validation" for r in policy)
        scores=np.array([metrics[r["algorithm"]]["folds"][int(r["fold"])-1]["selection"]["auc"]["validation"] for r in policy])
        cuts=np.array([metrics[r["algorithm"]]["folds"][int(r["fold"])-1]["selection"]["auc"]["cutoff"] for r in policy])
        weights=np.array([v if row["algorithm"]=="GLM" else 0 for row,v in zip(policy,scores)])
        weights/=weights.sum()
        refweights=np.rint(weights*1000)/1000
        for k,v in dict(score=scores,actual_cutoff=.5,training_cutoff=cuts,reference_cutoff=cuts,
            weight=weights,reference_weight=refweights,weight_sum=1,reference_weight_sum=refweights.sum(),primary_weight=.1).items():
            assert np.allclose([float(t[k]) for t in policy],v,atol=1e-12,rtol=0),k
        def raster(name):
            with MemoryFile(z.read(prefix+"current/"+name+".tif")) as f,f.open() as m:
                return m.read(1,masked=True).astype(float)
        members=[raster(r["member"]) for r in policy]
        x=np.array([v.compressed() for v in members]).T
        assert x.shape==(5176,10)
        output={}
        for line in results:
            kind=line["method"]
            assert line["comparison"]=="internal_reference" and line["basis"]=="published_float32"
            assert line["scenario"]=="current" and line["status"]=="different"
            assert float(line["tolerance"])==1e-6
            if kind=="EMca":
                layer="committee"
                one=(x>=.5).mean(axis=1)
                two=(x>=cuts).mean(axis=1)
            else:
                assert kind=="EMwmean"
                layer="weighted";one=x@weights;two=x@refweights
            f,r=raster(layer),raster("reference_"+layer)
            assert all(np.array_equal(m.mask,f.mask) for m in members+[r])
            assert np.max(abs(f.compressed()-one))<1e-7
            assert np.max(abs(r.compressed()-two))<1e-7
            d=f.compressed()-r.compressed()
            calc=dict(common=len(d),mask_difference=0,higher=int((d>1e-6).sum()),lower=int((d< -1e-6).sum()),
                     over_tolerance=int((abs(d)>1e-6).sum()),max_abs_delta=float(abs(d).max()),mean_abs_delta=float(abs(d).mean()),
                     classification_flips_at_0_5=int(np.sum((f.compressed()>=.5)!=(r.compressed()>=.5))))
            for key,value in calc.items():assert abs(float(line[key])-value)<1e-12,(key,line[key],value)
            output[kind]=calc
    return dict(output=output,folds=10,reference_weight_sum=float(sum(refweights)),sha256=sha(raw))
a.test("policy",verify)
sys.exit(a.finish())
