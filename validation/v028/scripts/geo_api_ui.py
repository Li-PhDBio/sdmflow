"""Use the geographic dialogs; keep the approved inputs and the previous draft separately verifiable."""
from ui7 import *
def exercise(q):
    l,p,a=q.l,q.p,q.a
    source=q.do(l("#example").click,"/api/example")["project"]
    q.enter_name(a.case+"-区域")
    l("#area-open").click()
    l("#area-method").select_option(value="bbox")
    for k,v in dict(west=13,south=47.5,east=14.4,north=48.8).items():
        l(f'#area-bounds input[name={k}]').fill(str(v))
    summary=q.do(l("#area-preview").click,"/api/areas")
    expect(l("#area-apply")).to_be_visible()
    assert summary["accepted_rows"]+summary["excluded_rows"]==234
    assert 0<summary["accepted_rows"]<234 and 1000<summary["included_cells"]<5176
    assert summary["grid"]["width"]==150 and summary["grid"]["height"]==120
    a.step("bbox",summary)
    item=summary["files"]["accepted"]
    target=Path('accepted.csv')
    payload=a.get('/api/derived/file',path_arg=item,raw=True)
    target.write_bytes(payload)
    mask=a.get('/api/derived/file',path_arg=summary['files']['mask'],raw=True)
    Path("area.tif").write_bytes(mask)
    a.step("download-via-http",dict(csv_bytes=len(payload),mask_bytes=len(mask)))
    actual=read_csv(target.read_bytes())
    assert len(actual)==summary["accepted_rows"]
    assert all(12.99<=float(r["longitude"])<=14.41 and 47.49<=float(r["latitude"])<=48.81 for r in actual)
    l("#area-apply").click()
    expect(l("#area-undo")).to_be_visible()
    saved=q.do(l("#save").click,"/api/projects")["project"]
    assert saved["observations"]==item and saved["mask"]==summary["files"]["mask"]
    selected=q.do(l("#prepare").click,"/api/runs")
    expect(l("#main")).to_contain_text("分折核查通过",timeout=22000)
    s=a.summary(selected["id"])
    assert s["presences"]==len(actual)
    a.step("applied",dict(accepted=len(actual),records=s["records"],run=selected["id"]))
    l("#back-draft").click()
    l("#area-undo").click()
    reset=q.do(l("#save").click,"/api/projects")["project"]
    assert not reset.get("mask") and reset["observations"]==source["observations"]
    a.step("undo-area",True)
    l("#area-open").click()
    with p.expect_response(lambda r:urlsplit(r.url).path=="/api/landscape",timeout=15000) as land:
        l("#area-method").select_option(value="polygon")
    initial=land.value.json()
    expect(l("#draw-map")).to_be_visible()
    shape={"type":"Polygon","coordinates":[[[13,47.5],[14.4,47.5],[14.4,48.8],[13,48.8],[13,47.5]]]}
    l("#shape-file").set_input_files(dict(name="rectangle.geojson",mimeType="application/geo+json",buffer=json.dumps(shape).encode()))
    expect(l("#shape-vertex option")).to_have_count(4)
    polygon=q.do(l("#area-preview").click,"/api/areas")
    assert all(polygon[k]==summary[k] for k in ("accepted_rows","included_cells","excluded_rows"))
    a.step("polygon",dict(same_as_bbox=True,landscape_fields=list(initial),rows=polygon["accepted_rows"]))
    p.keyboard.press("Escape")
    expect(l("dialog[open]").last).to_contain_text("保留本次区域编辑")
    l("dialog[open]").last.locator("button[type=submit]").click()
    expect(l("dialog[open]")).to_have_count(0)
    q.nav("sampling")
    l("#range-estimate").click()
    first=q.do(l("#range-preview").click,"/api/spatial-range")
    expect(l("#range-result")).not_to_be_empty()
    a.step("variogram",first)
    expected=first["suggested_block_km"]
    if expected is not None:
        l("#range-apply").click()
        expect(l('select[data-field=cv]')).to_have_value("grid")
        assert abs(float(l('input[data-field=cv_block_km]').input_value())-expected)<1e-8
        l("#range-undo").click()
        expect(l('select[data-field=cv]')).to_have_value("kfold")
        a.step("range-undo",True)
    else:
        expect(l("#range-apply")).to_be_hidden()
        p.keyboard.press("Escape")
check(exercise,"geography",(1440,920))
