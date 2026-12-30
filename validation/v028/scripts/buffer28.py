"""Exercise real buffered training through the public API and independently audit fold membership."""
from driver import *
import sys,math
cfg,a=new_case("buffer")
text="species,response,fold,site,lon,lat,a,b\n"
for i in range(60):
    j=i//2
    x=({0:179.9994,1:-179.9994}.get(j,j))+i%2*.00001
    text+=f"sp,{i%2},{j%3+1},S{j},{x},0,{7*i%19},{13*i%23}\n"
path=a.request("PUT","/api/upload",text.encode(),batch=a.case,name="folds.csv")["path"]
def spec(mode):
    p=dict(observations=path,response="binary",cv=mode,folds=3,cv_buffer_km=.25,models=["GLM"],
           weights="uniform",seed=42,table_columns=["a","b"],importance_reps=0,
           screen={"method":"spearman","max_correlation":.95,"protect":["a"]})
    if mode=="grid":p["cv_block_km"]=.05
    if mode=="group":p["cv_group"]="site"
    return p
def run(mode):
    p=spec(mode)
    rid=a.submit("train",p,label=mode)["id"]
    data=json.loads(a.file(rid,"cv_design.json"))
    records=read_csv(a.file(rid,"cv_roles.csv"))
    samples=read_csv(a.file(rid,"samples.csv"))
    Path(mode+"-roles.csv").write_bytes(a.file(rid,"cv_roles.csv"))
    Path(mode+"-spec.json").write_text(json.dumps(p))
    a.data.setdefault("jobs",{})[mode]=dict(id=rid,design=data)
    a.save()
    assert len(samples)==60 and len(records)==180 and data["full_fit_rows"]==60
    assert all(int(s["fold"]) in [1,2,3] for s in samples)
    observed=read_csv(text.encode())
    for k,r in enumerate(data["fold_counts"],1):
        test={int(s["source_row"]) for s in samples if int(s["fold"])==k}
        assert len(test)==r["validation"]
        def close(i,j):
            v=abs(float(observed[i-2]["lon"])-float(observed[j-2]["lon"]))
            return min(v,360-v)*math.pi*6378.137/180<.25
        excluded={i for i in range(2,62) if i not in test and any(close(i,j) for j in test)}
        train=set(range(2,62))-excluded-test
        assert (len(train),len(excluded))==(r["training"],r["excluded"])
        predictions=read_csv(a.file(rid,f"folds/RUN{k}/GLM/predictions.csv"))
        assert {int(t["source_row"]) for t in predictions if t["partition"]=="calibration"}==train
        assert {int(t["source_row"]) for t in predictions if t["partition"]=="validation"}==test
    return dict(id=rid,counts=data["fold_counts"])
for m in ("grid","user","group","kfold"):a.test(m,lambda:run(m))
def bad():
    p=spec("user")|dict(cv_buffer_km=20040)
    rid=a.submit("prepare",p)["id"]
    assert a.summary(rid)["validation_ready"]==False
    failed=a.submit("train",p,invalid=True)
    return dict(status=failed["status"],error=failed["message"])
a.test("insufficient",bad)
sys.exit(a.finish())
