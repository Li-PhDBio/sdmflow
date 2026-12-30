"""Cross-check all plotted SVG data against the actual exported CSV files."""
from ui_support import *
import math
base=Path(sys.argv.pop(1)).resolve()
assert base.parent==ROOT
source=json.loads((base/"checks.json").read_text())
assert source["status"]=="passed" and source["base"]==BASE
def plots(q):
    a,l,p=q.a,q.l,q.p
    rid=source["steps"]["train"]["id"]
    proj=source["steps"]["projection"]["id"]
    q.nav("history")
    l(f'#list [data-act="run"][data-id="{rid}"]').click()
    expect(l("#plot-importance")).to_be_enabled()
    l("#plot-importance").click()
    expect(l("#plot-model")).to_be_visible()
    data=read_csv(a.file(rid,"importance.csv"))
    full={}
    for model in ["GLM","SRE"]:
        l("#plot-model").select_option(value=model)
        expect(l("#plot-chart svg g>title")).to_have_count(3)
        titles=l("#plot-chart svg g>title").all_text_contents()
        means={}
        for item in titles:
            variable,score=item.split()
            rows=[float(z["one_minus_correlation"]) for z in data if z["model"]==model and z["variable"]==variable]
            assert len(rows)==3
            mean=sum(rows)/len(rows)
            assert abs(float(score)-mean)<1e-12,(score,mean)
            means[variable]=mean
        assert set(means)=={"bio01","bio07","bio12"}
        full[model]=means
    a.step("importance-six-bars",full)
    p.keyboard.press("Escape")
    expect(l("dialog[open]")).to_have_count(0)
    l("#plot-curves").click()
    expect(l("#plot-variable")).to_be_visible()
    data=read_csv(a.file(rid,"curves.csv"))
    points=0
    series={}
    for model in ["GLM","SRE"]:
        l("#plot-model").select_option(value=model)
        for variable in ["bio01","bio07","bio12"]:
            l("#plot-variable").select_option(value=variable)
            rows=[(float(z["value"]),float(z["prediction"])) for z in data if z["model"]==model and z["variable"]==variable]
            assert len(rows)==100
            marks=l("#plot-chart svg circle>title")
            expect(marks).to_have_count(len(rows))
            values=[tuple(float(t) for t in s.replace("值 ","").split(" · 预测 ")) for s in marks.all_text_contents()]
            assert len(values)==len(rows)
            for pair,want in zip(values,rows):
                assert all(abs(x-y)<1e-12 for x,y in zip(pair,want)),(pair,want)
            points+=len(values)
            series[model+"/"+variable]=dict(n=len(values),first=values[0],last=values[-1])
    assert points==600
    a.step("curve-values",series)
    l("dialog[open] button[type=submit]").click()
    expect(l("dialog[open] table")).to_be_visible()
    expect(l("dialog[open]")).to_contain_text("curves.csv")
    a.step("source-table",l("dialog[open] table tbody tr").count())
    p.keyboard.press("Escape")
    q.nav("history")
    l(f'#list [data-act="run"][data-id="{proj}"]').click()
    expect(l("#products")).to_be_visible()
    value=l("#products").inner_text()
    assert "94 / 96" in value and "64 / 64" in value and "2 项不可用" in value,value[:360]
    l("#products summary").first.click()
    lines=l("#products details[open] tbody tr").all_inner_texts()
    assert len(lines)==2 and all("SRE" in x and "BOYCE" in x and "指标未定义" in x for x in lines),lines
    assert any("二值" in x for x in lines) and any("过滤" in x for x in lines)
    a.step("products",dict(text=value,skipped=lines))
check(plots,"plots",(1440,920))
