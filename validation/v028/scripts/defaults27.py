"""Fresh versus historical settings through authenticated Chromium and real server version records."""
from ui7 import *
import copy
mobile=os.environ.get("TOUCH_QA")=="1"

def verify(q):
    a,l,p=q.a,q.l,q.p
    def nav(name):q.nav(name,mobile)
    def hit(btn):btn.tap() if mobile else btn.click()
    def field(name):return l('[data-field="parameters.'+name+'"]')
    def state():
        return [int(field("maxnet_iterations").input_value()), field("maxnet_restart").is_checked()]
    def verify_state(target,tag):
        expect(field("maxnet_iterations")).to_have_count(1)
        value=state()
        assert value==target,(tag,value,target)
        assert field("maxnet_solver").input_value()=="native" and field("ann_optimizer").input_value()=="adam"
        a.step(tag,value)
    def project_params(project):
        d=project["parameters"]
        return [d.get("maxnet_iterations",600),d.get("maxnet_restart",False)]
    def confirm_replacement():
        dialog=l("dialog[open]")
        expect(dialog).to_contain_text("替换")
        hit(dialog.locator("button[type=submit]"))
        expect(dialog).to_have_count(0)
    def raw_edit(data):
        hit(l("#main button[data-act=raw]").first)
        box=l("dialog[open] textarea[name=data]")
        box.fill(json.dumps(data))
        hit(l("dialog[open] button[type=submit]"))
        expect(l("dialog[open]")).to_have_count(0)
    def project_open(record):
        nav("projects")
        item=l(f'#list button[data-act=open][data-id="{record["id"]}"]')
        if not item.count():hit(l("#main button[data-act=refresh]").first)
        expect(item).to_be_visible(timeout=15000)
        hit(item)
        expect(l("#project-name")).to_have_value(record["name"])
        expect(l("#dirty")).to_have_text("已保存")
        nav("models")
    sent=[]
    def capture(req):
        if req.method=="POST" and urlsplit(req.url).path=="/api/projects": sent.append(req.post_data_json["project"]["parameters"])
    p.on("request",capture)
    def save():
        r=q.do(lambda:hit(l("#save")),"/api/projects")
        expect(l("#dirty")).to_have_text("已保存")
        last=sent[-1]
        assert [last["maxnet_iterations"],last["maxnet_restart"]]==project_params(r["project"])
        return r
    fresh=[5000,True]
    defaults=a.get("/api/bootstrap")["defaults"]
    assert project_params(defaults)==fresh
    nav("models")
    verify_state(fresh,"login-draft")
    nav("home")
    hit(l("#new"))
    expect(l("#prepare")).to_be_visible()
    nav("models")
    verify_state(fresh,"new-empty")
    raw_edit(dict(models=["GLM"],parameters=dict(maxnet_iterations=113,maxnet_restart=False)))
    assert state()==[113,False]
    nav("projects")
    hit(l("#main button[data-act=new]").first)
    confirm_replacement()
    expect(l("#prepare")).to_be_visible()
    nav("models")
    verify_state(fresh,"reset-edited")
    nav("home")
    hit(l("[data-act=import]").first)
    with p.expect_response(lambda r:urlsplit(r.url).path=="/api/upload" and r.request.method=="PUT") as posted:
        l("#upload").set_input_files(dict(name="测试数据.csv",mimeType="text/csv",buffer=MISSING))
    assert posted.value.ok
    expect(l("#files-confirm")).to_be_enabled()
    hit(l("#files-confirm"))
    expect(l("#preview")).to_be_visible()
    nav("models")
    verify_state(fresh,"new-from-upload")
    uploaded=save()
    assert project_params(uploaded["project"])==fresh
    project_open(uploaded)
    verify_state(fresh,"uploaded-reopened")
    nav("home")
    sample=q.do(lambda:hit(l("#example")),"/api/example")["project"]
    assert project_params(sample)==fresh
    nav("models")
    verify_state(fresh,"example")
    q.enter_name(a.case+"-示例")
    saved=save()
    project_open(saved)
    verify_state(fresh,"example-reopened")
    expected=[
        ("omitted",None,[600,False]),
        ("empty",{},[600,False]),
        ("iterations-only",{"maxnet_iterations":8000},[8000,False]),
        ("restart-only",{"maxnet_restart":True},[600,True]),
        ("explicit-old",{"maxnet_iterations":600,"maxnet_restart":False},[600,False]),
        ("explicit-new",{"maxnet_iterations":5000,"maxnet_restart":True},[5000,True]),
        ("explicit-mixed",{"maxnet_iterations":5000,"maxnet_restart":False},[5000,False])]
    for key,fields,wanted in expected:
        data=copy.deepcopy(sample)
        data.pop("parameters",None)
        if fields is not None:data["parameters"]=fields
        name=a.case+"-"+key
        doc=a.request("POST","/api/projects",dict(name=name,project=data))
        prior=a.get("/api/projects/"+doc["id"])
        project_open(doc)
        verify_state(wanted,key)
        q.enter_name(name+"-副本")
        restored=save()
        assert restored["id"]!=doc["id"] and project_params(restored["project"])==wanted
        assert a.get("/api/projects/"+doc["id"])==prior
        project_open(restored)
        verify_state(wanted,key+"-reopen")
        raw_edit(data)
        verify_state(wanted,key+"-json")
        edited=save()
        assert project_params(edited["project"])==wanted
    assert not any(row["path"]=="/api/runs" and row["method"]=="POST" for row in a.data["calls"])
    a.step("unchanged-history",{"versions":len(expected),"auto_runs":0,"submitted_pairs":[[d["maxnet_iterations"],d["maxnet_restart"]] for d in sent]})
check(verify,"defaults27",(390,844) if mobile else (1440,920),mobile)
