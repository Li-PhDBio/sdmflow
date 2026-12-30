"""Follow the authenticated stage list from a real browser result and cross-check every exported byte."""
from ui7 import *
import zipfile
def exercise(q):
    a,l,p=q.a,q.l,q.p
    q.do(l("#example").click,"/api/example")
    q.enter_name(a.case+"-阶段")
    q.nav("sampling")
    l("#env-filter-open").click()
    l('dialog input[name=variable][value=bio01]').check()
    l("dialog [data-bin-mode]").first.select_option(value="bins")
    l("dialog input[name=bins-0]").fill("60")
    l("#env-keep").select_option(value="seeded")
    l("dialog input[name=env_seed]").fill("314")
    l("dialog[open] button[type=submit]").click()
    l("#screen-open").click()
    l("#screen-method").select_option(value="spearman")
    l('dialog input[name=max_correlation]').fill(".70")
    l('dialog input[name=protect][value=bio01]').check()
    l("dialog[open] button[type=submit]").click()
    job=q.do(l("#prepare").click,"/api/runs")
    a.wait(job["id"],"prepare")
    expect(l("#main")).to_contain_text("分折核查通过")
    q.nav("workflow")
    panel=l("#workflow-panel")
    expect(panel).to_contain_text("核查通过")
    expect(panel.locator(f'[data-act=run][data-id="{job["id"]}"]')).to_have_count(1)
    panel.locator("[data-act=workflow-validation]").click()
    expect(l("#validate-only")).to_be_checked()
    item=q.do(l("#validate").click,"/api/runs")
    rid=item["id"];a.wait(rid,"validate")
    expect(l("#validation-summary")).to_be_visible(timeout=18000)
    a.step("jobs",dict(prepare=job["id"],validate=rid))
    q.nav("workflow")
    for record in (rid,job["id"]):
        expect(panel.locator(f'[data-act=stages][data-id="{record}"]')).to_have_count(1)
    saved=q.do(l("#save").click,"/api/projects")
    stored=a.get("/api/projects/"+saved["id"])
    assert stored["editor"]["stages"]["validate"]==rid and stored["editor"]["stages"]["prepare"]==job["id"]
    conf=stored["project"]
    assert conf["screen"]["method"]=="spearman" and conf["env_keep"]=="seeded" and conf["env_seed"]==314
    assert conf["env_filter"][0]["bins"]==60
    a.step("saved",dict(id=saved["id"],editor=stored["editor"],env=conf["env_filter"],screen=conf["screen"]))
    panel.locator(f'[data-act=run][data-id="{rid}"]').click()
    root="/api/runs/"+rid
    stages=q.do(l("#stages-open").click,root+"/stages","GET")
    expect(l("#stage-list [data-stage]")).to_have_count(len(stages["stages"]))
    source=json.loads(a.file(rid,"artifacts.json"))
    seen=set();result={}
    for i,stage in enumerate(stages["stages"]):
        kind=stage["id"];path=root+"/stages/"+kind
        if i==0:
            with p.expect_download(timeout=25000) as down:l(f"#stage-list [data-stage='{i}']").click()
            blob=down.value.path().read_bytes()
        else:
            blob=a.get(path,raw=True)
        with zipfile.ZipFile(io.BytesIO(blob)) as z:
            assert z.testzip() is None
            doc=json.loads(z.read("stage-manifest.json"))
            assert doc["stage"]==kind and doc["run"]==rid and doc["artifacts_sha256"]==stages["artifacts_sha256"]
            entries=doc["files"]
            names={r["path"] for r in entries}
            assert len(names)==len(entries)==stage["files"] and names.isdisjoint(seen)
            assert set(z.namelist())==names|{"stage-manifest.json"}
            for row in entries:
                obj=z.read(row["path"])
                assert sha(obj)==row["sha256"]==source[row["path"]] and len(obj)==row["bytes"]
            seen.update(names)
            result[kind]=dict(files=len(names),sha=sha(blob),members=sorted(names))
    assert set(source)==seen,(len(source),len(seen),list(set(source)-seen)[:5])
    assert "samples.csv" in result["sampling"]["members"] and "variable_selection.csv" in result["screening"]["members"]
    assert not any(f.endswith(".tif") for f in seen)
    for url in (root+"/stages",root+"/stages/models",root+"/candidates"):
        assert a.get(url,auth=False,error=True)["http_status"]==401
    a.step("stages",result)
    p.keyboard.press("Escape")
    q.nav("sampling")
    l("input[data-field=seed]").fill("317")
    q.nav("workflow")
    expect(panel).to_contain_text("已更改")
    a.step("history-stale",True)
check(exercise,"workflow",(1440,920))
