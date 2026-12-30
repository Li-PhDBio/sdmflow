"""Public QA controls, viewport measurements and end-user actions only."""
from driver import *
from playwright.sync_api import sync_playwright,expect
from urllib.parse import urlsplit
import sys

class QA:
    def __init__(self,a,page):
        self.a,self.p=a,page
        self.l=page.locator
        self.errors=[]
        page.set_default_timeout(7000)
        page.on("pageerror",lambda err:self.errors.append(a.redact(err)[:160]))
        def response(r):
            path=urlsplit(r.url).path
            if path.startswith("/api/"):
                self.a.data["calls"].append(dict(method=r.request.method,path=path,status=r.status))
        page.on("response",response)

    def sign_in(self):
        self.p.goto(BASE+"/",wait_until="domcontentloaded")
        self.l("#token").fill(self.a.token)
        self.l("#token").press("Enter")
        expect(self.l("#shell")).to_be_visible()
        expect(self.l("#navigation button")).to_have_count(9)
        self.a.step("sign-in",self.p.viewport_size)

    def nav(self,name,mobile=False):
        btn=self.l(f'#navigation [data-page="{name}"]')
        btn.tap() if mobile else btn.click()
        expect(btn).to_have_attribute("aria-current","page")
        self.measure(name)

    def do(self,action,path,method="POST",timeout=20000):
        with self.p.expect_response(lambda r:urlsplit(r.url).path==path and r.request.method==method,timeout=timeout) as resp:
            action()
        r=resp.value
        assert r.ok,(path,r.status)
        return r.json()

    def measure(self,label):
        value=self.p.evaluate("""() => {
          const d=document.documentElement, win=window.innerWidth;
          const result={width:win,scroll:d.scrollWidth,client:d.clientWidth,
              visual:window.visualViewport.width,height:window.innerHeight};
          result.mainWidth=document.querySelector('#main')?.getBoundingClientRect().width;
          result.offscreen=[...document.querySelectorAll('#main button, #main select, #main input, #main textarea, dialog[open] button, #save, #project-name')].filter(e=>{
            const r=e.getBoundingClientRect();
            return r.width>6 && r.height>6 && (r.left<-2 || r.right>win+2) && !e.closest('table,.sr,.file-list,.table-scroll');
          }).map(e=>e.id || e.getAttribute('data-act') || e.tagName).slice(0,20);
          return result;
        }""")
        self.a.data.setdefault("viewport",{})[label]=value
        self.a.save()
        return value

    def enter_name(self,s):
        e=self.l("#project-name")
        e.fill(s)
        e.press("Tab")

    def finish(self):
        self.a.data["js_errors"]=self.errors
        overflow={k:v for k,v in self.a.data.get("viewport",{}).items() if v["scroll"]>v["client"]+2}
        self.a.data["overflow"]=list(overflow)
        self.a.save()
        assert not self.errors,self.errors
        assert not overflow,list(overflow)

def check(worker,kind,viewport,mobile=False):
    cfg,a=new_case(kind)
    with sync_playwright() as pw:
        b=pw.chromium.launch(headless=True,args=["--disable-blink-features=FileSystemAccessLocal"])
        try:
            c=b.new_context(viewport=dict(width=viewport[0],height=viewport[1]),is_mobile=mobile,
                            device_scale_factor=2 if mobile else 1,has_touch=mobile,accept_downloads=True)
            page=c.new_page()
            q=QA(a,page)
            a.data["engine"]=b.version
            def run():
                q.sign_in()
                worker(q)
                q.finish()
                return {"width":viewport[0],"touch":mobile}
            a.test(kind,run)
            if a.data["issues"]:
                a.data["last_context"]=page.locator("h1,h2,dialog[open] h3,#problem").all_inner_texts()[:16]
                a.data["js_errors"]=q.errors
                q.measure("halt")
            c.close()
        finally:
            b.close()
    sys.exit(a.finish())
