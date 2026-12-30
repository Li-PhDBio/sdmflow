"""Prove simultaneous same-name isolation and cache behavior for two fresh seeds."""
from driver import *
import sys
cfg,a=new_case("parallel")

def check():
    p=a.request("POST","/api/example")["project"]
    p.update(seed=int(sha(cfg.id.encode())[:5],16),workers=1,importance_reps=0)
    name=cfg.id+"-同名"
    q=p|dict(seed=p["seed"]+1)
    versions=[a.request("POST","/api/projects",dict(name=name,project=params)) for params in (p,q)]
    assert versions[0]["id"]!=versions[1]["id"]
    for v,params in zip(versions,(p,q)):
        back=a.get("/api/projects/"+v["id"])
        assert back["name"]==name and back["project"]["seed"]==params["seed"]
    a.step("same_named_versions",[v["id"] for v in versions])
    def submit(opts):
        return a.request("POST","/api/runs",dict(name=name,kind="train",project=opts))["id"]
    starts=[submit(opts) for opts in (p,q)]
    assert starts[0]!=starts[1]
    def finish(i,seed):
        r=a.wait(i,"train")
        assert r["name"]==name
        assert a.get("/api/runs/"+i+"/config")["project"]["seed"]==seed
        summary=a.summary(i)
        return dict(id=i, seed=seed, reused=[summary["reused_folds"],summary["reused_full"]],
            probability=sha(a.file(i,"current/probability.tif")),models=sha(a.file(i,"models.json")),
            samples=sha(a.file(i,"samples.csv")))
    v,w=[finish(i,opts["seed"]) for i,opts in zip(starts,(p,q))]
    a.step("rapid_same_name",[v,w])
    assert v["reused"]==w["reused"]==[0,0]
    assert all(v[k]!=w[k] for k in ("probability","models","samples"))
    repeat=finish(submit(p),p["seed"])
    a.step("repeat",repeat)
    assert all(v[k]==repeat[k] for k in ("probability","models","samples"))
    assert repeat["reused"]==[10,2]
    derive=finish(submit(p|dict(binary_metrics=["TSS"],filter_metrics=["KAPPA"])),p["seed"])
    assert all(v[k]==derive[k] for k in ("probability","models","samples"))
    for key in ("binary_TSS.tif","filtered_KAPPA.tif"):
        assert len(a.file(derive["id"],"current/"+key))>0
    a.step("derived_only",derive)
    for x in (v,w):
        assert sha(a.file(x["id"],"models.json"))==x["models"]
    return {"same_name":4,"distinct_ids":len(set(starts+[repeat["id"],derive["id"]]))}
a.test("isolation",check)
sys.exit(a.finish())
