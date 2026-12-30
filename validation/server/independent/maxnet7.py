"""Exercise native MAXNET controls and the joint search fixture without selecting Java MAXENT."""
from ui7 import *
import zipfile
def exercise(q):
    a,l,p=q.a,q.l,q.p
    q.do(l("#example").click,"/api/example")
    q.enter_name(a.case+"-原生")
    q.nav("models")
    for model in ("MAXNET","GLM","SRE"):
        ctrl=l(f'#main input[type=checkbox][value="{model}"]').first
        ctrl.set_checked(model=="MAXNET")
    assert not l('#main input[value="MAXENT"]').first.is_checked()
    l('[data-field="importance_reps"]').fill("0")
    def option(name):return l(f'[data-field="parameters.maxnet_{name}"]')
    def expand():
        if not option("iterations").is_visible():
            l("details summary").filter(has_text="算法参数与响应曲线").first.click()
    expand()
    trial=option("iterations")
    restart=option("restart")
    features=option("features")
    expect(trial).to_have_value("600")
    expect(features).to_have_value("auto")
    expect(restart).not_to_be_checked()
    a.step("defaults",dict(limit=trial.input_value(),features=features.input_value(),restart=restart.is_checked()))
    requests=[]
    p.on("request",lambda r:requests.append(r.post_data_json) if r.method=="POST" and urlsplit(r.url).path=="/api/projects" else None)
    invalid={}
    for v in ("49","50.5","20001"):
        trial.fill(v)
        invalid[v]=trial.evaluate("el => !el.validity.valid")
        l("#save").click()
        assert invalid[v] and not requests,invalid
    trial.fill("20000")
    assert trial.evaluate("el => el.validity.valid")
    trial.fill("50")
    restart.check()
    features.select_option(value="L")
    features.select_option(value="LQ")
    a.step("integer-bounds",dict(rejected=invalid,accepted=[50,20000]))
    l('input[data-field="tune"]').check()
    expect(l("#search-example")).to_contain_text("MAXNET")
    l("#search-example").click()
    settings=q.do(l("#save").click,"/api/projects")
    cfg=settings["project"]
    wanted={"axes":{"maxnet_features":["L","LQ"],"maxnet_penalty":[1,2]},"folds":3,"budget":4}
    assert cfg["models"]==["MAXNET"] and cfg["tune"] and cfg["importance_reps"]==0
    assert cfg["search"]["MAXNET"]==wanted,cfg["search"]
    for k,v in (("maxnet_iterations",50),("maxnet_restart",True),("maxnet_features","LQ")):
        assert cfg["parameters"][k]==v,(k,cfg["parameters"])
    a.step("joint-search",dict(search=cfg["search"],algorithm=cfg["models"],project_id=settings["id"]))
    row=q.do(l("#train").click,"/api/runs")
    rid=row["id"]
    a.data["train_id"]=rid
    a.save()
    a.wait(rid,"train")
    expect(l("#map img")).to_have_attribute("src",re.compile("^data:image/png"),timeout=20000)
    s=a.summary(rid)
    assert "MAXNET" in s["metrics"] and "MAXENT" not in s["metrics"]
    zipdata=a.get("/api/runs/"+rid+"/archive",raw=True)
    with zipfile.ZipFile(io.BytesIO(zipdata)) as z:
        assert z.testzip() is None
        path=min([k for k in z.namelist() if k.endswith("project.json")],key=len)
        restored=json.loads(z.read(path))
        assert restored["parameters"]["maxnet_restart"] is True
        assert restored["parameters"]["maxnet_iterations"]==50
        assert restored["parameters"]["maxnet_features"]=="LQ"
        assert restored["search"]["MAXNET"]==wanted
        assert restored["models"]==["MAXNET"]
        fits=read_csv(z.read(path[:-len("project.json")]+"fitted_models.csv"))
        assert len(fits)==6 and all(r["model"]=="MAXNET" for r in fits)
    a.step("archive",dict(bytes=len(zipdata),sha=sha(zipdata),fits=len(fits),warnings=len(s["warnings"]),selected=[r.get("selected_parameter") for r in fits]))
check(exercise,"maxnet7",(1440,920))
