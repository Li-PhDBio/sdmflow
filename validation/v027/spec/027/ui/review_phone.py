"""Review a previous warning in a small touch viewport without submitting a job."""
from ui7 import *
source=Path(sys.argv.pop(1)).resolve()
assert source.parent==ROOT
original=json.loads((source/"checks.json").read_text())
assert original["status"]=="passed" and original["base"]==BASE
def exercise(q):
    a,l,p=q.a,q.l,q.p
    earlier=original["steps"]["history-immutable"]
    rid=earlier["id"]
    writes=[]
    p.on("request",lambda r:writes.append(r.url) if r.method=="POST" else None)
    q.nav("history",True)
    l(f'#list [data-act=run][data-id="{rid}"]').tap()
    expect(l("#convergence-warnings")).to_contain_text("收敛复查")
    l("#convergence-warnings details summary").tap()
    expect(l("#convergence-warnings tbody tr")).to_have_count(6)
    q.measure("warning")
    l(f'[data-act=config][data-id="{rid}"]').tap()
    expect(l("#run-identity")).to_be_hidden()
    q.nav("models",True)
    def panel():
        if not l("#maxnet-review").is_visible():
            l("details summary").filter(has_text="算法参数与响应曲线").first.tap()
    panel()
    field=l('[data-field="parameters.maxnet_iterations"]')
    restart=l('[data-field="parameters.maxnet_restart"]')
    expect(field).to_have_value("50")
    l("#maxnet-review").tap()
    panel()
    expect(field).to_have_value("5000")
    expect(restart).to_be_checked()
    expect(l("#dirty")).to_have_text("未保存")
    q.measure("review")
    assert not writes,writes
    assert all(sha(a.file(rid,key))==value for key,value in earlier["hashes"].items())
    a.step("preset-no-submit",dict(original=50,changed=5000,persisted=False))
check(exercise,"review-phone",(390,844),True)
