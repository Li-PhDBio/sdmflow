"""Validate exported held-out values both for the UI run and for a fresh fold split."""
from driver import *
import sys
import io,zipfile
f=Path(sys.argv.pop(1)).resolve()
assert f.parent==ROOT and f.is_dir()
origin=json.loads((f/"checks.json").read_text())
assert origin["base"]==BASE and origin["status"]=="passed"
cfg,a=new_case("validate-values")
def examine(rid):
    response=a.get(f"/api/runs/{rid}/archive",raw=True)
    with zipfile.ZipFile(io.BytesIO(response)) as z:
        assert z.testzip() is None
        entry=next(k for k in z.namelist() if k.endswith("validation.json"))
        prefix=entry[:-len("validation.json")]
        get=lambda name:z.read(prefix+name)
        assert not any(v.endswith(".tif") for v in z.namelist())
        assert prefix+"models.json" not in z.namelist()
        audit=json.loads(get("validation.json"))
        assert audit["full_refit"] is False and audit["held_out"]==1234
        files=json.loads(get("artifacts.json"))
        assert all(sha(get(name))==digest.lower() for name,digest in files.items())
        fits=read_csv(get("fitted_models.csv"))
        assert len(fits)==10 and all(r["run"]!="allRun" for r in fits)
        sample=read_csv(get("samples.csv"))
        ids={r["pixel_id"] for r in sample}
        assert len(sample)==len(ids)==1234
        count=0
        for algo in ("GLM","SRE"):
            held=set()
            for fold in range(1,6):
                pred=read_csv(get(f"folds/RUN{fold}/{algo}/predictions.csv"))
                train={r["pixel_id"] for r in pred if r["partition"]=="calibration"}
                test={r["pixel_id"]:float(r["prediction"]) for r in pred if r["partition"]=="validation"}
                assert len(pred)==len(train)+len(test) and train.isdisjoint(test)
                assert train|set(test)==ids and held.isdisjoint(test)
                assert set(test)=={r["pixel_id"] for r in sample if r["fold"]==str(fold)}
                assert all(float(r["oof_"+algo])==test[r["pixel_id"]] for r in sample if r["pixel_id"] in test)
                held.update(test)
                count+=len(test)
            assert held==ids
        assert count==2468
        return dict(id=rid, held_out_values=count, reused=audit["reused_folds"], fits=len(fits),
                    artifacts=len(files), samples_hash=sha(get("samples.csv")), full_refit=False)
def fresh():
    opts=a.request("POST","/api/example")["project"]
    opts["seed"]=int(sha(cfg.id.encode())[:5],16)
    run=a.submit("validate",opts)
    res=examine(run["id"])
    assert res["reused"]==0
    assert res["samples_hash"]!=a.data["steps"]["ui"]["samples_hash"]
    return res
if a.test("ui",lambda:examine(origin["validate_id"])):
    a.test("fresh",fresh)
sys.exit(a.finish())
