"""Independent sphere-area and mask verification against every exported numeric field."""
from driver import *
import sys
def source(folder):
    src=Path(folder).resolve()
    doc=json.loads((src/"checks.json").read_text())
    assert src.parent==ROOT and doc["base"]==BASE and doc["status"]=="passed"
    return doc
prepared=source(sys.argv.pop(1))
browser=source(sys.argv.pop(1))
cfg,a=new_case("areas7")
import numpy as np,rasterio
from rasterio.io import MemoryFile
def verify(kind):
    info=prepared["steps"][kind]
    tab=browser["steps"][kind+"-download"]["table"]
    data=a.file(info["id"],info["path"])
    with rasterio.open(ROOT/"fixtures7"/"zones.tif") as src,MemoryFile(data) as f,f.open() as pred:
        assert src.shape==pred.shape and src.transform==pred.transform and src.crs==pred.crs
        layer=pred.read(1,masked=True)
        zones=src.read(1,masked=True)
        t=pred.transform
    good=~np.ma.getmaskarray(layer)&~np.ma.getmaskarray(zones)
    assert int(good.sum())==4905
    edges=np.deg2rad(t.f+t.e*np.arange(layer.shape[0]+1))
    area=np.repeat((6371.0088**2*np.deg2rad(t.a)*np.abs(np.diff(np.sin(edges))))[:,None],layer.shape[1],axis=1)
    domain=[0,1] if kind=="Binary" else [-2,-1,0,1]
    assert set(np.unique(layer.data[good]))==set(domain)
    error=abs(float(area[good].sum())-info["data"]["area_km2"])
    report=[]
    for i,n in enumerate((1641,1631,1633),1):
        ok=good&(zones.data==i)
        assert int(ok.sum())==n
        expect=[i,n,float(area[ok].sum())]
        for code in domain:
            valid=ok&(layer.data==code)
            expect.extend([int(valid.sum()),float(area[valid].sum())])
        data=list(map(float,tab[i]))
        assert len(data)==len(expect)
        assert data[0]==i and data[1::2]==expect[1::2]
        error=max(error,max(abs(x-y) for x,y in zip(data,expect)))
        report.append(expect)
    assert error<1e-7,error
    return dict(rows=report, common_cells=4905, total_km2=float(area[good].sum()), max_error=error)
for item in ("Binary","Change"):
    a.test(item,lambda:verify(item))
sys.exit(a.finish())
