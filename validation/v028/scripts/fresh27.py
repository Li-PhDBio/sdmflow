"""A new uncached training job must honor the effective runtime defaults, not just the UI display."""
from ui7 import *
def exercise(q):
    a,l,p=q.a,q.l,q.p
    seeded=q.do(l("#example").click,"/api/example")["project"]
    q.enter_name(a.case+"-新建原生")
    q.nav("sampling")
    seed=int(sha(a.case.encode())[:6],16)
    l('input[data-field="seed"]').fill(str(seed))
    q.nav("models")
    for key in ("MAXNET","GLM","SRE"):
        l(f'#main input[data-array=models][value="{key}"]').first.set_checked(key=="MAXNET")
    l('input[data-field=importance_reps]').fill("0")
    l("details summary").filter(has_text="算法参数与响应曲线").first.click()
    expect(l('select[data-field="parameters.maxnet_solver"]')).to_have_value("native")
    expect(l('input[data-field="parameters.maxnet_iterations"]')).to_have_value("5000")
    expect(l('input[data-field="parameters.maxnet_restart"]')).to_be_checked()
    assert not any(c['path']=="/api/runs" and c["method"]=="POST" for c in a.data["calls"])
    with p.expect_response(lambda r:urlsplit(r.url).path=="/api/runs" and r.request.method=="POST") as event:
        l("#train").click()
    r=event.value
    assert r.ok
    opts=r.request.post_data_json["project"]
    assert opts["models"]==["MAXNET"] and opts["workers"]==1 and opts["seed"]==seed
    assert opts["parameters"]["maxnet_iterations"]==5000 and opts["parameters"]["maxnet_restart"] is True
    rid=r.json()["id"]
    a.data["run_id"]=rid
    a.save()
    a.wait(rid,"train")
    expect(l("#map img")).to_have_attribute("src",re.compile("^data:image/png"),timeout=20000)
    s=a.summary(rid)
    assert (s["reused_folds"],s["reused_full"])==(0,0)
    assert s["execution"]["native_jobs"]==6 and s["execution"]["serial_maxent_jobs"]==0
    cfg=a.get("/api/runs/"+rid+"/config")["project"]
    result=s["metrics"]["MAXNET"]
    assert cfg["parameters"]["maxnet_iterations"]==5000 and cfg["parameters"]["maxnet_restart"] is True
    assert cfg["parameters"].get("maxnet_solver","native")=="native"
    summary=[]
    for row in [*result["folds"],result]:
        info=row["convergence"]
        assert info["limit"]==5000 and info["adaptive_restart"] is True and info["iterations"]<=5000
        assert info["criterion"]=="max_absolute_coefficient_change" and info["tolerance"]==1e-6
        assert info["converged"]==(info["final_change"]<=info["tolerance"])
        summary.append(dict(status=info["status"],steps=info["iterations"],restarts=info["restarts"],final_change=info["final_change"]))
    assert len(summary)==6
    assert len(s["warnings"])==sum(r["status"]=="iteration_limit" for r in summary)
    rows=read_csv(a.file(rid,"samples.csv"))
    assert len(rows)==1234 and all(0<=float(r[k+"_MAXNET"])<=1 for r in rows for k in ("full","oof"))
    a.step("fresh-runtime",dict(seed=seed,fits=summary,records=len(rows),warnings=len(s["warnings"]),cache_hits=0))
check(exercise,"native-default",(1440,920))
