"""Verify the actual native MAXNET trial records inside the export."""
from driver import *
import sys,zipfile
source=Path(sys.argv.pop(1)).resolve()
assert source.parent==ROOT
ref=json.loads((source/'checks.json').read_text())
assert ref["base"]==BASE and ref["status"]=="passed"
cfg,a=new_case("maxnet-audit")
def check():
    rid=ref["train_id"]
    summary=a.summary(rid)
    archive=a.get("/api/runs/"+rid+"/archive",raw=True)
    with zipfile.ZipFile(io.BytesIO(archive)) as z:
        key=min((x for x in z.namelist() if x.endswith("metrics.json")),key=len)
        file=json.loads(z.read(key))
        fits=read_csv(z.read(key[:-len("metrics.json")]+"fitted_models.csv"))
        samples=read_csv(z.read(key[:-len("metrics.json")]+"samples.csv"))
    model=summary["metrics"]["MAXNET"]
    assert model["tuning"]==file["MAXNET"]["tuning"]
    assert summary["execution"]["serial_maxent_jobs"]==0 and summary["execution"]["native_jobs"]==6
    assert len(model["tuning"])==6
    assert {g["holdout"] for g in model["tuning"]}=={0,1,2,3,4,5}
    report=[]
    allflags=[]
    restarts=0
    for g in model["tuning"]:
        assert g["metric"]=="AUCroc" and g["folds"]==3
        assert g["search"]["selection"]=="pooled_inner_predictions"
        assert g["search"]["direction"]=="maximize" and g["search"]["failed"]==0
        training=[r for r in samples if int(r["fold"])!=g["holdout"]]
        assert len(training)==g["n_train"]
        npos=sum(int(r["response"]) for r in training)
        nneg=len(training)-npos
        scores=[]
        candidates=g["candidates"]
        assert len(candidates)==4
        assert {(c["value"]["maxnet_features"],c["value"]["maxnet_penalty"]) for c in candidates}=={(f,p) for f in ("L","LQ") for p in (1,2)}
        assert max(candidates,key=lambda r:r["score"])["value"]==g["chosen"]
        assert all(g["effective_settings"]["parameters"][k]==v for k,v in g["chosen"].items())
        for c in candidates:
            assert len(c["inner"])==len(c["convergence"])==3
            assert {x["fold"] for x in c["inner"]}=={1,2,3}
            assert all(x["training"]+x["validation"]==g["n_train"] for x in c["inner"])
            assert sum(x["validation"] for x in c["inner"])==g["n_train"]
            # Only the winner is retained. Check score granularity for a pooled ROC area with half credit for ties.
            assert 0<=c["score"]<=1
            den=2*npos*nneg
            pairs=c["score"]*den
            assert abs(pairs-round(pairs))<1e-7
            scores.append(dict(grid=c["value"],pairs_times_two=int(round(pairs)),denominator=den,auc=c["score"],
                               mean_fold_auc_for_reference=sum(x["score"] for x in c["inner"])/3))
            for inner in c["convergence"]:
                conv=inner["status"]
                assert conv["adaptive_restart"] is True and conv["limit"]==50 and conv["iterations"]<=50
                assert conv["feature_classes"]==c["value"]["maxnet_features"]
                restarts+=conv["restarts"]
                allflags.append(conv["status"])
        report.append(dict(selection=g["search"]["selection"],scores=scores,holdout=g["holdout"],n=g["n_train"],chosen=g["chosen"],score=max(c["score"] for c in candidates)))
    allflags.extend([fold["convergence"]["status"] for fold in model["folds"]]+[model["convergence"]["status"]])
    assert len(allflags)==78 and len(summary["warnings"])==allflags.count("iteration_limit")
    a.step("trials",report)
    return dict(partitions=len(report),inner_fits=72,full_and_outer=6,restarts=restarts,limit_hits=allflags.count("iteration_limit"),java_jobs=0,
        scalar_csv_column=[r.get("selected_parameter") for r in fits])
a.test("archive",check)
sys.exit(a.finish())
