"""Use an old-format density project without a boundary key, switch only that key, and turn density off."""
from ui7 import *

def exercise(q):
    a,l,p=q.a,q.l,q.p
    existing=ROOT/"choice026/boundary"
    old=json.loads((existing/"case.json").read_text())
    assert old["aoa_options"]=={"density":True}
    def upload(name):
        data=(existing/name).read_bytes()
        return a.request("PUT","/api/upload",data,batch=a.case,name=name)["path"]
    old["observations"]=upload("input.csv")
    old["scenarios"]={"novel":[upload("new.csv")]}
    label=a.case+"-边界"
    saved=a.request("POST","/api/projects",{"name":label,"project":old})
    a.step("old-format",dict(id=saved["id"],input=old["aoa_options"],stored=saved["project"].get("aoa_options")))
    def open_saved(obj):
        q.nav("projects",True)
        btn=l('#list [data-act=open][data-id="'+obj["id"]+'"]')
        if not btn.count():
            l("[data-act=refresh]").first.tap()
        expect(btn).to_be_visible()
        btn.tap()
        expect(l("#project-name")).to_have_value(obj["name"])
        q.nav("models",True)
        l("#aoa-options").tap()
    open_saved(saved)
    density=l("dialog[open] input[name=density]")
    dropdown=l("#lpd-boundary")
    expect(density).to_be_checked()
    expect(dropdown).to_have_value("inclusive")
    p.keyboard.press("Escape")
    def run(tag):
        item=q.do(l("#train").click,"/api/runs")
        rid=item["id"]
        a.data.setdefault("runs",{})[tag]=rid
        a.save()
        a.wait(rid,"train")
        actual=a.get("/api/runs/"+rid+"/config")["project"]
        info=json.loads(a.file(rid,"aoa.json"))
        data=read_csv(a.file(rid,"novel/predictions.csv"))
        expect(l("#aoa-summary")).to_be_visible(timeout=16000)
        assert info["threshold"]==0
        assert [float(r["AOA"]) for r in data]==[1,1,0]
        if tag!="off":
            assert info["lpd_boundary"]==tag and info["lpd_radius"]==0
            expect(l("#lpd-result")).to_be_visible()
            text=l("#lpd-result").inner_text()
            expected=[40,40,0] if tag=="inclusive" else [0,0,0]
            assert [int(r["LPD"]) for r in data]==expected
            assert ("<=" in text or "≤" in text or "包含" in text or "含边界" in text or "等于" in text) if tag=="inclusive" else ("严格" in text or "<" in text)
        else:
            assert "LPD" not in data[0] and not info["density"]
            assert not (actual.get("aoa_options") or {}).get("lpd_boundary")
            text="off"
        q.measure("result-"+tag)
        a.step(tag,dict(id=rid,parameters=actual.get("aoa_options"),label=text,rows=data))
        l("#back-draft").tap()
        expect(l("#aoa-options")).to_be_visible()
        return actual
    original=run("inclusive")
    l("#aoa-options").tap()
    q.measure("select-strict")
    dropdown.select_option(value="strict")
    l("dialog[open] button[type=submit]").tap()
    strict=q.do(l("#save").click,"/api/projects")
    assert strict["project"]["aoa_options"]["lpd_boundary"]=="strict"
    open_saved(strict)
    expect(dropdown).to_have_value("strict")
    p.keyboard.press("Escape")
    changed=run("strict")
    assert {k:v for k,v in original.items() if k!="aoa_options"}=={k:v for k,v in changed.items() if k!="aoa_options"}
    l("#aoa-options").tap()
    density.uncheck()
    assert not dropdown.is_visible() or dropdown.is_disabled()
    l("dialog[open] button[type=submit]").tap()
    with p.expect_response(lambda r:r.request.method=="POST" and urlsplit(r.url).path=="/api/projects") as pending:
        l("#save").tap()
    response=pending.value
    sent=response.request.post_data_json["project"]
    assert response.ok and "lpd_boundary" not in (sent.get("aoa_options") or {})
    off=response.json()
    open_saved(off)
    expect(density).not_to_be_checked()
    p.keyboard.press("Escape")
    run("off")
    q.nav("history",True)
    rid=a.data["runs"]["strict"]
    l(f'#list [data-act=run][data-id="{rid}"]').tap()
    expect(l("#lpd-result")).to_be_visible()
    assert l("#lpd-result").inner_text()==a.data["steps"]["strict"]["label"]
    a.step("history",rid)
check(exercise,"lpd-phone",(390,844),True)
