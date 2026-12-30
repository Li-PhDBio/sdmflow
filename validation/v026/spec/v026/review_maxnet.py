"""Exercise the public MAXNET review preset; verify it changes neither stored jobs nor model choice."""
from ui7 import *
def run(q):
    a,l,p=q.a,q.l,q.p
    requests=[]
    def watch(r):
        if r.method=="POST" and urlsplit(r.url).path in ("/api/projects","/api/runs"):
            requests.append(dict(route=urlsplit(r.url).path,kind=r.post_data_json.get("kind"),name=r.post_data_json.get("name")))
    p.on("request",watch)
    example=a.request("POST","/api/example")["project"]
    legacy=example|dict(models=["MAXNET"],importance_reps=0,workers=1)
    legacy.pop("parameters",None)
    def new(name,config):
        return a.request("POST","/api/projects",dict(name=a.case+"-"+name,project=config))
    first=new("缺省",legacy)
    def open_project(doc):
        q.nav("projects")
        row=l(f'#list [data-act=open][data-id="{doc["id"]}"]')
        if not row.count():l("[data-act=refresh]").first.click()
        expect(row).to_be_visible()
        row.click()
        expect(l("#project-name")).to_have_value(doc["name"])
        q.nav("models")
    def fields():
        return int(l('[data-field="parameters.maxnet_iterations"]').input_value()),l('[data-field="parameters.maxnet_restart"]').is_checked()
    def expand():
        field=l('[data-field="parameters.maxnet_iterations"]')
        if not field.is_visible():
            l("details summary").filter(has_text="算法参数与响应曲线").first.click()
        expect(field).to_be_visible()
    def draft():
        l('#main [data-act=raw]').first.click()
        box=l("dialog[open] textarea[name=data]")
        expect(box).to_be_visible()
        data=json.loads(box.input_value())
        p.keyboard.press("Escape")
        expect(l("dialog[open]")).to_have_count(0)
        return data
    def verify_btn(old,limit,mode):
        btn=l("#maxnet-review")
        expand()
        assert fields()==(old,False),fields()
        a.data.setdefault("initial",{})[mode]=dict(buttons=btn.count(),defaults=fields())
        a.save()
        assert btn.count()==1,"review control absent from the algorithm section"
        expect(btn).to_be_enabled()
        baseline=draft()
        expand()
        events=len(requests)
        btn.click()
        expect(l("#dirty")).to_have_text("未保存")
        assert fields()==(limit,True),fields()
        changed=draft()
        baseline["parameters"]["maxnet_iterations"]=limit
        baseline["parameters"]["maxnet_restart"]=True
        assert changed==baseline,"unrelated draft fields changed"
        expand()
        btn.click()
        assert fields()==(limit,True)
        assert len(requests)==events,"the preset submitted a save or training request"
        a.step(mode,dict(limit=limit,adaptive=True,requests=0,models=changed["models"]))
    open_project(first)
    verify_btn(600,5000,"default")
    initial=a.get("/api/projects/"+first["id"])
    assert initial==first
    saved=q.do(l("#save").click,"/api/projects")
    assert len(requests)==1 and requests[0]["route"]=="/api/projects"
    assert saved["id"]!=first["id"]
    assert saved["project"]["parameters"]["maxnet_iterations"]==5000 and saved["project"]["parameters"]["maxnet_restart"]
    assert a.get("/api/projects/"+first["id"])==first
    expect(l("#dirty")).to_have_text("已保存")
    expand()
    l("#maxnet-review").click()
    expect(l("#dirty")).to_have_text("已保存")
    assert len(requests)==1
    submitted=q.do(l("#train").click,"/api/runs")
    assert len(requests)==2 and requests[-1]["kind"]=="train"
    rid=submitted["id"];a.data['manual_id']=rid;a.save()
    a.wait(rid,"train")
    expect(l("#map img")).to_have_attribute("src",re.compile("^data:image/png"),timeout=30000)
    actual=a.get("/api/runs/"+rid+"/config")["project"]
    assert actual["parameters"]["maxnet_iterations"]==5000 and actual["parameters"]["maxnet_restart"] is True
    summary=a.summary(rid)
    assert summary["execution"]["native_jobs"]==6 and summary["execution"]["serial_maxent_jobs"]==0
    report=summary["metrics"]["MAXNET"]
    all_fits=[report["convergence"]]+[v["convergence"] for v in report["folds"]]
    assert len(all_fits)==6
    assert all(v["limit"]==5000 and v["adaptive_restart"] and v["iterations"]<=5000 for v in all_fits)
    a.step("one-manual-job",dict(id=rid,fits=len(all_fits),iterations=[v["iterations"] for v in all_fits],
                               status=[v["status"] for v in all_fits],warnings=len(summary["warnings"])))
    high=new("高上限",example|dict(parameters={"maxnet_iterations":8000,"maxnet_restart":False}))
    open_project(high)
    verify_btn(8000,8000,"higher")
    assert a.get("/api/projects/"+high["id"])==high
    saved_hi=q.do(l("#save").click,"/api/projects")
    assert saved_hi["project"]["models"]==example["models"] and saved_hi["project"]["parameters"]["maxnet_iterations"]==8000
    expect(l("#dirty")).to_have_text("已保存")
    grid={"MAXNET":{"axes":{"maxnet_iterations":[50,200],"maxnet_features":["L","LQ"]},"folds":3,"budget":4}}
    conflict=new("迭代网格",legacy|dict(tune=True,search=grid))
    open_project(conflict)
    expand()
    expect(l("#maxnet-review")).to_be_disabled()
    expect(l("#maxnet-review-note")).to_contain_text("网格")
    expect(l("#dirty")).to_have_text("已保存")
    assert fields()==(600,False) and a.get("/api/projects/"+conflict["id"])==conflict
    assert len([r for r in requests if r["route"]=="/api/runs"])==1
    a.step("conflict",dict(before=fields(),requests=requests))
    # This earlier job has a 50-step limit; re-opening it may not update the archive.
    history=a.submit("train",legacy|dict(parameters={"maxnet_iterations":50,"maxnet_restart":False}),label="警告源")
    prior=history["id"]
    old=a.get("/api/runs/"+prior+"/config")
    hashes={name:sha(a.file(prior,name)) for name in ("models.json","project.json","convergence_warnings.csv")}
    q.nav("history")
    entry=l(f'#list [data-act=run][data-id="{prior}"]')
    if not entry.count():l("[data-act=refresh]").first.click()
    entry.click()
    expect(l("#convergence-warnings")).to_contain_text("收敛复查")
    l("#convergence-warnings details summary").click()
    expect(l("#convergence-warnings tbody tr")).to_have_count(6)
    l(f'[data-act=config][data-id="{prior}"]').click()
    expect(l('[data-field=cv]').first).to_have_count(0)
    q.nav("models")
    verify_btn(50,5000,"history-copy")
    assert old==a.get("/api/runs/"+prior+"/config")
    assert all(sha(a.file(prior,k))==v for k,v in hashes.items())
    assert len([r for r in requests if r["route"]=="/api/runs"])==1
    a.step("history-immutable",dict(id=prior,hashes=hashes))
check(run,"maxnet-review",(1440,920))
