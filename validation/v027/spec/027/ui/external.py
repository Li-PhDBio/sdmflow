"""Artificial label inversion on public example exports, never on field observations."""
from driver import *
import sys, math
cfg,a=new_case("labels")

def check():
    original=a.request("POST","/api/example")["project"]
    source=a.submit("train",original,label="labels-source")
    sample=read_csv(a.file(source["id"],"samples.csv"))
    assert len(sample)==1234
    train=[r for i,r in enumerate(sample) if i%7]
    test=[r for i,r in enumerate(sample) if not i%7]
    assert {r["pixel_id"] for r in train}.isdisjoint({r["pixel_id"] for r in test})
    assert (len(train),len(test),sum(r["fold"]=="1" for r in train))==(1057,177,218)
    def upload(name,items,flip):
        out=io.StringIO(newline="")
        writer=csv.writer(out)
        writer.writerow(("species","longitude","latitude","presence","fold"))
        for r in items:
            writer.writerow(("Abies alba",r["longitude"],r["latitude"],int(r["response"])^int(flip(r)),r["fold"]))
        content=out.getvalue().encode()
        meta=a.request("PUT","/api/upload",content,batch=cfg.id,name=name+".csv")
        assert meta["size"]==len(content)
        return meta["path"]
    start=upload("train",train,lambda r:False)
    held=upload("test",test,lambda r:False)
    flip_external=upload("test-reversed",test,lambda r:True)
    flip_fold=upload("train-run1-reversed",train,lambda r:r["fold"]=="1")
    settings=dict(response="binary",observations=start,evaluation=held,models=["GLM","SRE"],
                  weights="balanced",cv="user",folds=5,seed=42,workers=1,importance_reps=0,
                  layers=original["layers"],ensemble="EMmean",binary_metrics=["TSS","AUCroc"],
                  filter_metrics=["KAPPA","MPA"])
    records={}
    for name,delta in (("control",{}),("external",{"evaluation":flip_external}),("fold",{"observations":flip_fold})):
        setup=settings|delta
        rid=a.submit("train",setup,label="同名-外评")["id"]
        ev=read_csv(a.file(rid,"evaluations.csv"))
        def auc(part,run):
            return float(next(row["raw"] for row in ev if (row["model"],row["metric"],row["partition"],row["run"])==("GLM","AUCroc",part,run)))
        s=a.summary(rid)
        v=dict(id=rid,external_auc=auc("evaluation","allRun"),fold_auc=auc("validation","RUN1"),
               training_hashes={f:sha(a.file(rid,f)) for f in ["models.json","projection/thresholds.json","current/probability.tif"]},
               fold_hashes={"model":sha(a.file(rid,"folds/RUN1/GLM/models.json"))},
               reused=[s["reused_folds"],s["reused_full"]])
        if name!="external":
            proj=a.submit("project",dict(layers=setup["layers"],projection_members=["PA1_RUN1_GLM"],binary_metrics=["TSS"]),source=rid)
            v["fold_hashes"].update({f:sha(a.file(proj["id"],"jobs/J001/"+f)) for f in ["projection/thresholds.json","current/probability.tif"]})
        records[name]=v
        a.step(name,v)
    ctrl,ext,fold=records.values()
    assert ctrl["training_hashes"]==ext["training_hashes"]
    assert ctrl["fold_hashes"]==fold["fold_hashes"]
    assert ctrl["training_hashes"]!=fold["training_hashes"]
    assert len({r["id"] for r in records.values()})==3
    vals=[ctrl["external_auc"],ext["external_auc"],ctrl["fold_auc"],fold["fold_auc"]]
    expected=[0.7710818593171535,0.22891814068284658,0.813061797752809,0.18693820224719102]
    assert all(abs(x-y)<1e-12 for x,y in zip(vals,expected)),vals
    return dict(training=1057,external=177,validation=218,scores=vals,thresholds_unchanged=True)
a.test("label_isolation",check)
sys.exit(a.finish())
