"""Check change direction, occupancy and public map labels using tiny, artificial rasters."""
from driver import *
import sys
cfg,a=new_case("ordinal")
import numpy as np
from rasterio.io import MemoryFile
from affine import Affine

def upload(batch,name,payload):
    out=a.request("PUT","/api/upload",payload,batch=cfg.id+"-"+batch,name=name)
    assert out["size"]==len(payload)
    return out["path"]

def run():
    content=("species,response,fold,var_a,var_b\n"+"".join(
        f"qa,{i//60},{i%3+1},{i},{(i*7)%23}\n" for i in range(180))).encode()
    table=upload("fit","ord.csv",content)
    options=dict(observations=table,response="ordinal",models=["CTA"],ensemble="EMmode",cv="user",
        folds=3,table_columns=["var_a","var_b"],weights="uniform",seed=42,importance_reps=0)
    model=a.submit("train",options,label="有序")["id"]
    before=np.resize(np.arange(3,dtype=np.float32),(10,12))
    after=np.where(before==1,2,before)
    before[2,1:5]=-9999
    after[8,1:4]=-9999
    paths={}
    for name,z in [("a",before),("b",after)]:
        with MemoryFile() as fp:
            with fp.open(driver="GTiff",height=10,width=12,count=1,dtype="float32",
                         transform=Affine(.01,0,12,0,-.01,49),crs="EPSG:4326",nodata=-9999) as dst:
                dst.write(z,1)
            paths[name]=[upload(name,"CTA.tif",fp.read())]
    specs=dict(response="ordinal",prediction_stacks=paths,range_pairs=[["a","b"],["b","a"]])
    result=a.submit("project",specs,source=model,label="有序变化")["id"]
    a.data["project_id"]=result
    a.save()
    summary=a.summary(result)
    layers=summary["layers"]
    a.step("layers",layers)
    index=json.loads(a.file(result,"jobs/J001/projection/index.json"))
    fwd,rev=index["ranges"]
    assert fwd["from"]=="a" and rev["from"]=="b" and fwd["basis"]==rev["basis"]=="ordinal_grade"
    assert fwd["common_cells"]==rev["common_cells"]==113
    assert fwd["Gain"]==rev["Loss"]==37 and fwd["Loss"]==rev["Gain"]==0
    assert all(x["nonzero_occupancy"]["Gain"]==0 and x["nonzero_occupancy"]["Stable_Pres"]==75 for x in (fwd,rev))
    stats=[]
    for name,z in (("change",np.where(before<after,1,np.where(before>0,-1,0))),("difference",after-before)):
        payload=a.file(result,"jobs/J001/projection/"+fwd["folder"]+"/"+name+".tif")
        with MemoryFile(payload) as mem,mem.open() as src:
            actual=src.read(1,masked=True)
            valid=(before>=0)&(after>=0)
            assert np.array_equal(~actual.mask,valid)
            assert np.array_equal(actual.data[valid],z[valid])
            stats.append(dict(name=name,valid=int(valid.sum()),plus=int((actual==1).sum())))
    a.step("range_stats",dict(fwd=fwd,rev=rev,rasters=stats))
    seen=[]
    for item in layers:
        if "change" not in item["name"].lower() and "change" not in str(item["kind"]).lower():
            continue
        url="/api/runs/"+result+"/map"
        opts=dict(layer=item["index"],width=600,height=500,zoom=1,x=.5,y=.5)
        img=a.get(url,**opts)
        sample=a.get(url,px=75,py=25,**opts)["probe"]
        seen.append(dict(name=item["name"],kind=img["kind"],legend=img["legend"],probe=sample))
    a.step("legends",seen)
    assert len(seen)==2,seen
    assert {q["probe"]["value"] for q in seen}=={1,-2}
    for info in seen:
        legend=str(info["legend"])
        assert ("上升" in legend or "升高" in legend) and ("下降" in legend or "降低" in legend)
        assert "新增" not in legend and "适生" not in legend
        label=str(info["probe"]["label"])
        assert ("升" if info["probe"]["value"]==1 else "降") in label,label
    return {"grade_up":37,"occupied_stable":75,"occupied_gain":0}
a.test("ordered_change",run)
sys.exit(a.finish())
