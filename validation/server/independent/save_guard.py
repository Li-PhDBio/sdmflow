"""Real save round trip, with the delivery of one server reply deliberately held by the client."""
from ui_support import *

def run(q):
    a,l,p=q.a,q.l,q.p
    q.do(l("#example").click,"/api/example")
    expect(l("#prepare")).to_be_visible()
    old=a.case+"-before"
    new=a.case+"-after"
    q.enter_name(old)
    delayed=[]
    def hold(route):
        if route.request.method!="POST":
            route.continue_()
            return
        real=route.fetch()
        delayed.append((route,real))
    p.route("**/api/projects",hold)
    with p.expect_request(lambda req:req.method=="POST" and urlsplit(req.url).path=="/api/projects"):
        l("#save").click()
    for i in range(80):
        if delayed:
            break
        p.wait_for_timeout(35)
    assert len(delayed)==1
    route,real=delayed.pop()
    assert real.ok
    reply=real.json()
    assert reply["name"]==old
    q.enter_name(new)
    route.fulfill(response=real)
    p.unroute("**/api/projects",hold)
    expect(l("#save")).not_to_have_attribute("aria-busy","true")
    expect(l("#toast")).to_contain_text("保存")
    saved=a.get("/api/projects/"+reply["id"])
    observed=dict(sent=old,stored=saved["name"],current=l("#project-name").input_value(),
                  dirty=l("#dirty").inner_text(),toast=l("#toast").inner_text())
    a.step("late_delivery",observed)
    assert observed["stored"]==old and observed["current"]==new and observed["dirty"]=="未保存"
    assert ("此前" in observed["toast"] or "之前" in observed["toast"]) and "未保存" in observed["toast"],observed["toast"]
    fresh=q.do(lambda:p.keyboard.press("Control+s"),"/api/projects")
    assert fresh["id"]!=reply["id"] and fresh["name"]==new
    expect(l("#dirty")).to_have_text("已保存")
    a.step("resave",fresh["id"])
check(run,"late",(1280,800))
