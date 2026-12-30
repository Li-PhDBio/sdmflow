"""Use a real trained candidate and an artificial +1C layer to obtain a directed change map."""
from driver import *
import sys
source=Path(sys.argv.pop(1)).resolve()
assert source.parent==ROOT
original=json.loads((source/"checks.json").read_text())
assert original["base"]==BASE and original["status"]=="passed"
cfg,a=new_case("zoneprep7")
def run():
    fixture=ROOT/"fixtures7"
    p=original["steps"]["example"]
    rid=original["steps"]["train"]["id"]
    def upload(file):
        return a.request("PUT","/api/upload",(fixture/file).read_bytes(),batch=cfg.id,name=file)["path"]
    warm=upload("bio01.tif")
    layers=p["layers"]
    setting=dict(layers=layers,scenarios={"WarmTest":[warm,*layers[1:]]},projection_members=["base"],range_pairs=[["current","WarmTest"]])
    result=a.submit("project",setting,source=rid,label="仅测试升温图层")
    out=result["id"]
    a.data["projection"]=out
    a.data["train"]=rid
    a.save()
    zones=upload("zones.tif")
    shifted=upload("shifted.tif")
    targets={}
    for kind,runid,path in [("Binary",rid,"current/binary.tif"),("Change",out,"jobs/J001/projection/ranges/R00001/change.tif")]:
        layers=a.summary(runid)["layers"]
        a.data.setdefault("available",{})[kind]=layers
        a.save()
        layer=next(x for x in layers if x["kind"]==kind and x["name"].replace(" ","")==path[:-4])
        name="/api/runs/"+runid+"/regions"
        result=a.get(name,layer=layer["index"],zones=zones)
        bad=a.get(name,layer=layer["index"],zones=shifted,error=True)
        assert result["common_cells"]==4905,result["common_cells"]
        assert len(result["rows"])==3
        targets[kind]=dict(layer=layer,path=path,id=runid,data=result,reject=bad)
        a.step(kind,targets[kind])
    return True
a.test("prepared",run)
sys.exit(a.finish())
