"""Actual upload, disabled export on misalignment, and parsed CSV by category."""
from ui7 import *
source=Path(sys.argv.pop(1)).resolve()
assert source.parent==ROOT
reference=json.loads((source/"checks.json").read_text())
assert reference["base"]==BASE and reference["status"]=="passed"
def exercise(q):
    a,l,p=q.a,q.l,q.p
    for kind in ("Binary","Change"):
        item=reference["steps"][kind]
        layer=item["layer"]
        rid=item["id"]
        q.nav("history")
        l(f'#list [data-act="run"][data-id="{rid}"]').click()
        expect(l("#map img")).to_have_attribute("src",re.compile("^data:image/png"),timeout=15000)
        l("#layer").select_option(value=str(layer["index"]))
        expect(l("#regions")).to_be_visible(timeout=15000)
        expect(l("#map img")).to_have_attribute("alt",re.compile(re.escape(layer["name"])))
        for shifted in (False,True):
            fixture=ROOT/"fixtures7"/("shifted.tif" if shifted else "zones.tif")
            l("#regions").click()
            with p.expect_response(lambda r:urlsplit(r.url).path=="/api/upload" and r.request.method=="PUT") as reply:
                l("#upload").set_input_files(str(fixture))
            assert reply.value.ok
            expect(l("#files-confirm")).to_be_enabled()
            with p.expect_response(lambda r:urlsplit(r.url).path.endswith("/regions")) as result:
                l("#files-confirm").click()
            r=result.value
            if shifted:
                assert r.status==422 and r.json()["code"]=="SDMFLOW_REGION_GRID"
                expect(l("#regions-result")).to_contain_text("SDMFLOW_REGION_GRID")
                expect(l("#regions-export")).to_be_disabled()
                a.step(kind+"-misaligned",r.json())
            else:
                assert r.ok and r.json()==item["data"]
                view=l("#regions-result")
                expect(view.locator("tbody tr")).to_have_count(3)
                expect(view).to_contain_text("4,905")
                expect(l("#regions-export")).to_be_enabled()
                with p.expect_download() as pending:
                    l("#regions-export").click()
                target=Path(kind+".csv")
                pending.value.save_as(str(target.absolute()))
                with target.open(encoding="utf-8-sig",newline="") as f:
                    data=list(csv.reader(f))
                assert data[0]==item["data"]["columns"] and len(data)==4
                for left,right in zip(data[1:],item["data"]["rows"]):
                    assert len(left)==len(right) and all(abs(float(x)-float(y))<1e-10 for x,y in zip(left,right))
                a.step(kind+"-download",dict(bytes=target.stat().st_size,sha256=sha(target.read_bytes()),table=data))
            l("dialog[open] footer [data-dismiss]").click()
            expect(l("dialog[open]")).to_have_count(0)
check(exercise,"regions7",(1440,920))
