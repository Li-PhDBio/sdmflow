"""Verify calibration statistics, MAXNET grid shape and spatial summaries on a real service."""
import driver,os,sys,json,math,io,hashlib,copy
from pathlib import Path
import numpy as np
from rasterio.io import MemoryFile
driver.PORT=int(os.environ['QA_PORT'])
driver.BASE='http://127.0.0.1:'+str(driver.PORT)
driver.TOKEN=Path('/work/qa-'+os.environ['QA_TAG']+'.token')
opts,a=driver.new_case('methods')
p=a.request("POST","/api/example")['project']
def features():
    test=dict(p,models=['MAXNET'],parameters=dict(p['parameters'],maxnet_restart=True),
              search={'MAXNET':{'axes':{'maxnet_features':['L','LQ'],'maxnet_penalty':[1,2]},'budget':4,'folds':3}},workers=3,tune=True,importance_reps=0)
    rid=a.submit('train',test)['id']
    s=a.summary(rid)['metrics']['MAXNET']
    rows=s['tuning']
    assert len(rows)==6 and all(len(row['candidates'])==4 for row in rows)
    for r in rows:
        selected=r['chosen']
        assert selected['maxnet_features'] in ('L','LQ') and selected['maxnet_penalty'] in [1,2]
        assert all(len(c['inner'])==3 for c in r['candidates'])
    for i,fit in enumerate([s]+s['folds']):
        c=fit['convergence']
        assert c['feature_classes'] in ['L','LQ'] and c['feature_count']=={'L':3,'LQ':6}[c['feature_classes']]
        assert c['adaptive_restart'] is True
    return {'id':rid,'decisions':len(rows),'inner_fits':sum(len(c['inner'])for r in rows for c in r['candidates']),'selected':[r['chosen']for r in rows]}
def qc():
    task=a.submit('prepare',p,label='qc')['id']
    summary=driver.read_csv(a.file(task,'predictor_summary.csv'))
    table=driver.read_csv(a.file(task,'predictor_correlations.csv'))
    records=driver.read_csv(a.file(task,'samples.csv'))
    assert len(table)==len(summary)==15
    for j in range(1,6):
        train=[r for r in records if int(r['fold'])!=j]
        x=np.array([[float(r['var_'+k]) for k in ['bio01','bio07','bio12']] for r in train])
        mat=np.corrcoef(x.T)
        vifs=np.linalg.inv(mat).diagonal()
        for r in summary:
            if int(r['fold'])!=j:continue
            c=['bio01','bio07','bio12'].index(r['variable'])
            assert abs(float(r['vif'])-vifs[c])<1e-9
            assert abs(float(r['mean'])-x[:,c].mean())<1e-9
            assert abs(float(r['sd'])-x[:,c].std(ddof=1))<1e-9
        for r in table:
            if int(r['fold'])!=j:continue
            i,k=[['bio01','bio07','bio12'].index(r[w])for w in ('variable_x','variable_y')]
            assert abs(float(r['pearson'])-mat[i,k])<1e-10
    return {'summary':len(summary),'pairs':len(table),'id':task}
def zonal():
    cfg=dict(p,scenarios={'Control':p['layers']},range_pairs=[['current','Control']])
    rid=a.submit('train',cfg,label='zone')['id']
    s=a.summary(rid)
    layer=next(t for t in s['layers']if t['name']=='current / binary')
    path='current/binary.tif'
    with MemoryFile(a.file(rid,path)) as mf,mf.open()as r:
        z=r.read(1,masked=True)
        transform=r.transform
        crs=r.crs
        nr,nc=r.height,r.width
    cells=np.tile(np.arange(nc)//50,(nr,1)).astype('int16')
    cells[::7,::11]=-9999
    with MemoryFile()as mf:
        with mf.open(driver='GTiff',width=nc,height=nr,count=1,dtype='int16',nodata=-9999,crs=crs,transform=transform)as sink:sink.write(cells,1)
        raw=mf.read()
    selected=a.request('PUT','/api/upload',raw,batch=opts.id,name='区划.tif')['path']
    u=a.get('/api/runs/'+rid+'/regions',layer=layer['index'],zones=selected)
    assert u['basis']=='binary'
    assert len(u['rows'])==3
    top=transform.f+np.arange(nr)*transform.e
    areas=6371.0088**2 * math.radians(transform.a) * (np.sin(np.deg2rad(top))-np.sin(np.deg2rad(top+transform.e)))
    valid=~np.ma.getmaskarray(z)&(cells!=-9999)
    assert int(valid.sum())==u['common_cells']
    for row in u['rows']:
        region=(cells==row[0])&valid
        assert int(region.sum())==row[1] and row[3]+row[5]==row[1]
        assert abs(float((region*areas[:,None]).sum())-row[2])<1e-7
        for value in (0,1):
            mask=region&(z.data==value)
            assert int(mask.sum())==row[3+value*2]
            assert abs(float((mask*areas[:,None]).sum())-row[4+value*2])<1e-7
    q=driver.read_csv(a.file(rid,'projection/centroids.csv'))
    assert len(q)==1 and float(q[0]['distance_km'])==0
    return {'zone_rows':len(u['rows']),'common':u['common_cells'],'area':u['area_km2'],'zero_km':q[0]['distance_km'],'id':rid}
def upload_limit():
    filename='较大记录.csv'
    blob=b'x,y,lon,lat\n'+b'1,0,1.2,3.4\n'*220000
    f=a.request('PUT','/api/upload',blob,batch=opts.id,name=filename)
    assert len(blob)>2097152 and f['size']==len(blob)
    err=a.request('PUT','/api/upload',b'other\n',batch=opts.id,name=filename,error=True)
    assert err['http_status']==409
    meta=a.get('/api/preview',path_arg=f['path'],limit=3)
    assert len(meta['rows'])==3 and meta['truncated'] is True
    return f
for name,f in [('qc',qc),('zonal',zonal),('upload',upload_limit),('features',features)]:
    a.test(name,f)
a.data['status']='failed' if a.data['issues'] else 'passed'
a.save()
print(a.data['issues'])
if a.data['issues']:sys.exit(1)