"""Independent alignment, held-out score and archived member audit. Inputs remain read-only."""
from client import *
import collections, gzip, math, traceback
from functools import lru_cache
import numpy as np
import rasterio

def read(folder,name):
    return gzip.decompress((folder/'readback'/(name+'.gz')).read_bytes())
def met(folder,name):
    return json.loads(read(folder,name))
def auc_brier(y,p):
    y=np.asarray(y,dtype=int);p=np.asarray(p,dtype=float)
    assert y.shape==p.shape and y.ndim==1 and np.isfinite(p).all() and p.min()>=0. and p.max()<=1.
    assert ((y==0)|(y==1)).all()
    # Mann-Whitney pair probability, half credit for equal scores.
    npos=int(y.sum());nneg=len(y)-npos
    assert npos>0 and nneg>0
    neg=np.sort(p[y==0]); pos=p[y==1]
    wins=float(np.searchsorted(neg,pos,side="left").sum()+np.searchsorted(neg,pos,side="right").sum())
    return wins/(2.*nneg*npos),float(np.mean((p-y)**2))
assert auc_brier([0,1,0,1],[.2,.2,.1,.8])[0]==.875
assert auc_brier([1,1,0,0],[.5,.5,.5,.5])==(.5,.25)
@lru_cache(maxsize=6)
def reference(species):
    raw=records((SOURCE/species/"observations.csv").read_bytes())
    assert len(raw)==2488 and all(x["species"]==species for x in raw)
    y=np.array([int(x["presence"]) for x in raw])
    fold=np.array([int(x["fold"]) for x in raw])
    lon=np.array([float(x["longitude"]) for x in raw])
    lat=np.array([float(x["latitude"]) for x in raw])
    assert set(fold)=={1,2,3,4,5}
    ref=dict(longitude=lon,latitude=lat,response=y,fold=fold,source_row=np.arange(2,len(raw)+2))
    common=None
    for v in LAYERS:
        with rasterio.open(GRID/(v+".tif")) as grid:
            assert grid.crs.to_epsg()==4326 and grid.count==1
            vals=grid.read(1,masked=True)
            valid=~np.ma.getmaskarray(vals)
            common=valid if common is None else common & valid
            rr,cc=rasterio.transform.rowcol(grid.transform,lon,lat)
            rr=np.asarray(rr,dtype=np.int64); cc=np.asarray(cc,dtype=np.int64)
            assert (rr>=0).all() and (rr<grid.height).all() and (cc>=0).all() and (cc<grid.width).all()
            assert valid[rr,cc].all()
            idx=rr*grid.width+cc
            if 'pixel_id' in ref:assert (ref['pixel_id']==idx).all()
            ref["pixel_id"]=idx
            assert len(set(idx))==len(raw)
            ref["var_"+v]=np.asarray(vals[rr,cc],dtype=float)*grid.scales[0]+grid.offsets[0]
    assert set(np.flatnonzero(common))==set(ref["pixel_id"])
    return ref
def ordered(items,count):
    assert len(items)==count
    items=sorted(items,key=lambda r:int(r['source_row']))
    assert all(int(r['source_row'])==i+2 for i,r in enumerate(items))
    return items
def check_inputs(folder,state):
    ref=reference(state['name']);n=len(ref['fold'])
    table=ordered(records(read(folder,"samples.csv")),n)
    audit=met(folder,"audit.json")
    assert audit["species"]==state['name'] and audit["n_observations"]==n
    assert audit["n_presences"]==int(ref["response"].sum()) and audit["folds"]==5
    assert audit["execution"]["workers_requested"]==2 and 1<=audit["execution"]["peak_active"]<=2
    assert not audit["excluded"]
    expected=collections.Counter(digest(f.read_bytes())for f in [SOURCE/state["name"]/"observations.csv",*[GRID/(n+".tif")for n in LAYERS]])
    assert expected==collections.Counter(x.lower()for x in audit["input_sha256"].values())
    maxdiff={}
    for field,expected in ref.items():
        numbers=np.array([float(r[field])for r in table])
        err=float(np.max(np.abs(numbers-expected)))
        assert err<=(1e-8 if field.startswith("var_") else 1e-11 if field in ("longitude","latitude") else 0.),(field,err)
        maxdiff[field]=err
    masks=ordered(records(read(folder,"calibration.csv")),n)
    for i,r in enumerate(masks):
        assert int(r["pixel_id"])==ref["pixel_id"][i] and r["_allData_allRun"]=="TRUE"
        for k in range(1,6):assert r["_allData_RUN"+str(k)]==("FALSE" if int(ref["fold"][i])==k else "TRUE")
    fitted={(r["model"],r["run"]):r for r in records(read(folder,'fitted_models.csv'))}
    catalog={(r["algo"],r['fold']):r for r in met(folder,'catalog.json')['members']}
    artifacts=met(folder,'artifacts.json')
    assert len(fitted)==len(catalog)==len(state['models'])*6
    for model in state['models']:
        for k in range(6):
            validate=int((ref['fold']==k).sum())
            r=fitted[model,"RUN"+str(k) if k else "allRun"]
            assert (int(r['training_n']),int(r['validation_n']),int(r['evaluation_n']))==(n-validate,validate,0)
            assert artifacts[r['model_path']].lower()==catalog[model,k]['hash'].lower()
    return ref,table,maxdiff
def archive_readback(folder,state,model,k,expected_sha):
    key=f"folds/RUN{k}/{model}/predictions.csv"
    dest=folder/"fold-readback"
    dest.mkdir(exist_ok=True)
    file=dest/(f'{model}-{k}.csv.gz')
    if file.exists():
        payload=gzip.decompress(file.read_bytes())
    else:
        payload=artifact(state,key)
        assert digest(payload)==expected_sha[key].lower(),key
        tmp=file.with_suffix('.part')
        tmp.write_bytes(gzip.compress(payload,compresslevel=2,mtime=0));tmp.replace(file)
    assert digest(payload)==expected_sha[key].lower()
    return records(payload)
def inspect(folder,archived=True):
    state=json.loads((folder/'state.json').read_text())
    assert state['status']=='completed'
    ref,table,errors=check_inputs(folder,state)
    y=ref['response'];fold=ref['fold'];n=len(y)
    metrics=met(folder,"metrics.json")
    artifacts=met(folder,"artifacts.json")
    warnings=records(read(folder,"convergence_warnings.csv")) if "convergence_warnings.csv" in artifacts else []
    algos=[];folds=[]
    for model in state['models']:
        base=dict(species=state["name"],seed=state["seed"],model=model,run_id=state["id"],profile=state["label"])
        values=np.array([float(r['oof_'+model])for r in table])
        full=np.array([float(r['full_'+model])for r in table])
        assert np.isfinite(full).all() and full.min()>=0. and full.max()<=1.
        auc,brier=auc_brier(y,values)
        saved=metrics[model]["out_of_fold"]["raw"]["AUCroc"]
        assert abs(auc-saved)<1e-12,(model,'auc',auc,saved)
        per=[];total=0;maxerr=0.
        for k in range(1,6):
            held=fold==k
            aa,bb=auc_brier(y[held],values[held])
            part=metrics[model]['folds'][k-1]
            assert part["fold"]==k and part["n_test"]==int(held.sum()) and part["n_train"]==n-int(held.sum())
            score=part['validation']['raw']['AUCroc']
            assert abs(aa-score)<1e-12,(model,k,aa,score)
            error=None
            if archived:
                pred=ordered(archive_readback(folder,state,model,k,artifacts),n)
                err=0.
                for i,row in enumerate(pred):
                    assert int(row["pixel_id"])==int(ref['pixel_id'][i]) and float(row["response"])==float(y[i])
                    assert row["partition"]==("validation" if held[i] else "calibration")
                    value=float(row["prediction"]);assert math.isfinite(value) and 0.<=value<=1.
                    if held[i]:
                        err=max(err,abs(value-float(values[i])))
                        total+=1
                assert err<=1e-12,(model,k,'OOF',err)
                error=err;maxerr=max(maxerr,err)
            per.append(aa)
            folds.append(base|dict(fold=k,n=int(held.sum()),n_positive=int(y[held].sum()),auc=aa,brier=bb,auc_abs_delta=abs(aa-score),archive_abs_delta=error))
        assert not archived or total==n
        counts=[w for w in warnings if w['member'].endswith('_'+model)]
        algos.append(base|dict(n=n,n_positive=int(y.sum()),n_negative=n-int(y.sum()),n_oof_valid=len(values),oof_min=float(values.min()),oof_max=float(values.max()),oof_distinct=int(len(np.unique(values))),auc=auc,brier=brier,fold_auc_mean=float(np.mean(per)),fold_auc_min=min(per),fold_auc_max=max(per),auc_abs_delta=abs(auc-saved),archive_n=total if archived else None,archive_abs_delta=maxerr if archived else None,warning_fits=len(counts),warning_states="|".join(sorted({w['status'] for w in counts})),flag_auc_under_half=auc<.5))
    result=dict(checked_at=stamp(),name=state['name'],seed=state['seed'],profile=state['label'],input_deltas=errors,algorithms=algos,folds=folds,warnings=warnings,archives=archived)
    save(folder/('verified.json' if archived else 'quick.json'),result)
    print(state['name'],state['seed'],state['label'],len(algos),'archived',archived,'warnings',len(warnings),'auc_delta',max(x['auc_abs_delta'] for x in algos),flush=True)
    return result
def trial(folder,archived):
    try:return inspect(folder,archived)
    except Exception as e:
        item=dict(time=stamp(),folder=folder.name,error=type(e).__name__,detail=redact(e),frames=[f'{Path(c.filename).name}:{c.lineno}' for c in traceback.extract_tb(e.__traceback__)][-5:])
        save(ROOT/('verification-failure-'+str(time.time_ns())+'.json'),item)
        print('CHECK FAILURE',item,flush=True);raise
