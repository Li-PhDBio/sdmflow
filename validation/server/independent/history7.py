"""Verify immutable result identity, file pagination, real downloads and draft isolation."""
from ui7 import *
source=Path(sys.argv.pop(1)).resolve()
assert source.parent==ROOT
ref=json.loads((source/'checks.json').read_text())
assert ref["base"]==BASE and ref["status"]=="passed"

def exercise(q):
    a,l,p=q.a,q.l,q.p
    run=ref["steps"]["train"]
    rid=run["id"]
    previous=q.do(l("#example").click,"/api/example")["project"]
    title=a.case+"-未保存"
    q.enter_name(title)
    q.nav("sampling")
    field=l('input[data-field=seed]')
    field.fill("7023")
    field.press("Tab")
    expect(l("#dirty")).to_have_text("未保存")
    before=[]
    def saves(req):
        if req.method=="POST" and urlsplit(req.url).path=="/api/projects":
            before.append(req.post_data_json["name"])
    p.on("request",saves)
    q.nav("history")
    l(f'#list [data-act="run"][data-id="{rid}"]').click()
    expect(l("#run-identity")).to_be_visible()
    expect(l("#run-name")).to_have_text(run["name"])
    expect(l("#run-identity")).to_have_attribute("title",re.compile(rid))
    expect(l("#save")).to_be_hidden()
    expect(l("#save")).to_be_disabled()
    expect(l("#project-name")).to_be_hidden()
    expect(l("#back-draft")).to_have_attribute("title",re.compile(title))
    p.keyboard.press("Control+s")
    expect(l("#run-name")).to_have_text(run["name"])
    a.step("identity",dict(run=rid,title=run["name"],back=l("#back-draft").get_attribute("title")))
    rows=l("#outputs .path")
    expect(rows).to_have_count(8)
    first=rows.locator("div[title]").evaluate_all("nodes=>nodes.map(n=>n.title)")
    assert len(first)==8 and len(set(first))==8
    l("#files-next").click()
    expect(l(".file-pages [role=status]")).to_contain_text("9–16")
    second=rows.locator("div[title]").evaluate_all("nodes=>nodes.map(n=>n.title)")
    assert len(second)==8 and set(first).isdisjoint(second)
    a.step("pages",[first,second])
    def verify(path):
        target=rows.locator('button[data-act=download][aria-label="下载 '+path+'"]')
        with p.expect_download(timeout=16000) as captured:
            target.click()
        obj=captured.value
        export=Path("verified-"+str(len(list(Path(".").glob("verified-*"))))+".bin")
        obj.save_as(str(export.absolute()))
        expected=a.file(rid,path)
        actual=export.read_bytes()
        assert sha(actual)==sha(expected) and len(actual)>0
        return dict(filename=path,size=len(actual),sha256=sha(actual))
    second_item=verify(second[-1])
    query="folds/RUN1/GLM/predictions.csv"
    l("#filter-files").fill(query)
    expect(rows).to_have_count(1)
    first_item=verify(query)
    l("#filter-files").fill("samples.csv")
    expect(rows).to_have_count(1)
    sample=verify("samples.csv")
    a.step("downloads",[second_item,first_item,sample])
    assert not before,before
    l("#back-draft").click()
    expect(l("#project-name")).to_have_value(title)
    expect(l("#dirty")).to_have_text("未保存")
    expect(field).to_have_value("7023")
    assert not before,before
    draft=q.do(l("#save").click,"/api/projects")
    assert draft["name"]==title and draft["project"]["seed"]==7023 and before==[title]
    for key in ["observations","models","layers","background","cv","folds","weights"]:
        assert draft["project"][key]==previous[key],key
    a.step("draft-preserved",dict(seed=7023,name=title,explicit_saves=len(before)))
check(exercise,"history7",(1440,920))
