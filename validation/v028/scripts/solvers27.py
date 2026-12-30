"""Confirm draft-only package settings, direct selector conflicts, native training and real report data."""
from ui7 import *
import copy,zipfile
touch=os.environ.get("TOUCH_QA")=="1"

def exercise(q):
    a,l,p=q.a,q.l,q.p
    def hit(btn):btn.tap() if touch else btn.click()
    def nav(name):q.nav(name,touch)
    def field(name):return l('[data-field="'+name+'"]')
    def expand():
        if not field("parameters.maxnet_solver").is_visible():
            hit(l("details summary").filter(has_text="算法参数与响应曲线").first)
    def draft(change=None):
        hit(l("#main [data-act=raw]").first)
        box=l("dialog[open] textarea[name=data]")
        expect(box).to_be_visible()
        data=json.loads(box.input_value())
        if change is None:p.keyboard.press("Escape")
        else:
            box.fill(json.dumps(change,ensure_ascii=False))
            hit(l("dialog[open] button[type=submit]"))
        expect(l("dialog[open]")).to_have_count(0)
        return data
    sent=[]
    def observe(r):
        if r.method=="POST" and urlsplit(r.url).path in ("/api/runs","/api/projects"):
            value=r.post_data_json["project"]
            sent.append(dict(path=urlsplit(r.url).path,models=value["models"],tune=value["tune"],search=value.get("search",{})))
    p.on("request",observe)
    original=q.do(lambda:hit(l("#example")),"/api/example")["project"]
    q.enter_name(a.case+"-对照")
    nav("models")
    for name in ["MAXNET","ANN","DNN","GLM","SRE"]:
        l(f'#main input[data-array="models"][value="{name}"]').first.set_checked(name in ("MAXNET","ANN","DNN"))
    expect(l("#package-reference")).to_be_enabled()
    expand()
    for key,v1,v2 in [("parameters.maxnet_solver","native","glmnet"),("parameters.ann_optimizer","adam","nnet"),("dnn_recipe","inherit","cito_matched")]:
        expand()
        el=field(key)
        expect(el).to_have_value(v1)
        el.select_option(value=v2)
        expect(el).to_have_value(v2)
        if key.endswith("maxnet_solver"):
            expect(field("parameters.maxnet_iterations")).to_be_disabled()
            expect(field("parameters.maxnet_restart")).to_be_disabled()
            expect(l("#maxnet-review")).to_be_disabled()
        expand()
        el.select_option(value=v1)
        expect(el).to_have_value(v1)
    a.step("direct-selectors",dict(choices=["native/glmnet","adam/nnet","inherit/cito_matched"]))
    settings=draft()
    assert set(settings["models"])=={"MAXNET","ANN","DNN"}
    settings.update(importance_reps=0,workers=1,tune=True,bigboss_options=True,reference_options=False,prevalence=.6,weights="balanced",
        search={"MAXNET":{"axes":{"maxnet_iterations":[50,100]},"budget":2,"folds":3},
                "ANN":{"axes":{"learning_rate":[.005,.01],"batch":[8,16]},"budget":4,"folds":3},
                "DNN":{"axes":{"epochs":[20,40]},"budget":2,"folds":3}})
    draft(settings)
    prior=draft()
    assert prior["bigboss_options"] and prior["tune"]
    hit(l("#package-reference"))
    dialog=l("dialog[open]")
    for text in ["等权","Bigboss","glmnet","nnet","cito","调参"]:expect(dialog).to_contain_text(text)
    hit(dialog.locator("footer [data-dismiss]"))
    expect(dialog).to_have_count(0)
    assert prior==draft() and not sent
    a.step("cancel-did-not-change",True)
    hit(l("#package-reference"))
    hit(dialog.locator("button[type=submit]"))
    expect(dialog).to_have_count(0)
    after=draft()
    expected=copy.deepcopy(prior)
    expected.update(weights="uniform",prevalence=None,reference_options=True,bigboss_options=False,tune=False,dnn_recipe="cito_matched")
    expected["parameters"].update(maxnet_solver="glmnet",maxnet_features="auto",maxnet_penalty=1,ann_optimizer="nnet",ann_units=6,decay=.05,epochs=300)
    assert after==expected,[k for k,v in expected.items() if after.get(k)!=v]
    assert not sent
    a.step("confirmed",dict(weights=after["weights"],bigboss=after["bigboss_options"],reference=after["reference_options"],
                          recipe=after["dnn_recipe"],preserved_search=after["search"],automatic_submissions=len(sent)))
    field("tune").check()
    expect(l("#main")).to_contain_text("当前求解器不支持")
    for key in ("MAXNET.maxnet_iterations","ANN.learning_rate","ANN.batch","DNN.epochs"):
        expect(l("#main")).to_contain_text(key)
    hit(l("#train"))
    expect(l("#problem")).to_contain_text("调参轴")
    assert not sent
    field("tune").uncheck()
    assert after==draft()
    a.step("prohibited-axes",True)
    q.measure("preset")
    record=q.do(lambda:hit(l("#save")),"/api/projects")
    assert len(sent)==1 and sent[0]["path"]=="/api/projects" and len(sent[0]["search"])==3
    expect(l("#dirty")).to_have_text("已保存")
    stored=a.get("/api/projects/"+record["id"])
    assert stored["project"]["search"]==after["search"]
    nav("projects")
    hit(l(f'#list [data-act=open][data-id="{record["id"]}"]'))
    expect(l("#dirty")).to_have_text("已保存")
    nav("models")
    expanded=draft()
    assert expanded["parameters"]["maxnet_solver"]=="glmnet" and expanded["parameters"]["ann_optimizer"]=="nnet"
    assert expanded["dnn_recipe"]=="cito_matched" and not expanded["tune"] and expanded["reference_options"]
    a.step("stored-version",record["id"])
    if touch:
        a.step("touch-only",True)
        return
    job=q.do(lambda:hit(l("#train")),"/api/runs")
    assert len(sent)==2 and sent[-1]["path"]=="/api/runs" and not sent[-1]["tune"] and not sent[-1]["search"]
    rid=job["id"]
    a.data["manual_run"]=rid
    a.save()
    a.wait(rid,"train")
    s=a.summary(rid)
    e=s["execution"]
    assert e["native_jobs"]==18 and e["serial_maxent_jobs"]==0 and e["workers_requested"]==1,e
    expect(l("#solver-report")).to_be_visible(timeout=30000)
    for name in ["nnet","glmnet","cito","80","32"]:expect(l("#solver-report")).to_contain_text(name)
    report=l("#solver-report")
    grids={}
    for name in ("nnet","glmnet"):
        panel=report.locator("details").filter(has=report.page.locator("summary").filter(has_text=name))
        hit(panel.locator("summary"))
        rows=panel.locator("tbody tr").evaluate_all("rs=>rs.map(x=>[...x.cells].map(c=>c.textContent.trim()))")
        assert len(rows)==6
        part="ANN" if name=="nnet" else "MAXNET"
        info=s["metrics"][part]
        values=[*info["folds"],info]
        for row,source in zip(rows,values):
            d=source["nnet" if name=="nnet" else "convergence"]
            if name=="nnet":
                assert int(row[1])==d["steps"] and int(row[2])==d["limit"]==300
            else:
                assert int(row[1])==d["path_levels"] and int(row[2])==d["iterations"] and int(row[3])==d["limit"]==100000
                assert float(row[4])==d["tolerance"]==1e-7
            assert row[-1]==("已收敛" if d["converged"] else "未达停止条件")
        grids[name]=rows
    assert s["metrics"]["DNN"]["effective_settings"]["strategy"]=="cito_matched"
    assert a.get("/api/projects/"+record["id"])==stored
    assert not a.get("/api/runs/"+rid+"/config")["project"].get("search")
    payload=a.get("/api/runs/"+rid+"/archive",raw=True)
    with zipfile.ZipFile(io.BytesIO(payload)) as bundle:
        assert bundle.testzip() is None
        fits=read_csv(bundle.read("fitted_models.csv"))
        samples=read_csv(bundle.read("samples.csv"))
        assert len(fits)==18 and len(samples)==1234
        for algo in ("ANN","MAXNET","DNN"):
            assert len([f for f in fits if f["model"]==algo])==6
            assert all(0<=float(r[f"{k}_{algo}"])<=1 for r in samples for k in ("oof","full"))
    q.measure("solver-report")
    a.step("actual-fits",dict(run_id=rid,workers=e["workers_requested"],fits=len(fits),valid_values=6*len(samples),
                              solver_report=grids,archive_sha256=sha(payload),warnings=len(s["warnings"])))
check(exercise,"reference-solvers",(390,844) if touch else (1440,920),touch)
