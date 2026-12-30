"""Only cancel a running job submitted by this script. Verify actual checkpoint reuse."""
from driver import *
import sys
cfg,a=new_case("resume")
same_name="冷杉-同名-"+cfg.id

def run():
    p=a.request("POST","/api/example")["project"]
    p.update(models=["GLM","SRE","MAXNET"],folds=8,workers=1,importance_reps=0,seed=int(sha(cfg.id.encode())[:6],16))
    a.data["config"]=p
    new=a.request("POST","/api/runs",dict(kind="train",name=same_name,project=p))
    rid=new["id"]
    assert new["name"]==same_name
    path="/api/runs/"+rid
    deadline=time.monotonic()+cfg.timeout
    first=time.monotonic()
    running=None
    states=[]
    requested=False
    a.data["cancel_id"]=rid
    while time.monotonic()<deadline:
        row=a.get(path)
        assert row["name"]==same_name and row["id"]==rid
        value=row["status"],row.get("message")
        if not states or states[-1][1:]!=list(value):
            states.append([round(time.monotonic()-first,4),*value])
            a.data["states"]=states
            a.save()
        if row["status"] in DEAD:
            break
        if row["status"]=="running":
            if running is None:
                running=time.monotonic()
            if not requested and time.monotonic()-running>=float(os.environ.get("QA_CANCEL_AFTER","0.32")):
                ack=a.request("POST",path+"/cancel")
                assert ack["id"]==rid and ack["status"] in ("cancelling","cancelled"),ack
                a.data["cancel_ack"]=ack
                requested=True
        time.sleep(.06)
    assert requested and row["status"]=="cancelled",row["status"]
    a.step("cancelled",states)
    # A fully published training result must not be available.
    for suffix in ("/summary","/archive"):
        try:
            payload=a.get(path+suffix,raw=True)
        except AssertionError as err:
            if not 400<=a.data["calls"][-1]["status"]<500:
                raise
            continue
        if suffix=="/summary":
            s=json.loads(payload)
            assert not s.get("files") and not s.get("metrics") and not s.get("layers"),"published summary"
        else:
            raise AssertionError("cancelled task exposed a published archive")
    def restart(settings):
        arg=dict(kind="train",name=same_name,project=settings)
        job=a.request("POST","/api/runs",arg)
        assert job["id"]!=rid
        final=a.wait(job["id"],"train")
        assert final["name"]==same_name
        s=a.summary(job["id"])
        audit=json.loads(a.file(job["id"],"audit.json"))
        result=dict(id=job["id"],folds=s.get("reused_folds"),full=s.get("reused_full"),
                    models=sha(a.file(job["id"],"models.json")),pred=sha(a.file(job["id"],"current/probability.tif")),
                    samples=sha(a.file(job["id"],"samples.csv")),warnings=len(s["warnings"]))
        assert (result["folds"],result["full"])==(audit["reused_folds"],audit["reused_full"])
        return result
    resumed=restart(p)
    a.step("resumed",resumed)
    same=restart(p|dict(workers=2))
    a.step("workers",same)
    other=restart(p|dict(seed=p["seed"]+1))
    a.step("other_seed",other)
    assert len({rid,resumed["id"],same["id"],other["id"]})==4
    assert a.get(path)["status"]=="cancelled"
    assert all(resumed[k]==same[k] for k in ("models","pred","samples"))
    assert all(resumed[k]!=other[k] for k in ("models","pred","samples"))
    assert sha(a.file(resumed["id"],"current/probability.tif"))==resumed["pred"]
    a.step("same_name_isolation",True)
    assert (other["folds"],other["full"])==(0,0),other
    assert (same["folds"],same["full"])==(24,3),same
    assert 0<resumed["folds"]+resumed["full"]<27,resumed
    return dict(reused=resumed["folds"]+resumed["full"],possible=27)
a.test("checkpoint",run)
sys.exit(a.finish())
