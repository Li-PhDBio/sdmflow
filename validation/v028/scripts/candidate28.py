"""Test MAXNET cross-validation candidate grouping, filtering, marking, and a user-confirmed draft-only copy."""
from ui7 import *
def verify(q):
    a,l,p=q.a,q.l,q.p
    project=a.request("POST","/api/example")["project"]
    project.update(models=["MAXNET"],importance_reps=0,workers=1,tune=True,
        parameters=dict(maxnet_iterations=75,maxnet_restart=False),
        search={"MAXNET":dict(axes={"maxnet_features":["L","LQ"],"maxnet_penalty":[1,2]},folds=3,budget=4,
                  selection=dict(order=["or10","auc","ncoef"],max_or10=1,require_convergence=False,retain_candidates=True))})
    rid=a.submit("train",project)["id"]
    old=a.get("/api/runs/"+rid+"/config")
    snapshot=sha(a.file(rid,"models.json"))
    folds=a.get("/api/runs/"+rid+"/candidates")["folds"]
    assert len(folds)==6 and all(len(f["rows"])==4 for f in folds)
    a.step("api",dict(id=rid,folds=[f["id"] for f in folds]))
    saved=a.request("POST","/api/projects",dict(name=a.case+"-来源",project=project,editor={"stages":{"train":rid}}))
    def reopen(obj):
        q.nav("projects")
        el=l(f'#list [data-act=open][data-id="{obj["id"]}"]')
        if not el.count():l("#main button[data-act=refresh]").first.click()
        el.click()
        expect(l("#project-name")).to_have_value(obj["name"])
        q.nav("workflow")
        l("#candidate-open").click()
        expect(l("#candidate-table [data-mark]")).to_have_count(4)
    sent=[]
    p.on("request",lambda req:sent.append(req.method) if req.method=="POST" and urlsplit(req.url).path=="/api/runs" else None)
    reopen(saved)
    assert l("#candidate-run").input_value()==rid
    fold=next(i for i,f in enumerate(folds) if str(f["id"]).endswith("RUN3"))
    l("#candidate-fold").select_option(index=fold)
    l("#candidate-sort").select_option(value="auc")
    l("#candidate-filter").select_option(value="eligible")
    rows=folds[fold]["rows"]
    positions=l("#candidate-table [data-mark]").evaluate_all("nodes=>nodes.map(e=>Number(e.dataset.mark))")
    assert len(positions)==4
    scores=[float(rows[i]["auc"]) for i in positions]
    assert scores==sorted(scores,reverse=True)
    ids=[rows[i]["id"] for i in positions[:2]]
    for j in positions[:2]:l(f'#candidate-table [data-mark="{j}"]').check()
    l("#candidate-only").check()
    expect(l("#candidate-table [data-mark]")).to_have_count(2)
    l("#candidate-save").click()
    expect(l("#workflow-panel")).to_contain_text("已标记 2 项")
    preserved=q.do(l("#save").click,"/api/projects")
    short=preserved["editor"]["shortlist"]
    assert short["run_id"]==rid and set(short["ids"])==set(ids) and short["fold"]==folds[fold]["id"]
    a.step("shortlist",short)
    reopen(preserved)
    expect(l("#candidate-table [data-mark]:checked")).to_have_count(2)
    index=positions[0]
    btn=l(f'[data-apply-candidate="{index}"]')
    expect(btn).to_be_enabled()
    btn.click()
    l("dialog[open]").last.locator("footer [data-dismiss]").click()
    expect(btn).to_be_enabled()
    btn.click()
    l("dialog[open]").last.locator("button[type=submit]").click()
    expect(l("#train")).to_be_visible()
    expect(l('input[data-field=tune]')).not_to_be_checked()
    result=q.do(l("#save").click,"/api/projects")
    params=rows[index]["parameters"]
    assert all(result["project"]["parameters"].get(k)==v for k,v in params.items())
    assert not sent and sha(a.file(rid,"models.json"))==snapshot
    assert a.get("/api/runs/"+rid+"/config")==old
    assert a.get("/api/projects/"+preserved["id"])==preserved
    a.step("copy",dict(values=params,auto_runs=len(sent)))
check(verify,"candidate",(1420,880))
