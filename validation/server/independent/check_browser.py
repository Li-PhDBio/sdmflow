"""Headless QA against the deployed site using its public controls only."""
import re,sys
from urllib.parse import urlsplit
from driver import BASE, MISSING, new_case
cfg,a=new_case("browser")
from playwright.sync_api import sync_playwright,expect

def suite():
    with sync_playwright() as pw:
        b=pw.chromium.launch(headless=True)
        try:
            c=b.new_context(viewport={"width":1440,"height":920},accept_downloads=False)
            page=c.new_page()
            page.set_default_timeout(15000)
            errors=[]
            page.on("pageerror",lambda err:errors.append(a.redact(err)[:220]))
            def response(r):
                route=urlsplit(r.url)
                if route.path.startswith("/api/"):
                    a.data["calls"].append(dict(path=route.path,status=r.status,method=r.request.method))
            page.on("response",response)
            loc=page.locator
            def nav(tab):
                btn=loc(f"#navigation [data-page='{tab}']")
                btn.click()
                expect(btn).to_have_attribute("aria-current","page")
            def action(select,path,method="POST",timeout=30000):
                with page.expect_response(lambda r:urlsplit(r.url).path==path and r.request.method==method,timeout=timeout) as pending:
                    loc(select).click()
                r=pending.value
                assert r.ok,(path,r.status)
                return r.json()
            def job(selector,kind):
                item=action(selector,"/api/runs")
                assert item["kind"]==kind
                rid=item["id"]
                if kind=="prepare":
                    expect(loc("#main")).to_contain_text("分折核查通过",timeout=cfg.timeout*1000)
                else:
                    expect(loc("#map")).to_be_visible(timeout=cfg.timeout*1000)
                    expect(loc("#map img")).to_have_attribute("src",re.compile("^data:image/png"),timeout=25000)
                    expect(loc("#legend")).not_to_be_empty()
                return rid
            page.goto(BASE+"/",wait_until="domcontentloaded")
            loc("#token").fill(a.token)
            loc("#login").click()
            expect(loc("#shell")).to_be_visible()
            expect(loc("#navigation button")).to_have_count(8)
            a.step("login",dict(viewport=page.viewport_size,navigation=8))
            if not cfg.smoke:
                result=action("#example","/api/example")
                assert len(result["project"]["layers"])==3
                expect(loc("#prepare")).to_be_visible()
                name=cfg.id+"-冷杉"
                loc("#project-name").fill(name)
                saved=action("#save","/api/projects")
                assert saved["name"]==name
                expect(loc("#dirty")).to_have_text("已保存")
                nav("projects")
                action(f"[data-act='open'][data-id='{saved['id']}']","/api/projects/"+saved["id"],"GET")
                expect(loc("#project-name")).to_have_value(name)
                a.step("restore",saved["id"])
                a.step("prepare",job("#prepare","prepare"))
                nav("sampling")
                expect(loc("#train")).to_be_enabled()
                trained=job("#train","train")
                a.step("train",trained)
                stage=loc("#map .map-stage")
                stage.focus()
                stage.press("ArrowRight")
                expect(loc("#probe")).to_contain_text("经度",timeout=10000)
                a.step("pixel",loc("#probe").inner_text())
                nav("history")
                loc(f"[data-act='run'][data-id='{trained}']").click()
                expect(loc("#map")).to_be_visible()
                loc(f"[data-act='reuse'][data-id='{trained}']").click()
                expect(loc("#project")).to_be_enabled()
                a.step("project",job("#project","project"))
                nav("home")
                loc("[data-act='import']").first.click()
                with page.expect_response(lambda r:urlsplit(r.url).path=="/api/upload" and r.request.method=="PUT") as uploaded:
                    loc("#upload").set_input_files(dict(name="示例两折.csv",mimeType="text/csv",buffer=MISSING))
                assert uploaded.value.ok
                expect(loc("#files-confirm")).to_be_enabled()
                loc("#files-confirm").click()
                preview=action("#preview","/api/preview","GET")
                assert len(preview["rows"])==4
                a.step("upload",dict(rows=4))
            assert not errors,errors
            return dict(engine="chromium",version=b.version,errors=errors)
        finally:
            b.close()
a.test("browser",suite)
sys.exit(a.finish())
