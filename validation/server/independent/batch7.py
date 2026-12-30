"""Submit 17 synthetic species selections through the actual file dialog, require a hard cap of 16 requests."""
from ui7 import *

def exercise(q):
    a,l,p=q.a,q.l,q.p
    example=q.do(l("#example").click,"/api/example")["project"]
    title=a.case+"-批次"
    q.enter_name(title)
    q.nav("models")
    l("details summary").filter(has_text="多物种批量训练").click()
    requests=[]
    def submitted(req):
        if req.method=="POST" and urlsplit(req.url).path=="/api/runs":
            data=req.post_data_json
            requests.append(dict(name=data["name"],kind=data["kind"],path=data["project"]["observations"],evaluation=data["project"].get("evaluation")))
    p.on("request",submitted)
    l("#batch-species").click()
    files=sorted((ROOT/"fixtures7").glob("QA-*.csv"))
    assert len(files)==17
    l("#upload").set_input_files([str(f) for f in files])
    expect(l("dialog[open] .selection")).to_contain_text("已选 17 项",timeout=45000)
    expect(l("#files-confirm")).to_be_enabled()
    l("#files-confirm").click()
    expect(l("#batch-summary")).to_contain_text("已选 17 项")
    expect(l("#batch-item-16")).to_contain_text("超过本批 16 项上限")
    assert not requests
    a.step("before-submit",l("#batch-summary").inner_text())
    l("#batch-submit").click()
    expect(l("#batch-submit")).to_be_hidden(timeout=60000)
    entries=[]
    for i in range(17):
        cell=l("#batch-item-"+str(i))
        entries.append(dict(id=cell.get_attribute("data-run"),text=cell.inner_text()))
    a.data["observed"]=dict(requests=requests,entries=entries,summary=l("#batch-summary").inner_text())
    a.save()
    assert len(requests)<=16 and entries[16]["id"] is None
    assert all(not x["path"].endswith("QA-17.csv") for x in requests)
    accepted=[(i+1,item["id"]) for i,item in enumerate(entries) if item["id"]]
    assert len(accepted)==len({rid for _,rid in accepted})
    assert all(x["kind"]=="train" and x["evaluation"] is None for x in requests)
    reports=[]
    for i,rid in accepted:
        result=a.wait(rid,"train")
        config=a.get("/api/runs/"+rid+"/config")["project"]
        summary=a.summary(rid)
        audit=json.loads(a.file(rid,"audit.json"))
        assert config["observations"]==requests[i-1]["path"]
        assert config["observations"].endswith(f"QA-{i:02}.csv")
        assert audit["species"]==f"Testus species{i:02}" and result["name"]==requests[i-1]["name"]
        assert summary["records"]==1234 and summary["presences"]==234
        assert config["layers"]==example["layers"] and "MAXENT" not in config["models"]
        reports.append(dict(id=rid,species=audit["species"],records=summary["records"],status=result["status"]))
        a.data["completed"]=reports
        a.save()
    l("dialog[open] footer [data-dismiss]").click()
    expect(l("#project-name")).to_have_value(title)
    check=q.do(l("#save").click,"/api/projects")
    assert check["project"]["observations"]==example["observations"]
    assert len(reports)==16 and len(requests)==16,(len(reports),len(requests))
    a.step("accepted",dict(submitted=len(requests),completed=len(reports),excluded=entries[-1],original=check["project"]["observations"]))
check(exercise,"batch7",(1440,920))
