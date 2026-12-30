"""Export the trained fold ensemble's policy and differences, and open both from the results page."""
from ui7 import *
def exercise(q):
    a,l,p=q.a,q.l,q.p
    doc=q.do(l("#example").click,"/api/example")["project"]
    expect(l("#prepare")).to_be_visible()
    q.enter_name(a.case+"-双口径")
    l("button[data-act=raw]").first.click()
    box=l("dialog[open] textarea[name=data]")
    expect(box).to_be_visible()
    opts=json.loads(box.input_value())
    opts.update(member_source="folds",em_by="all",selection_metric="AUCroc",selection_dataset="validation",score_threshold=0,
                importance_reps=0,ensemble="EMmean")
    box.fill(json.dumps(opts))
    l("dialog[open] button[type=submit]").click()
    expect(l("dialog[open]")).to_have_count(0)
    q.nav("models")
    item=q.do(l("#train").click,"/api/runs")
    a.data["train_id"]=rid=item["id"]
    a.save()
    a.wait(rid,"train")
    summary=a.summary(rid)
    files=[x["path"] for x in summary["files"]]
    matches=[k for k in files if k.endswith(("ensemble_policy.csv","ensemble_differences.csv"))]
    a.step("files",matches)
    assert len(matches)>=2
    expect(l("#method-audit")).to_contain_text("不能替代正式预测")
    for key,name in [("policy","ensemble_policy.csv"),("differences","ensemble_differences.csv")]:
        l("#preview-"+key).click()
        expect(l("dialog[open] table")).to_be_visible()
        expect(l("dialog[open]")).to_contain_text(name)
        count=l("dialog[open] tbody tr").count()
        assert count>0
        a.step(key,dict(count=count,columns=l("dialog[open] th").all_text_contents()))
        p.keyboard.press("Escape")
        expect(l("dialog[open]")).to_have_count(0)
check(exercise,"policies",(1440,920))
