"""Create isolated fixtures from this candidate's own public portable sample."""
from driver import *
import sys,zipfile,io
source=Path(sys.argv.pop(1)).resolve()
ref=json.loads((source/'checks.json').read_text())
assert source.parent==ROOT and ref["base"]==BASE and ref["status"]=="passed"
cfg,a=new_case("fixtures")
import numpy as np
import rasterio
from rasterio.io import MemoryFile
def setup():
    rid=ref["steps"]["train"]["id"]
    raw=a.get("/api/runs/"+rid+"/portable",raw=True)
    with zipfile.ZipFile(io.BytesIO(raw)) as z:
        assert z.testzip() is None
        selected={}
        for name in ["bio01.tif","bio07.tif","bio12.tif","observations.csv"]:
            matches=[k for k in z.namelist() if k.endswith("/"+name)]
            assert len(matches)==1,(name,matches)
            data=z.read(matches[0])
            Path(name).write_bytes(data)
            selected[name]=sha(data)
    with rasterio.open("bio01.tif") as src:
        profile=src.profile
        obs=src.read(1,masked=True)
    assert obs.count()==5176 and len(read_csv(Path("observations.csv").read_bytes()))==234
    y,x=np.indices(obs.shape)
    def raster(path,z):
        target=Path(path)
        target.parent.mkdir(exist_ok=True)
        with rasterio.open(target,"w",**profile) as dst:dst.write(z.astype("float32"),1)
    def upload(path,tag):
        data=Path(path).read_bytes()
        return a.request("PUT","/api/upload",data,batch=a.case+"-"+tag,name=Path(path).name)["path"]
    raster("shift/bio01.tif",(obs+1).filled(profile["nodata"]))
    positive=np.where(x<85,1.,0.)
    positive[y%17==0]=0
    raster("intensity.tif",positive)
    raster("invalid-bias.tif",positive-1.)
    table="species,response,fold,x,y,z\n"+"".join(f"qa,{i%2},{(i//2)%3+1},{i},{(7*i)%31},{2*i+((7*i)%31)*3}\n" for i in range(180))
    Path("vif.csv").write_text(table)
    return dict(warm=upload("shift/bio01.tif","temp"),intensity=upload("intensity.tif","bias"),
                invalid=upload("invalid-bias.tif","bad"),vif=upload("vif.csv","vif"),
                original=selected)
a.test("fixture",setup)
sys.exit(a.finish())
