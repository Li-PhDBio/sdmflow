"""Compare two paired training runs and a different sample/fold run through the actual dialog."""
from ui_support import *
import math
base=Path(sys.argv.pop(1)).resolve()
assert base.parent==ROOT
src=json.loads((base/"checks.json").read_text())
assert src["status"]=="passed" and src["base"]==BASE

def exercise(q):
    a,l,p=q.a,q.l,q.p
    x=src["steps"]["train"]["id"]
    cfg=src["steps"]["example"]
    assert cfg["weights"]!="uniform"
    y=a.submit("train",cfg|dict(weights="uniform"),label="同分区")["id"]
    z=a.submit("train",cfg|dict(seed=61),label="改变分折")["id"]
    ids=[x,y,z]
    summaries={rid:a.summary(rid) for rid in ids}
    assert summaries[x]["comparison_sha256"]==summaries[y]["comparison_sha256"]
    assert summaries[x]["comparison_sha256"]!=summaries[z]["comparison_sha256"]
    a.step("fixture",{rid:summaries[rid]["comparison_sha256"] for rid in ids})
    q.nav("projects")
    q.do(l("[data-act=refresh]").first.click,"/api/runs","GET")
    l("#compare").click()
    expect(l("#compare-a")).to_be_visible()
    choices=l("#compare-a option").evaluate_all("(options)=>options.map(o=>o.value)")
    assert set(ids)<=set(choices)
    assert src["steps"]["projection"]["id"] not in choices and src["steps"]["prepare"]["id"] not in choices
    l("#compare-a").select_option(value=x)
    l("#compare-b").select_option(value=x)
    expect(l("#compare-submit")).to_be_disabled()
    expect(l("dialog[open]")).to_contain_text("不同的训练")
    a.step("same-run-prevented",True)
    for rid,paired in [(y,True),(z,False)]:
        l("#compare-b").select_option(value=rid)
        expect(l("#compare-submit")).to_be_enabled()
        l("#compare-submit").click()
        expect(l("#compare-result")).to_contain_text("折外分数")
        expect(l("#compare-result")).to_contain_text("联合摘要一致" if paired else "不计算差值")
        tables=l("#compare-result table")
        rows=tables.evaluate_all("""tables=>tables.map(t=>[...t.rows].map(r=>[...r.cells].map(c=>c.textContent.trim())))""")
        data=next(t for t in rows if t[0][-1]=="B − A")
        assert len(data)>10
        num=0
        observed={}
        for name,k,left,right,delta in data[1:]:
            key="ensemble" if name=="基础集合" else name
            data_key="descriptive_pooled_scores" if key=="ensemble" else "out_of_fold"
            metric=lambda ident:summaries[ident]["metrics"].get(key,{}).get(data_key,{}).get("raw",{}).get(k)
            v,w=metric(x),metric(rid)
            for given,true in ((left,v),(right,w)):
                if true is None:
                    assert given=="—",given
                else:
                    assert float(given)==float(format(true,".7g")),(name,k,given,true)
            if not paired or v is None or w is None:
                assert delta=="—",(name,k,delta)
            else:
                assert math.isclose(float(delta),float(format(w-v,".7g")),rel_tol=1e-6,abs_tol=1e-14),(name,k,delta,w-v)
                num+=1
            if name=="GLM" and k in ("AUCroc","TSS","POFD"):
                observed[k]=[left,right,delta]
        assert (num>0)==paired
        a.step("paired" if paired else "unpaired",dict(rows=len(data)-1,differences=num,glm=observed))
    p.keyboard.press("Escape")
    expect(l("dialog[open]")).to_have_count(0)
check(exercise,"compare",(1440,920))
