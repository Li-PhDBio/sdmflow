"""Independent calculations on the HTTP result archives. Never read server volumes."""
from driver import *
from functools import lru_cache
import sys, math, io,zipfile
def source(arg):
    root=Path(arg).resolve()
    data=json.loads((root/"checks.json").read_text())
    assert root.parent==ROOT and data["base"]==BASE
    return root,data["steps"]
fixture,meta=source(sys.argv.pop(1))
results,cases=source(sys.argv.pop(1))
geo,areas=source(sys.argv.pop(1))
cfg,a=new_case("sci")
import numpy as np
import rasterio
from rasterio.io import MemoryFile

@lru_cache(maxsize=3)
def pack(key):
    rid=cases[key]["id"]
    raw=a.get(f"/api/runs/{rid}/archive",raw=True)
    z=zipfile.ZipFile(io.BytesIO(raw)); assert z.testzip() is None
    index=json.loads(z.read("artifacts.json"))
    assert all(sha(z.read(k))==v.lower() for k,v in index.items())
    a.data.setdefault("archives",{})[key]=dict(id=rid,sha256=sha(raw),n=len(index))
    return z

def doc(key,name):return json.loads(pack(key).read(name))
def table(key,name):return read_csv(pack(key).read(name))
def layer(key,name):
    with MemoryFile(pack(key).read(name+".tif")) as f,f.open() as ds:
        assert ds.crs.to_epsg()==4326 and ds.shape==(120,150)
        return ds.read(1,masked=True).astype(float)

variables=["bio01","bio07","bio12"]
grids=[]
for var in variables:
    with rasterio.open(fixture/(var+".tif")) as g:
        grids.append(g.read(1,masked=True).astype(float))
        affine=g.transform
valid=~np.logical_or.reduce([np.ma.getmaskarray(g) for g in grids])
assert int(valid.sum())==5176
matrix=np.stack([g.data for g in grids],axis=2)
lat_edges=np.deg2rad(affine.f+affine.e*np.arange(valid.shape[0]+1))
cell_area=np.repeat((6371.0088**2*np.deg2rad(affine.a)*np.abs(np.diff(np.sin(lat_edges))))[:,None],valid.shape[1],axis=1)
def geo_test():
    y,x=np.indices(valid.shape)
    lon=affine.c+(x+.5)*affine.a;lat=affine.f+(y+.5)*affine.e
    inside=valid&(lon>=13)&(lon<=14.4)&(lat>=47.5)&(lat<=48.8)
    with rasterio.open(geo/'area.tif') as f:
        v=f.read(1,masked=True)
        assert np.array_equal(inside,v.filled(0)>0)
    info=areas["bbox"]
    assert int(inside.sum())==info["included_cells"] and abs(cell_area[inside].sum()-info["area_km2"])<1e-7
    obs=read_csv((fixture/"observations.csv").read_bytes())
    kept=[]
    for r in obs:
        col,row=~affine*(float(r["longitude"]),float(r["latitude"]))
        if inside[int(row),int(col)]: kept.append(r["gbifID"])
    selected=read_csv((geo/"accepted.csv").read_bytes())
    assert [r["gbifID"] for r in selected]==kept
    return dict(valid=int(inside.sum()),retained=len(kept),source=len(obs),area_km2=float(cell_area[inside].sum()))

def thin():
    rows=read_csv((fixture/"observations.csv").read_bytes())
    unique={}; dropped=[]
    for i,r in enumerate(rows,2):
        c,y=~affine*(float(r["longitude"]),float(r["latitude"]))
        key=math.floor(matrix[int(y),int(c),0]/.1)
        if key in unique:dropped.append(i)
        else:unique[key]=i
    expected=list(unique.values())
    sample=table("thin","samples.csv")
    kept=[int(r["source_row"]) for r in sample if r["response"]=="1"]
    assert kept==expected,(len(kept),len(expected))
    omit=[n for n,why in doc("thin","audit.json")["excluded"] if why=="environment_bin"]
    assert omit==dropped
    return dict(retained=len(kept),dropped=len(dropped),background=len(sample)-len(kept))

def bias():
    key="bias"
    rows=table(key,"samples.csv")
    detail=table(key,"bias.csv")
    selected={int(r["pixel_id"]) for r in detail}
    assert len(selected)==len(detail)==1000
    assert selected=={int(r["pixel_id"]) for r in rows if r["response"]=="0"}
    assert selected.isdisjoint({int(r["pixel_id"]) for r in rows if r["response"]=="1"})
    with rasterio.open(fixture/"intensity.tif") as ds:
        intensity=ds.read(1)
    assert all(valid.flat[i] and intensity.flat[i]>0 for i in selected)
    assert doc(key,"bias.json")["source_sha256"]==sha((fixture/"intensity.tif").read_bytes())
    assert doc(key,"models.json")["variables"]==variables
    return dict(positive_effort_cells=len(selected),excluded_zero=True,features=variables)

def screen():
    ledger=doc("screen","variable_selection.json")
    sample=table("screen","samples.csv")
    estimates={}
    for i,k in enumerate(["allRun"]+["RUN"+str(v) for v in range(1,6)]):
        rows=[r for r in sample if int(r["fold"])!=i]
        assert ledger[k]["n_train"]==len(rows)
        x=np.asarray([[float(r["var_"+v]) for v in variables] for r in rows])
        r=float(abs(np.corrcoef(x.T)[0,2]))
        item=ledger[k]["removed"][0]
        assert abs(item["value"]-r)<1e-12
        assert item["reason"]=="correlation" and item["variable"]=="bio12" and ledger[k]["retained"]==variables[:2]
        estimates[k]=[len(rows),r]
    vif=doc("vif","variable_selection.json")
    for k in ["allRun","RUN1","RUN2","RUN3"]:
        assert vif[k]["retained"]==["x","y"] and vif[k]["removed"][0]["reason"]=="singular"
    return dict(correlation=estimates,singular=4)

def climate():
    item=doc("climate","uncertainty/index.json")["groups"][0]
    vals=[layer("climate",s+"/"+m) for s in ["BaseCase","WarmCase"] for m in ["GLM","SRE"]]
    mask=~np.logical_or.reduce([np.ma.getmaskarray(v) for v in vals])
    x,y,z,t=[v.data[mask] for v in vals]
    mean=(x+y+z+t)*.25
    total=sum((w-mean)**2 for w in (x,y,z,t))*.25
    area=cell_area[mask]
    assert item["common_cells"]==int(mask.sum()) and abs(item["area_km2"]-area.sum())<1e-7
    components={"mean":mean,"total_variance":total,"gcm_variance":((x+y-z-t)/4)**2,
                "sdm_variance":((x-y+z-t)/4)**2,"interaction_variance":((x-y-z+t)/4)**2}
    errors={}
    for name,v in components.items():
        output=layer("climate","uncertainty/G001/"+name)
        assert np.array_equal(~output.mask,mask)
        diff=float(np.abs(output.data[mask]-v).max())
        assert diff<=1e-7 and abs(float(np.average(v,weights=area))-item[name])<1e-11,(name,diff)
        errors[name]=diff
        if name in ("sdm_variance","gcm_variance","interaction_variance"):
            k=name.replace("variance","share")
            shares=layer("climate","uncertainty/G001/"+k)
            flag=total>0
            assert np.array_equal(~shares.mask[mask],flag)
            expect=v[flag]/total[flag]
            delta=float(np.abs(shares.data[mask][flag]-expect).max())
            assert delta<=1e-7 and abs((v*area).sum()/(total*area).sum()-item[k])<1e-10,(k,delta)
            errors[k]=delta
    zeros=layer("climate","uncertainty/G001/zero_variance")
    assert np.array_equal(zeros.data[mask],total==0)
    return dict(cells=int(mask.sum()),area=float(area.sum()),max_abs=errors,zero_variance=int((total==0).sum()))

def aoa():
    info=doc("aoa","aoa.json")
    rows=table("aoa","samples.csv")
    fold=np.array([int(r["fold"]) for r in rows])
    x=np.array([[float(r["var_"+v]) for v in variables] for r in rows])
    mean=x.mean(axis=0)
    sd=x.std(axis=0,ddof=1)
    assert np.allclose(mean,info["means"],rtol=0,atol=1e-10)
    assert np.allclose(sd,info["sample_sd"],rtol=0,atol=1e-10)
    x=(x-mean)/sd
    n=len(x)
    normalization=info["mean_pairwise_distance"]
    assert info["normalization"]["sample_size"]==10000
    assert info["normalization"]["total_pairs"]==n*(n-1)//2
    full_pair_norm=0.
    distance=[]
    for i,v in enumerate(x):
        d=np.sqrt(np.sum((x-v)**2,axis=1))
        full_pair_norm+=d[i+1:].sum()
        distance.append(d[fold!=fold[i]].min()/normalization)
    full_pair_norm/=n*(n-1)//2
    assert np.allclose(distance,info["training_di_in_samples_csv_order"],atol=1e-10,rtol=0)
    q1,q3=np.quantile(distance,[.25,.75])
    threshold=min(max(distance),q3+1.5*(q3-q1))
    assert abs(threshold-info["threshold"])<1e-10
    layers=[layer("aoa","current/"+name) for name in ("DI","AOA","LPD")]
    assert all(np.array_equal(~g.mask,valid) for g in layers)
    grid=(matrix[valid]-mean)/sd
    di=[];lp=[]
    for start in range(0,len(grid),64):
        d=np.sqrt(((grid[start:start+64,None,:]-x[None,:,:])**2).sum(axis=2))
        di.extend(d.min(axis=1)/normalization)
        lp.extend((d<=threshold*normalization).sum(axis=1))
    residual=float(abs(np.asarray(di)-layers[0].compressed()).max())
    assert residual<1e-6,residual
    assert np.array_equal(np.array(di)<=threshold,layers[1].compressed())
    assert np.array_equal(lp,layers[2].compressed())
    return dict(n_train=n,threshold=float(threshold),sampled_mean=normalization,all_pair_mean=float(full_pair_norm),
      LPD_total=int(np.sum(lp)),inside=int((np.array(di)<=threshold).sum()),valid=len(grid),max_DI_error=residual)

def maxnet():
    fit=table("maxnet","samples.csv")
    jobs=[]
    for run in range(6):
        path=f"folds/selection/MAXNET/RUN{run}/"
        meta=doc("maxnet",path+"selection.json")
        candidates=table("maxnet",path+"candidates.csv")
        inputs=table("maxnet",path+"inputs.csv")
        preds=table("maxnet",path+"predictions.csv")
        train_ids={r["pixel_id"] for r in fit if int(r["fold"])!=run}
        assert train_ids=={r["pixel_id"] for r in inputs}=={r["pixel_id"] for r in preds}
        assert len(candidates)==4 and len(preds)==meta["planned_prediction_rows"]
        scores=[]
        for c in candidates:
            values=[]
            for inner in range(1,4):
                subset=[r for r in preds if r["candidate"]==c["id"] and r["inner_fold"]==str(inner)]
                train=[r for r in subset if r["partition"]=="training"]
                test=[r for r in subset if r["partition"]=="validation"]
                tset={r["pixel_id"] for r in train};vset={r["pixel_id"] for r in test}
                assert tset.isdisjoint(vset) and tset|vset==train_ids
                array=lambda rows,truth:np.array([float(r["score"]) for r in rows if float(r["response"])==truth])
                positives=array(train,1)
                pv=array(test,1);nv=np.sort(array(test,0))
                auc=float((np.searchsorted(nv,pv,"left")+np.searchsorted(nv,pv,"right")).sum())/(2*len(pv)*len(nv))
                values.append([auc,float((pv<np.quantile(positives,.1)).mean()),float((pv<positives.min()).mean())])
            mean=np.mean(values,axis=0)
            assert np.max(abs(mean-np.array([float(c[k]) for k in ("auc","or10","or_mtp")])))<1e-12,(run,c["id"],mean)
            scores.append((float(mean[1]),-float(mean[0]),int(c["ncoef"]),int(c["id"])))
        assert int(meta["winner_id"])==min(scores)[3]
        assert [int(c["id"]) for c in candidates if c["selected"]=="true"]==[int(meta["winner_id"])]
        jobs.append(dict(run=run,n=len(train_ids),winner=meta["winner_id"],candidate_rows=len(preds)))
    return jobs

for key,fn in [("geo",geo_test),("thin",thin),("bias",bias),("screen",screen),("climate",climate),("aoa",aoa),("maxnet",maxnet)]:
    a.test(key,fn)
sys.exit(a.finish())
