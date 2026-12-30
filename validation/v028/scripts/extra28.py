"""Route all blank pages on a narrow screen and test the edit/confirmation path for buffers."""
from ui7 import *
record=Path(sys.argv.pop(1)).resolve()
assert record.parent==ROOT
def exercise(q):
    l,p,a=q.l,q.p,q.a
    for tab in ("workflow","projects","sampling","data","models","projection","results","history","home"):
        q.nav(tab,True)
        assert "is not defined" not in l("#problem").inner_text()
    a.step("nine-pages",True)
    for method in ("grid","user"):
        spec=json.loads((record/(method+"-spec.json")).read_text())
        spec["cv_buffer_km"]=0
        draft=a.request("POST","/api/projects",{"name":a.case+"-"+method,"project":spec})
        q.nav("projects",True)
        row=l(f'#list [data-act=open][data-id="{draft["id"]}"]')
        if not row.count():l("[data-act=refresh]").first.tap()
        row.tap()
        expect(l("#project-name")).to_have_value(draft["name"])
        q.nav("sampling",True)
        expect(l("[data-field=cv]")).to_have_value(method)
        distance=l("[data-field=cv_buffer_km]")
        distance.fill("0.25")
        job=q.do(l("#prepare").tap,"/api/runs")
        a.wait(job["id"],"prepare")
        expect(l("#main")).to_contain_text("分折核查通过")
        proof=json.loads(a.file(job["id"],"cv_design.json"))
        assert proof["fold_counts"]==json.loads((record/"checks.json").read_text())["steps"][method]["counts"]
        a.step(method,dict(verified=True,counts=proof["fold_counts"]))
        l("#back-draft").tap()
        q.do(l("#save").tap,"/api/projects")
        expect(l("#dirty")).to_have_text("已保存")
check(exercise,"buffers-touch",(390,844),True)
