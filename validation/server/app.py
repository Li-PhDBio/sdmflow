import driver,os,sys,math,csv,io,json,zipfile,random
from pathlib import Path
driver.PORT=int(os.environ['QA_PORT'])
driver.BASE='http://127.0.0.1:'+str(driver.PORT)
driver.TOKEN=Path('/work/qa-'+os.environ['QA_TAG']+'.token')
opts,a=driver.new_case('regression')
boot=a.get('/api/bootstrap')
p=a.request("POST","/api/example")['project']
def validation():
    task=a.submit('validate',p)
    rid=task['id']
    data=a.summary(rid)
    assert data['validation']['fits']==10 and data['validation']['held_out']==1234
    assert data['validation']['full_refit'] is False and data['layers']==[]
    paths={f['path']for f in data['files']}
    assert {'models.json','audit.json','current/probability.tif'}.isdisjoint(paths)
    assert 'validation.json' in paths and 'samples.csv' in paths
    assert len(driver.read_csv(a.file(rid,'samples.csv')))==1234
    return data['validation']
def grouped():
    c=dict(p,member_source='folds',em_by='PA+run',group_diagnostics=dict(variables=['bio01'],groups=['PA1_RUN1'],importance_reps=2,curve_points=7,curve_fixed='mean'))
    task=a.submit('train',c,label='ensemble')
    rid=task['id']; s=a.summary(rid)
    paths=[f['path'] for f in s['files']]
    base=next(n.rsplit('/',1)[0] for n in paths if n.endswith('PA1_RUN1/group_diagnostics.json'))
    info=json.loads(a.file(rid,base+'/group_diagnostics.json'))
    rows=driver.read_csv(a.file(rid,base+'/group_curves.csv'))
    assert len(rows)==7 and len(driver.read_csv(a.file(rid,base+'/group_importance.csv')))==2
    return dict(group=base,rows=len(rows),info=info)
def portable():
    x=a.submit('train',p,label='portable')
    data=a.get('/api/runs/'+x['id']+'/portable',raw=True)
    z=zipfile.ZipFile(io.BytesIO(data))
    assert z.testzip() is None
    files=z.namelist()
    assert 'project.json' in files and 'models.json' in files and 'samples.csv' in files
    proj=json.loads(z.read('project.json'))
    assert not proj['observations'].startswith('/') and proj['observations'] in files and all(x in files for x in proj['layers'])
    assert not any('access-token' in f for f in files)
    return dict(files=len(files),sha=driver.sha(data),run=x['id'])
def compare():
    out=[]
    for i,c in enumerate((p,dict(p,cutoff=.55),dict(p,seed=73))):
        run=a.submit('train',c,label='diff'+str(i))
        s=a.summary(run['id'])
        out.append(s['comparison_sha256'])
    assert len(out[0])==64 and out[0]==out[1]!=out[2]
    return out
def binary():
    c=dict(p,models=boot['models']['binary'],weights="uniform",workers=3,importance_reps=0)
    r=a.submit('train',c,label='binary')
    s=a.summary(r['id'])
    rows=driver.read_csv(a.file(r['id'],'samples.csv'))
    count=len(c['models'])
    fits=driver.read_csv(a.file(r['id'],'fitted_models.csv'))
    assert len(rows)==1234 and len(fits)==count*6
    for row in rows:
        for model in c['models']:
            for scope in ('full_','oof_'):
                assert 0<=float(row[scope+model])<=1
    return dict(run=r['id'],models=count,fits=len(fits),warnings=s['warnings'])
def matrix():
    combos=0; details={}
    for family in ['count','relative','abundance','multiclass','ordinal']:
        models=boot['models'][family]
        rng=random.Random(742);cat=family in ('multiclass','ordinal')
        buf=io.StringIO();w=csv.writer(buf);w.writerow(['species','response','fold','x','y'])
        for i in range(144):
            x=(i%12-5.5)/5;y=(i//12-5.5)/5
            val=1/(1+math.exp(-1.2*x+.3*y-rng.uniform(-.33,.33)))
            response=(i%3 if cat else round(10*val) if family=='count' else 20*val if family=='abundance' else val)
            w.writerow(['trial',response,i%4+1,x,y])
        path=a.request("PUT","/api/upload",buf.getvalue().encode(),batch=opts.id,name=family+'.csv')['path']
        c=dict(observations=path,models=models,weights="uniform",table_columns=['x','y'],cv='user',response=family,
               importance_reps=0,workers=2,ensemble='EMmode' if cat else 'EMmean')
        r=a.submit('train',c,label=family);s=a.summary(r['id'])
        samples=driver.read_csv(a.file(r['id'],'samples.csv'))
        assert len(samples)==144 and s['layers']==[]
        for row in samples:
            for name in models:
                for scope in ('oof_','full_'):
                    pred=float(row[scope+name])
                    assert math.isfinite(pred)
                    if cat:assert pred in (0,1,2)
                    if family=='relative':assert 0<=pred<=1
                    if family=='count':assert pred>=0
        details[family]=dict(run=r['id'],n=len(samples),models=models)
        combos+=len(models)
    assert combos==38
    return dict(combinations=combos,details=details)
for key in ['validation','grouped','portable','compare','binary','matrix']:
    a.test(key,globals()[key])
a.data['status']='failed' if a.data['issues'] else 'passed'
a.save()
if a.data['issues']:print(a.data['issues']);sys.exit(1)