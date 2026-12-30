"""Check exported cold-fit and cache-hit results, model archives, fold predictions and pooled ROC AUC."""
from driver import *
import sys,zipfile
def load(path):
    source=Path(path).resolve()
    obj=json.loads((source/"checks.json").read_text())
    assert source.parent==ROOT and obj["base"]==BASE and obj["manual_run"]
    return obj
cold,hot=[load(sys.argv.pop(1)) for _ in range(2)]
cfg,a=new_case("solver-values")
import numpy as np

def verify():
    common={}
    for key,run,usage in [("cold",cold,(0,0)),("hot",hot,(15,3))]:
        rid=run["manual_run"]
        report=a.summary(rid)
        assert (report["reused_folds"],report["reused_full"])==usage
        raw=a.get(f"/api/runs/{rid}/archive",raw=True)
        metadata={}
        with zipfile.ZipFile(io.BytesIO(raw)) as obj:
            assert obj.testzip() is None
            items=json.loads(obj.read("artifacts.json"))
            assert all(sha(obj.read(name))==digest for name,digest in items.items())
            summary=json.loads(obj.read("metrics.json"))
            config=json.loads(obj.read("project.json"))
            rows=read_csv(obj.read("samples.csv"))
            assert len(rows)==1234
            asserts=dict(weights="uniform",reference_options=True,dnn_recipe="cito_matched",workers=1)
            assert all(config[p]==value for p,value in asserts.items())
            assert not config.get("tune") and not config.get("bigboss_options") and not config.get("search")
            assert config["parameters"]["ann_optimizer"]=="nnet" and config["parameters"]["maxnet_solver"]=="glmnet"
            digest={name:sha(obj.read(name)) for name in ("models.json","samples.csv","current/probability.tif")}
            for algo in ["MAXNET","ANN","DNN"]:
                r=summary[algo]
                pred=np.array([float(v["oof_"+algo]) for v in rows])
                truth=np.array([int(v["response"]) for v in rows])
                pos=pred[truth==1];neg=np.sort(pred[truth==0])
                auc=float((np.searchsorted(neg,pos,"left")+np.searchsorted(neg,pos,"right")).sum())/(2*len(pos)*len(neg))
                assert abs(auc-r["out_of_fold"]["raw"]["AUCroc"])<1e-12
                held=set()
                for i in range(1,6):
                    path=f"folds/RUN{i}/{algo}"
                    values=read_csv(obj.read(path+"/predictions.csv"))
                    train={v["pixel_id"] for v in values if v["partition"]=="calibration"}
                    test={v["pixel_id"]:float(v["prediction"]) for v in values if v["partition"]=="validation"}
                    assert train.isdisjoint(test) and len(train)+len(test)==len(rows) and held.isdisjoint(test)
                    assert set(test)=={v["pixel_id"] for v in rows if v["fold"]==str(i)}
                    held.update(test)
                    assert all(test[v["pixel_id"]]==float(v["oof_"+algo]) for v in rows if v["pixel_id"] in test)
                    digest[path+"/models.json"]=sha(obj.read(path+"/models.json"))
                assert len(held)==len(rows)
                for part in [*r["folds"],r]:
                    flags=part["effective_settings"]
                    if algo=="MAXNET":
                        conv=part["convergence"]
                        assert conv["solver"]=="glmnet" and conv["tolerance"]==1e-7 and conv["limit"]==100000 and conv["path_levels"]==200
                    elif algo=="ANN":
                        assert flags["parameters"]["ann_units"]==6 and flags["parameters"]["decay"]==.05
                        assert part["nnet"]["limit"]==300 and part["nnet"]["steps"]<=300
                    else:
                        training=part["dnn_training"]
                        assert flags["strategy"]=="cito_matched"
                        assert training["sample_sd"] and training["activation"]=="tanh" and training["optimizer"]=="adam"
                        assert training["batch_size"]==32 and training["epochs"]==80
                metadata[algo]=dict(auc=auc,scored=len(pred),n_positive=len(pos),partitions=len(r["folds"])+1)
            a.step(key,dict(run=rid,reuse=usage,models=metadata,artifact_count=len(items),archive_sha=sha(raw)))
            common[key]=digest
    assert common["cold"]==common["hot"],[k for k,v in common["cold"].items() if common["hot"].get(k)!=v]
    return dict(identical_artifacts=common["cold"],oof_per_run=3*1234,identical_across_runs=len(common["cold"]))
a.test("cold-hot",verify)
sys.exit(a.finish())
