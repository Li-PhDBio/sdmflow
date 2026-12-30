"""Numerical black-box tests for a server candidate in the isolated QA network."""
import driver
from pathlib import Path
import json,sys,os,time,math,zipfile,io
import numpy as np
from rasterio.io import MemoryFile
driver.PORT = int(os.environ['QA_PORT'])
driver.BASE = f'http://127.0.0.1:{driver.PORT}'
driver.TOKEN = Path('/work/qa-'+os.environ['QA_TAG']+'.token')
opts,a=driver.new_case('methods')
boot=a.get('/api/bootstrap')
base=a.request("POST","/api/example")['project']
a.step("active_models",boot['models']['binary'])
def raster(rid,path):
    with MemoryFile(a.file(rid,path)) as mem, mem.open() as src:
        return src.read(1,masked=True)
def java():
    assert 'MAXENT' in boot['models']['binary'],boot['models']['binary']
    p=dict(base,models=['MAXENT'],weights="uniform",importance_reps=0)
    run=a.submit('train',p,label='maxent')
    summary=a.summary(run['id'])
    samples=driver.read_csv(a.file(run['id'],'samples.csv'))
    assert len(samples)==1234
    for row in samples:
        assert 0<=float(row['oof_MAXENT'])<=1 and 0<=float(row['full_MAXENT'])<=1
    paired=a.submit('project',p,source=run['id'],label='java-again')
    expected=a.file(run['id'],'current/probability.tif')
    paths=[f['path']for f in a.summary(paired['id'])['files'] if f['path'].endswith('/current/probability.tif') or f['path']=='current/probability.tif']
    assert any(a.file(paired['id'],path)==expected for path in paths)
    return {'records':len(samples),'layers':len(summary['layers']),'run':run['id'],'same':True,'reloaded_layers':len(paths)}
def joint():
    p=dict(base,models=['GLM'],tune=True,search={'GLM':{'axes':{'ridge':[0.1,1.0],'formula':['simple','quadratic']},'budget':4,'folds':3}},aoa=True)
    run=a.submit('train',p,label='joint')
    rid=run['id']
    summary=a.summary(rid)
    tuning=summary['metrics']['GLM']['tuning']
    assert len(tuning)==6, len(tuning)
    assert all(t['search']['attempted']==4 and t['search']['fit_budget']==12 for t in tuning),str(tuning[0])[:460]
    assert all(isinstance(t['chosen'],dict) for t in tuning)
    support=summary['aoa']
    di=raster(rid,'current/DI.tif')
    aoa=raster(rid,'current/AOA.tif')
    assert np.array_equal(np.ma.getmaskarray(di),np.ma.getmaskarray(aoa))
    assert int(aoa.count())==5176
    assert np.array_equal((di.compressed()<=support['threshold']).astype(int),aoa.compressed())
    return {'run':rid,'decisions':len(tuning),'candidate_count':sum(len(t['candidates']) for t in tuning),'valid':int(di.count()),'inside':int(aoa.sum()),'threshold':support['threshold']}
def reuse():
    r1=a.submit('train',base,label='warmup')
    r2=a.submit('train',dict(base,binary_metrics=['TSS'],filter_metrics=['KAPPA']),label='cache')
    s=a.summary(r2['id'])
    assert (s['reused_folds'],s['reused_full'])==(10,2)
    assert a.file(r1['id'],'current/probability.tif')==a.file(r2['id'],'current/probability.tif')
    return {'fit':r2['id'],'reused':12}
def spatial():
    data="species,response,site,var_a,var_b\n"+''.join(f"Bird,{k%2},S{k//4},{k%13},{(k*11)%29}\n" for k in range(96))
    file=a.request("PUT","/api/upload",data.encode(),batch=opts.id,name='sites.csv')
    p=dict(observations=file['path'],models=['GLM'],response='binary',table_columns=['var_a','var_b'],cv='group',cv_group='site',folds=4,weights='uniform',
           search={'GLM':{'axes':{'ridge':[0.1,1.0]},'budget':2,'folds':3}},tune=True,importance_reps=0)
    rid=a.submit('train',p,label='sites')['id']
    table=driver.read_csv(a.file(rid,'cv_roles.csv'))
    assert len(table)==4*96
    for i in range(2,98):
        roles=[r['role']for r in table if int(r['source_row'])==i]
        assert roles.count('validation')==1 and roles.count('training')==3
    table=[r for r in table if r['role']=='validation']
    groups={}
    for record in table:
        groups.setdefault(record['group'],set()).add(record['fold'])
    assert len(groups)==24 and all(len(x)==1 for x in groups.values())
    s=a.summary(rid)
    for t in s['metrics']['GLM']['tuning']:
        info=t.get('inner_assignment',{})
        assert info.get('csv'),str(t['search'])
        rows=driver.read_csv(a.file(rid, info['csv']))
        train_ids={int(x['source_row']) for x in rows}
        held={int(r['source_row']) for r in table if str(t['holdout'])==r['fold']}
        assert held.isdisjoint(train_ids) and len(train_ids|held)==96
        inner={}
        for r in rows:
            inner.setdefault((int(r['source_row'])-2)//4,set()).add(r['validation_fold'])
        assert all(len(x)==1 for x in inner.values())
    return {'groups':len(groups),'records':len(table),'run':rid}
for name,fn in [('java',java),('tuning_and_AOA',joint),('cache',reuse),('spatial',spatial)]:
    a.test(name,fn)
a.data['status']='failed' if a.data['issues'] else 'passed'
a.save()
if a.data['issues']:print(a.data['issues']);sys.exit(1)
