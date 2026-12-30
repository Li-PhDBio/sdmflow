"""Test keyboard navigation and the missing-class guard in the same live draft."""
from ui_support import *

def keyboard(q):
    a,l,p=q.a,q.l,q.p
    runs=[]
    def submit_watch(r):
        if r.request.method=="POST" and urlsplit(r.url).path=="/api/runs":
            runs.append(r.status)
    p.on("response",submit_watch)
    l("[data-act=import]").first.press("Enter")
    with p.expect_response(lambda r:urlsplit(r.url).path=="/api/upload" and r.request.method=="PUT") as request:
        l("#upload").set_input_files(dict(name="复核.csv",mimeType="text/csv",buffer=MISSING))
    response=request.value.json()
    expect(l("#files-confirm")).to_be_enabled()
    l("#files-confirm").press("Enter")
    expect(l("#prepare")).to_be_visible()
    l("[data-act=raw]").first.press("Enter")
    box=l("dialog[open] textarea[name=data]")
    expect(box).to_be_visible()
    box.fill(json.dumps(project_upload(response["path"]),ensure_ascii=False))
    l("dialog[open] button[type=submit]").press("Enter")
    expect(l("dialog[open]")).to_have_count(0)
    q.enter_name(a.case+"-缺类")
    saved=q.do(lambda:p.keyboard.press("Control+s"),"/api/projects")
    a.step("save-reply",dict(name=saved["name"],expected=a.case+"-缺类",current=l("#project-name").input_value(),focus=p.evaluate("() => document.activeElement.id"),label=l("#dirty").inner_text(),toast=l("#toast").inner_text(),js_errors=q.errors))
    if l("#dirty").inner_text()!="已保存":
        q.nav("projects")
        expect(l(f"""[data-act='open'][data-id='{saved["id"]}']""")).to_be_visible()
        a.step("save-listed",True)
        q.nav("data")
        a.step("dirty-after",dict(name=l("#project-name").input_value(),label=l("#dirty").inner_text()))
    assert saved["project"]["cv"]=="user" and saved["project"]["table_columns"]==["x"]
    a.step("shortcut-save",saved["id"])
    q.do(lambda:l("#prepare").press("Enter"),"/api/runs")
    expect(l("#main")).to_contain_text("分折需修正",timeout=20000)
    expect(l("#main")).to_contain_text("第 1 折")
    a.step("bad-fold-issue",True)
    disabled={}
    for i,tab in ((2,"sampling"),(3,"models"),(4,"projection"),(5,"results"),(1,"data")):
        p.keyboard.press(f"Alt+{i}")
        expect(l(f"#navigation [data-page='{tab}']")).to_have_attribute("aria-current","page")
        if tab in ("sampling","models","projection"):
            disabled[tab]=l("#train").is_disabled()
        q.measure(tab)
    l("#project-name").fill(a.case+"-仅修改名称")
    p.keyboard.press("Alt+3")
    expect(l("#train")).to_be_disabled()
    assert all(disabled.values()) and len(runs)==1,disabled
    a.step("disabled-training",disabled)
    p.keyboard.press("Alt+1")
    l("#pick-observations").press("Enter")
    expect(l("dialog[open]")).to_have_count(1)
    p.keyboard.press("Escape")
    expect(l("dialog[open]")).to_have_count(0)
    a.step("escape",dict(focus=p.evaluate("() => document.activeElement.id")))
    assert len(runs)==1
check(keyboard,"keyboard",(1280,768))
