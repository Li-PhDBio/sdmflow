"""Touch-only workflow, public data picker and narrow viewport."""
from ui_support import *

def mobile(q):
    a,l=q.a,q.l
    q.measure("home")
    q.do(l("#example").tap,"/api/example")
    expect(l("#prepare")).to_be_visible()
    q.measure("data")
    for key,folders,files in [("observations",["data","data/冷杉"],["observations.csv"]),
                              ("layers",["data","data/冷杉","data/冷杉/climate"],["bio01.tif","bio07.tif","bio12.tif"])]:
        l("#pick-"+key).tap()
        expect(l("#files-confirm")).to_be_visible()
        q.measure("picker-"+key)
        l("dialog[open] [data-clear]").tap()
        for d in folders:
            l(f'dialog[open] .file-list [data-directory="{d}"]').tap()
        for f in files:
            item=l("dialog[open] label.file-line").filter(has_text=f)
            item.tap()
            expect(item.locator("input")).to_be_checked()
        l("#files-confirm").tap()
        expect(l("dialog[open]")).to_have_count(0)
        a.step("picked-"+key,files)
    preview=q.do(l("#preview").tap,"/api/preview","GET")
    assert preview["rows"]
    a.step("preview",dict(rows=len(preview["rows"]),truncated=preview["truncated"]))
    q.measure("preview")
    q.enter_name(a.case+"-只读")
    snapshot=q.do(l("#save").tap,"/api/projects")
    assert snapshot["project"]["observations"]=="data/冷杉/observations.csv"
    assert set(snapshot["project"]["layers"])=={f"data/冷杉/climate/bio{k}.tif" for k in ("01","07","12")}
    expect(l("#dirty")).to_have_text("已保存")
    a.step("save",snapshot["id"])
    q.do(l("#prepare").tap,"/api/runs")
    expect(l("#main")).to_contain_text("分折核查通过",timeout=20000)
    q.measure("review")
    a.step("check",True)
    for name in ("sampling","projection","models"):
        q.nav(name,True)
    expect(l("#train")).to_be_enabled()
    job=q.do(l("#train").tap,"/api/runs")
    expect(l("#map img")).to_have_attribute("src",re.compile("^data:image/png"),timeout=30000)
    q.measure("map")
    l(".map-stage").tap()
    expect(l("#probe")).to_contain_text("经度",timeout=10000)
    a.step("touch-probe",l("#probe").inner_text())
    for name in ("projects","history"):
        q.nav(name,True)
    l(f'#list [data-act="run"][data-id="{job["id"]}"]').tap()
    expect(l("#map img")).to_have_attribute("src",re.compile("^data:image/png"),timeout=12000)
    a.step("history-reopen",job["id"])
    q.p.set_viewport_size(dict(width=320,height=700))
    q.measure("320-map")
    q.nav("data",True)
    q.measure("320-data")
    q.nav("home",True)
    q.measure("320-home")
check(mobile,"phone",(390,844),True)
