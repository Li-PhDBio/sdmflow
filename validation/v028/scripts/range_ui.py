"""Reproduce a supported range on a generated 32 by 32 environmental field and verify review/undo."""
from ui7 import *
import subprocess
def run(q):
    a,l,p=q.a,q.l,q.p
    subprocess.run(["/usr/bin/python3","-B","-c","""
import rasterio, numpy as np
from affine import Affine
y,x=np.indices((32,32))
values=np.sin((y//4*8+x//4)*17431+777)
with rasterio.open("field.tif","w",driver="GTiff",count=1,width=32,height=32,crs="EPSG:4326",dtype="float32",
     transform=Affine(1,0,165,0,-1,16),nodata=-9999) as dst:dst.write(values.astype("float32"),1)
"""],check=True,timeout=15)
    Path("anchor.csv").write_text("species,longitude,latitude\nQA,179.5,0.5\n")
    def send(path):
        return a.request("PUT","/api/upload",Path(path).read_bytes(),batch=a.case,name=path)["path"]
    new=dict(observations=send("anchor.csv"),layers=[send("field.tif")],response="presence",models=["GLM"],
             cv="kfold",folds=5,workers=1,seed=42)
    q.do(l("#example").click,"/api/example")
    l("button[data-act=raw]").first.click()
    box=l("dialog[open] textarea[name=data]")
    box.fill(json.dumps(new))
    l("dialog[open] button[type=submit]").click()
    expect(l("dialog[open]")).to_have_count(0)
    q.nav("sampling")
    l("#range-estimate").click()
    for name,value in (("sample_size","1024"),("bins","16"),("max_lag_km","1600")):
        l(f'dialog[open] input[name={name}]').fill(value)
    result=q.do(l("#range-preview").click,"/api/spatial-range")
    expect(l("#range-apply")).to_be_visible()
    n=result["suggested_block_km"]
    assert 100<=n<=1600 and result["sample_size"]==1024
    assert sum(i["pairs"] for i in result["ranges"][0]["bins"])==result["ranges"][0]["pairs"]
    l("#range-apply").click()
    expect(l("select[data-field=cv]")).to_have_value("grid")
    assert abs(float(l('input[data-field=cv_block_km]').input_value())-n)<1e-8
    l("#range-undo").click()
    expect(l("select[data-field=cv]")).to_have_value("kfold")
    a.step("range",result)
check(run,"range-ui",(1280,800))
