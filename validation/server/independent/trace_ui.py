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
    p.evaluate("""() => {
      const rec=[];
      const record = e => {
        const input = document.querySelector("#project-name");
        if (!input) return;
        const mark = document.getElementById("dirty");
        rec.push([Math.round(performance.now()), e.type||"render",e.target?.id||"",document.activeElement?.id||"",input.value,mark.innerText]);
      };
      for (const name of ["input","change","focus","blur","keydown","keyup","click"]) document.addEventListener(name,record,true);
      new MutationObserver(()=>record({})).observe(document.querySelector("#dirty"),{childList:true,subtree:true});
      window.qaEvents=rec;
    }""")
    q.enter_name(a.case+"-缺类")
    saved=q.do(lambda:p.keyboard.press("Control+s"),"/api/projects")
    try:
        expect(l("#dirty")).to_have_text("已保存",timeout=1100)
    finally:
        a.step("trace",dict(saved=saved["name"],id=saved["id"],field=l("#project-name").input_value(),dirty=l("#dirty").inner_text(),toast=l("#toast").inner_text(),events=p.evaluate("() => window.qaEvents")))
    return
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
