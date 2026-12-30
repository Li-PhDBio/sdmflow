"""Confirm an edited project, then save at once. Assert the sent, returned and reloaded fields."""
from ui_support import *

def run(q):
    a,l,p=q.a,q.l,q.p
    l("[data-act=import]").first.press("Enter")
    with p.expect_response(lambda r:urlsplit(r.url).path=="/api/upload" and r.request.method=="PUT") as uploaded:
        l("#upload").set_input_files(dict(name="复核.csv",mimeType="text/csv",buffer=MISSING))
    upload=uploaded.value.json()
    expect(l("#files-confirm")).to_be_enabled()
    l("#files-confirm").press("Enter")
    expect(l("#prepare")).to_be_visible()
    checks=[]
    count=int(os.environ.get("QA_REPEATS","4"))
    assert 1<=count<=12
    for idx in range(count):
        wanted=project_upload(upload["path"])|dict(seed=1245+idx)
        title=f"{a.case}-快速保存-{idx}"
        l("[data-act=raw]").first.press("Enter")
        box=l("dialog[open] textarea[name=data]")
        box.fill(json.dumps(wanted,ensure_ascii=False))
        l("dialog[open] button[type=submit]").press("Enter")
        expect(l("dialog[open]")).to_have_count(0)
        q.enter_name(title)
        with p.expect_response(lambda r:urlsplit(r.url).path=="/api/projects" and r.request.method=="POST") as reply:
            p.keyboard.press("Control+s")
        r=reply.value
        assert r.ok
        saved=r.json()
        back=a.get("/api/projects/"+saved["id"])
        expect(l("#save")).not_to_have_attribute("aria-busy","true")
        def short(z):
            return {k:z["project"].get(k) for k in wanted}
        sent=short(r.request.post_data_json)
        item=dict(id=saved["id"],name=saved["name"],wanted=wanted,sent=sent,returned=short(saved),
            reloaded=short(back),state=l("#dirty").inner_text(),toast=l("#toast").inner_text())
        item["ok"]=item["wanted"]==sent==item["returned"]==item["reloaded"] and item["state"]=="已保存" and saved["name"]==title
        checks.append(item)
        a.data["instant"]=checks
        a.save()
    mismatches=[i for i,row in enumerate(checks) if not row["ok"]]
    assert not mismatches,("stale saves",mismatches)
    a.step("exact-payload-roundtrips",count)
check(run,"instant",(1280,768))
