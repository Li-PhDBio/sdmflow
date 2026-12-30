"""A genuine small raster with a different extent, resolution and NoData code."""
from ui_support import *
import subprocess
def exercise(q):
    a,l,p=q.a,q.l,q.p
    setup=q.do(l("#example").tap,"/api/example")["project"]
    expect(l("#pick-layers")).to_be_enabled()
    subprocess.run(["/usr/bin/python3","-B","-c","""
import numpy as np, rasterio
from affine import Affine
with rasterio.open('bio99.tif','w',driver='GTiff',height=10,width=12,count=1,dtype='float32',
                   transform=Affine(.01,0,12,0,-.01,49),crs='EPSG:4326',nodata=-88) as f:
    f.write(np.arange(120,dtype=np.float32).reshape(10,12),1)
"""],check=True,timeout=20)
    l("#pick-layers").tap()
    with p.expect_response(lambda r:urlsplit(r.url).path=="/api/upload" and r.request.method=="PUT") as req:
        l("#upload").set_input_files(str(Path("bio99.tif").absolute()))
    assert req.value.ok
    expect(l("dialog[open] .selection")).to_contain_text("bio99.tif")
    l("#files-confirm").tap()
    expect(l("dialog[open]")).to_have_count(0)
    for mode in ("strict","nearest"):
        if mode!="strict":l("[data-field=alignment]").select_option(value=mode)
        l("#raster-check").tap()
        expect(l("#raster-result tbody tr")).to_have_count(4)
        expect(l("#raster-result")).to_contain_text("bio99")
        text=l("#raster-result").inner_text()
        assert all(x in text for x in ("行列数不同","范围不同","分辨率不同","12 × 10","-88")),text[:240]
        assert ("严格对齐可能无法运行" in text)==(mode=="strict")
        q.measure(mode)
        a.step("raster-"+mode,text[:220])
        l("dialog[open] button[type=submit]").tap()
        expect(l("dialog[open]")).to_have_count(0)
    assert not any(x["method"]=="POST" and x["path"]=="/api/runs" for x in a.data["calls"])
check(exercise,"grid-diff",(390,844),True)
