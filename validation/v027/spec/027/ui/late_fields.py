"""Keep project name fixed while editing scientific inputs during a real save."""
from ui_support import *
def exercise(q):
    a,l,p=q.a,q.l,q.p
    base=q.do(l("#example").click,"/api/example")["project"]
    q.enter_name(a.case+"-same-title")
    q.nav("sampling")
    field=l("input[data-field=seed]")
    expect(field).to_have_value("42")
    held=[]
    def pause(route):
        if route.request.method!="POST": return route.continue_()
        held.append((route,route.fetch()))
    p.route("**/api/projects",pause)
    l("#save").click()
    for i in range(80):
        if held:
            break
        p.wait_for_timeout(35)
    assert len(held)==1
    route,reply=held[0]
    assert reply.ok
    first=reply.json()
    field.fill("74")
    field.press("Tab")
    route.fulfill(response=reply)
    p.unroute("**/api/projects",pause)
    expect(l("#save")).not_to_have_attribute("aria-busy","true")
    expect(l("#dirty")).to_have_text("未保存")
    expect(l("#toast")).to_contain_text("未保存")
    expect(field).to_have_value("74")
    second=q.do(lambda:p.keyboard.press("Control+s"),"/api/projects")
    assert first["name"]==second["name"]
    assert first["id"]!=second["id"]
    seeds=[a.get("/api/projects/"+doc["id"])["project"]["seed"] for doc in (first,second)]
    assert seeds==[42,74],seeds
    expect(l("#dirty")).to_have_text("已保存")
    a.step("same-name-versions",seeds)
check(exercise,"late-fields",(1280,800))
