"""Read the published metadata table and follow the validation-only path."""
from ui_support import *
import math

def exercise(q):
    a,l,p=q.a,q.l,q.p
    example=q.do(l("#example").click,"/api/example")["project"]
    expect(l("#raster-check")).to_be_visible()
    l("#raster-check").click()
    expect(l("#raster-result")).to_contain_text("网格元数据一致")
    trs=l("#raster-result tbody tr")
    expect(trs).to_have_count(3)
    values=[]
    for i,filename in enumerate(example["layers"]):
        row=trs.nth(i)
        cells=row.locator("td").all_inner_texts()
        remote=a.get("/api/raster",path_arg=filename)
        assert Path(filename).stem in cells[0] and "EPSG:4326" in cells[1] and "150 × 120" in cells[1],cells
        assert remote["width"]==150 and remote["height"]==120 and remote["epsg"]==4326
        assert math.isclose(remote["dx"],1/60) and math.isclose(remote["dy"],1/60)
        assert all(abs(remote[k]-v)<1e-8 for k,v in dict(west=12.5,east=15,south=47,north=49).items())
        values.append(cells)
    q.measure("raster")
    l("dialog[open] button[type=submit]").click()
    expect(l("dialog[open]")).to_have_count(0)
    a.step("metadata",values)
    submissions=[]
    p.on("request",lambda r:submissions.append(r.post_data_json["kind"]) if r.method=="POST" and urlsplit(r.url).path=="/api/runs" else None)
    def jump(target):
        old=list(submissions)
        l("a[data-jump="+target+"]").click()
        expect(l("#"+target)).to_be_focused()
        assert submissions==old,submissions
        a.step("focus-"+target,True)
    q.nav("sampling")
    jump("prepare")
    q.nav("projection")
    jump("train")
    q.nav("models")
    l("#validate-only").check()
    expect(l("#train")).to_have_count(0)
    expect(l("#validate")).to_be_enabled()
    jump("validate")
    assert not submissions
    row=q.do(lambda:p.keyboard.press("Enter"),"/api/runs")
    assert row["kind"]=="validate" and submissions==["validate"]
    rid=row["id"]
    a.data["validate_id"]=rid
    a.save()
    expect(l("#validation-summary")).to_be_visible(timeout=30000)
    expect(l("#validation-summary")).to_contain_text("未重拟合全量模型")
    expect(l("#map")).to_have_count(0)
    expect(l("button[data-act='reuse']")).to_have_count(0)
    stats={item.locator("dt").inner_text():item.locator("dd").inner_text() for item in l("#validation-summary dl div").all()}
    for k,v in {"样本记录":1234,"留出记录":1234,"仅训练":0,"验证折数":5,"折拟合次数":10}.items():
        assert int(stats[k].replace(",",""))==v,stats
    summary=a.summary(rid)
    paths={v["path"] for v in summary["files"]}
    a.data["validation_files"]=sorted(paths)
    a.save()
    assert not summary.get("layers") and "models.json" not in paths and not any(p.endswith(".tif") for p in paths)
    assert len([k for k in paths if k.startswith("folds/") and k.endswith("/models.json")])==10
    a.step("validate-only-summary",stats)
    if "samples.csv" in paths:
        rows=read_csv(a.file(rid,"samples.csv"))
        assert len(rows)==1234 and all(not k.startswith("full_") for k in rows[0])
        a.step("validate-only-samples",list(rows[0]))
    l("[data-act=config]").first.click()
    dialog=l("dialog[open]")
    if dialog.count():
        dialog.locator("button[type=submit]").click()
    expect(l("#validate-only")).to_be_checked(timeout=12000)
    a.step("reopen-validation",rid)
check(exercise,"validateui",(1440,900))
