"""Test map keyboard actions on this candidate's own completed UI job."""
from ui_support import *
path=Path(sys.argv.pop(1)).resolve()
assert path.parent==ROOT
source=json.loads((path/"checks.json").read_text())
assert source["base"]==BASE and source["status"]=="passed"
def map_keys(q):
    a,l,p=q.a,q.l,q.p
    rid=source["steps"]["train"]
    q.nav("history")
    l(f'#list [data-act="run"][data-id="{rid}"]').click()
    expect(l("#map img")).to_have_attribute("src",re.compile("^data:image/png"),timeout=15000)
    layer=l("#layer")
    first=layer.input_value()
    stage=l(".map-stage")
    stage.focus()
    stage.press("ArrowDown")
    expect(l("#probe")).to_contain_text("经度",timeout=10000)
    a.step("center",l("#probe").inner_text())
    def frame(key):
        with p.expect_response(lambda r:urlsplit(r.url).path.endswith("/map") and "px=" not in r.url,timeout=10000) as waiting:
            stage.press(key)
        r=waiting.value
        assert r.ok
        return r.json()["kind"]
    frame("=")
    expect(l("#map-zoom")).to_have_text("2×")
    frame("Shift+ArrowRight")
    frame("Home")
    expect(l("#map-zoom")).to_have_text("1×")
    a.step("zoom-and-pan",True)
    with p.expect_response(lambda r:urlsplit(r.url).path.endswith("/map") and "px=" not in r.url,timeout=10000) as pending:
        l("[data-map=next]").press("Enter")
    assert pending.value.ok
    assert first!=layer.input_value()
    expect(l("#legend")).not_to_be_empty()
    l("[data-map=prev]").press("Enter")
    expect(layer).to_have_value(first)
    a.step("layer-switch",dict(count=l("#layer option").count()))
    q.measure("map")
check(map_keys,"mapkeys",(1024,768))
