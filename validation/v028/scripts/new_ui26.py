"""Drive each new workflow in a separate Chromium context. Read back accepted configuration and data."""
from ui7 import *
mode=sys.argv.pop(1)
fixture=Path(sys.argv.pop(1)).resolve()
source=json.loads((fixture/"checks.json").read_text())
assert fixture.parent==ROOT and source["base"]==BASE
scenarios=source["steps"]["fixture"]
def exercise(q):
    a,l,p=q.a,q.l,q.p
    sample=q.do(l("#example").click,"/api/example")["project"]
    expect(l("#prepare")).to_be_visible()
    q.enter_name(a.case+"-核验")
    def fill(name,v):
        l(f'dialog[open] [name="{name}"]').fill(str(v))
    def accept():
        l("dialog[open] button[type=submit]").click()
        expect(l("dialog[open]")).to_have_count(0)
    def raw(changes):
        l("[data-act=raw]").first.click()
        box=l('dialog[open] textarea[name=data]')
        expect(box).to_be_visible()
        obj=json.loads(box.input_value())
        obj.update(changes)
        box.fill(json.dumps(obj))
        accept()
    def preview(key,expected,which=None):
        if which is not None:
            el=l("#preview-"+key+"-file")
            opts=el.locator("option").all_text_contents()
            idx=next(i for i,n in enumerate(opts) if which in n)
            el.select_option(index=idx)
        with p.expect_response(lambda r:urlsplit(r.url).path.endswith("/table"),timeout=12000) as request:
            l("#preview-"+key).click()
        res=request.value
        assert res.ok and len(res.json()["rows"])>0,res.status
        expect(l("dialog[open] table")).to_be_visible()
        expect(l("dialog[open]")).to_contain_text(expected)
        if which:expect(l("dialog[open]")).to_contain_text(which)
        a.step("preview-"+key,dict(expected=expected,rows=l("dialog[open] table tbody tr").count(),file=which))
        p.keyboard.press("Escape")
        expect(l("dialog[open]")).to_have_count(0)
    def train():
        saved=q.do(l("#save").click,"/api/projects")["project"]
        job=q.do(l("#train").click,"/api/runs")
        a.data["train_id"]=job["id"]
        a.save()
        a.wait(job["id"],"train")
        summary=a.summary(job["id"])
        actual=a.get("/api/runs/"+job["id"]+"/config")["project"]
        expect(l("#map img")).to_have_attribute("src",re.compile("^data:image/png"),timeout=25000)
        a.step("trained",dict(sample=summary["records"],presences=summary["presences"],nfiles=len(summary["files"])))
        return saved,actual,summary,job["id"]
    if mode=="sample":
        q.nav("sampling")
        l("#screen-open").click()
        fill("max_correlation",0)
        l("dialog[open] button[type=submit]").click()
        expect(l("dialog[open] .inline-error")).to_contain_text("阈值")
        fill("max_correlation",.6);fill("max_vif",4)
        l('dialog[open] input[name=protect][value=bio01]').check()
        accept()
        l("#env-filter-open").click()
        l('dialog[open] input[name=variable][value=bio01]').check()
        fill("width-0",.1);fill("origin-0",0)
        accept()
        l("details summary").filter(has_text="调查强度加权").first.click()
        l("#pick-bias_layer").click()
        with p.expect_response(lambda r:urlsplit(r.url).path=="/api/upload" and r.request.method=="PUT") as up:
            l("#upload").set_input_files(str(fixture/"intensity.tif"))
        from urllib.parse import parse_qs
        assert up.value.ok and up.value.status==200
        request=parse_qs(urlsplit(up.value.url).query)
        path="uploads/"+request["batch"][0]+"/"+request["name"][0]
        assert request["name"]==["intensity.tif"]
        expect(l("dialog[open] .selection")).to_contain_text("intensity.tif")
        l("#files-confirm").click()
        expect(l("dialog[open]")).to_have_count(0)
        q.nav("models")
        saved,actual,summary,rid=train()
        for param in ("env_filter","screen","bias_layer"):
            assert actual[param]==saved[param],param
        assert saved["bias_layer"]==path and saved["screen"]["protect"]==["bio01"] and saved["env_filter"][0]["width"]==.1
        assert summary["presences"]==60 and summary["records"]==1060
        preview("selection","variable_selection.csv")
        preview("bias","bias.csv")
    elif mode=="aoa":
        q.nav("models")
        l('input[data-field=aoa]').check()
        l("#aoa-options").click()
        fill("pair_sample",9999)
        l('dialog[open] button[type=submit]').click()
        expect(l("dialog[open] .inline-error")).to_contain_text("整数")
        fill("pair_sample",10000)
        l('dialog[open] input[name=density]').check()
        accept()
        saved,actual,summary,rid=train()
        assert actual["aoa"] and actual["aoa_options"]["density"] and actual["aoa_options"]["pair_sample"]==10000
        expect(l("#aoa-summary")).to_contain_text("4,908")
        expect(l("#aoa-summary")).to_contain_text("10,000")
        l("#aoa-summary summary").click()
        expect(l("#aoa-summary")).to_contain_text("最大 LPD")
        opts=l("#layer option").all_text_contents()
        idx=next(i for i,v in enumerate(opts) if "LPD" in v)
        l("#layer").select_option(index=idx)
        expect(l("#map img")).to_have_attribute("alt",re.compile("LPD"))
        l(".map-stage").press("ArrowRight")
        expect(l("#probe")).to_contain_text("经度")
        a.step("LPD",l("#probe").inner_text())
    elif mode=="climate":
        raw(dict(scenarios={"BaseCase":sample["layers"],"WarmCase":[scenarios["warm"],*sample["layers"][1:]]}))
        q.nav("projection")
        l("#climate-add").click()
        for n,k in (("name","测试比较"),("period","2041-2060"),("pathway","test-only"),("gcm-0","A"),("gcm-1","A")):
            fill(n,k)
        for key in ("BaseCase","WarmCase"):l(f'dialog[open] input[name=scenario][value={key}]').check()
        l('dialog[open] button[type=submit]').click()
        expect(l("dialog[open] .inline-error")).to_contain_text("不同")
        fill("gcm-1","B")
        accept()
        saved,actual,summary,rid=train()
        assert actual["climate_groups"]==saved["climate_groups"]
        assert set(actual["climate_groups"][0]["scenarios"].values())=={"BaseCase","WarmCase"}
        preview("components","components.csv")
        assert sum("uncertainty" in x["name"] for x in summary["layers"])>=9
    elif mode=="select":
        q.nav("models")
        for model in ("MAXNET","GLM","SRE"):
            l(f'#main input[type=checkbox][value="{model}"]').first.set_checked(model=="MAXNET")
        l('input[data-field="tune"]').check()
        l("#maxnet-selection").click()
        l("dialog[open] select[name=criterion-0]").select_option(value="aicc")
        l("dialog[open] button[type=submit]").click()
        expect(l("dialog[open] .inline-error")).to_contain_text("AICc")
        l("dialog[open] select[name=criterion-0]").select_option(value="or10")
        fill("max_or10",1)
        l("dialog[open] input[name=retain]").check()
        accept()
        l("details summary").filter(has_text="算法参数与响应曲线").first.click()
        l('input[data-field="parameters.maxnet_iterations"]').fill("75")
        saved,actual,summary,rid=train()
        selection=actual["search"]["MAXNET"]["selection"]
        assert selection["order"]==["or10","auc","ncoef"] and selection["retain_candidates"]
        preview("candidates","candidates.csv","RUN3/")
        a.step("selection",selection)
    else:
        raise ValueError(mode)
check(exercise,"feature-"+mode,(1440,900))
