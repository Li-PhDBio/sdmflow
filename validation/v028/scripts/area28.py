"""Persist drawn geometry, restore it, adopt a derived area and download signed inputs."""
from ui7_classic import *
import zipfile
def exercise(q):
    a,l,p=q.a,q.l,q.p
    old=q.do(l("#example").click,"/api/example")["project"]
    q.enter_name(a.case+"-边界")
    l("#area-open").click()
    l("#area-method").select_option(value="polygon")
    shape={"type":"Polygon","coordinates":[[[13,47.5],[14.4,47.5],[14.4,48.8],[13,48.8],[13,47.5]]]}
    l("#shape-file").set_input_files(dict(name="test.geojson",mimeType="application/geo+json",buffer=json.dumps(shape).encode()))
    expect(l("#shape-vertex option")).to_have_count(4)
    l("#area-save").click()
    expect(l("dialog[open]")).to_have_count(0)
    saved=q.do(l("#save").click,"/api/projects")
    original=a.get("/api/projects/"+saved["id"])
    assert original["editor"]["method"]=="polygon" and not original["project"].get("mask")
    q.nav("workflow")
    expect(l("#workflow-panel")).to_contain_text("已有草图")
    q.nav("projects")
    l(f'#list [data-act=open][data-id="{saved["id"]}"]').click()
    l("#area-open").click()
    expect(l("#area-method")).to_have_value("polygon")
    expect(l("#shape-vertex option")).to_have_count(4)
    with p.expect_download() as got:l("#shape-export").click()
    geometry=json.loads(got.value.path().read_text(encoding="utf-8-sig"))
    a.step("restored",dict(id=saved["id"],geometry=geometry))
    s=q.do(l("#area-preview").click,"/api/areas")
    assert s["accepted_rows"]==197 and s["included_cells"]==3945
    l("#area-apply").click()
    expect(l("#area-undo")).to_be_visible()
    doc=q.do(l("#save").click,"/api/projects")
    mask=doc["project"]["mask"]
    assert mask==s["files"]["mask"] and doc["project"]["observations"]==s["files"]["accepted"]
    q.nav("workflow")
    with p.expect_download(timeout=20000) as archive:
        l('[data-act=area-archive]').click()
    with zipfile.ZipFile(archive.value.path()) as z:
        assert z.testzip() is None
        m=json.loads(z.read("stage-manifest.json"))
        assert m["stage"]=="area" and m["source"]==mask
        expected={Path(path).name:path for path in s["files"].values()}
        assert set(z.namelist())==set(expected)|{"stage-manifest.json"}
        for f in m["files"]:
            payload=z.read(f["path"])
            assert len(payload)==f["bytes"] and sha(payload)==f["sha256"] and payload==a.get("/api/derived/file",path_arg=expected[f["path"]],raw=True)
        a.step("archive",m)
    assert a.get("/api/derived/archive",path_arg=mask,error=True,auth=False)["http_status"]==401
    assert a.get("/api/projects/"+saved["id"])==original
    a.step("adopted",dict(mask=mask,first=saved["id"],second=doc["id"]))
check(exercise,"area28",(1366,850))
