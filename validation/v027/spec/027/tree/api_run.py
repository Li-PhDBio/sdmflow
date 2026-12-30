"""QA read-only baseline comparison using a dedicated test instance. Run serially."""
import os,sys,csv,io,json,gzip,http.client,re,time,hashlib
from pathlib import Path
from urllib.parse import urlencode
ROOT=Path('/work/spec/027/tree')
assert Path.cwd()==ROOT
BASE=Path('/work/public-reference/biomod2/current')
SOURCES=Path('/work/spec/next/public6_r2')
VARS='bio3 bio4 bio7 bio11 bio12'.split()
SPECIES='GuloGulo ConnochaetesGnou PantheraOnca PteropusGiganteus TenrecEcaudatus VulpesVulpes'.split()
SEEDS=(42,314,2718)
port=int(sys.argv[1]);AUTH=Path(sys.argv[2]).resolve()
assert 1024<=port<=65535 and AUTH.parent==Path('/work') and AUTH.suffix=='.token'
tag=sys.argv[3]
assert re.fullmatch('[A-Za-z0-9_-]{1,40}',tag)
profile=sys.argv[4]
dest=ROOT/'api'/tag
dest.mkdir(parents=True,exist_ok=True)
def key():return AUTH.read_text().strip()
def safe(x):return str(x).replace(key(),'[omitted]')[:360]
def sha(x):return hashlib.sha256(x).hexdigest()
def save(file,data):
    t=json.dumps(data,indent=1,allow_nan=False,ensure_ascii=False)+'\n'
    assert key() not in t
    tmp=file.with_suffix('.part');tmp.write_text(t);tmp.replace(file)
def api(verb,route,body=None,raw=False,**params):
    assert route.startswith('/api/')
    hdr={'Authorization':'Bearer '+key()}
    if body is not None:
        if isinstance(body,bytes):hdr['Content-Type']='application/octet-stream'
        else:body=json.dumps(body).encode();hdr['Content-Type']='application/json'
    c=http.client.HTTPConnection('127.0.0.1',port,timeout=60)
    try:
        c.request(verb,route+('?'+urlencode(params)if params else ''),body=body,headers=hdr)
        r=c.getresponse();buf=r.read(64*1024*1024+1)
        assert len(buf)<=64*1024*1024 and key().encode() not in buf
        if not 200<=r.status<300:raise RuntimeError((r.status,safe(buf.decode('utf8','replace'))))
        return buf if raw else json.loads(buf)
    finally:c.close()
def prepare():
    health=api('GET','/api/health')
    assert health['status']=='ok'
    inputfile=dest/'inputs.json'
    if inputfile.is_file():
        manifest=json.loads(inputfile.read_text())
        assert manifest['port']==port and manifest['version']==health['version'] and manifest['profile']==profile
        return manifest['paths']
    paths={}; hashes={}
    prefix='bench-tree-'+str(time.time_ns())
    for name in VARS+SPECIES:
        file=BASE/(name+'.tif') if name in VARS else SOURCES/name/'observations.csv'
        buf=file.read_bytes()
        paths[name]=api('PUT','/api/upload',buf,batch=prefix if name in VARS else prefix+'-'+name,name=file.name)['path']
        hashes[name]=sha(buf)
    save(inputfile,dict(port=port,version=health['version'],profile=profile,paths=paths,sha256=hashes))
    return paths
def train(paths,name,seed):
    folder=dest/(name+'-'+str(seed)); folder.mkdir(exist_ok=True)
    file=folder/'state.json'
    if file.is_file():
        state=json.loads(file.read_text())
        if state['status']=='verified':return
    else:
        args=dict(observations=paths[name],response="binary",cv="user",weights="uniform",workers=2,seed=seed,folds=5,
                  layers=[paths[x]for x in VARS],formula="simple",interactions=0,importance_reps=0,ridge=0)
        if profile=='reference':args.update(reference_options=True,models=['RFd','XGBOOST'])
        elif profile=='rf_vote100':args.update(models=['RFd'],tree=dict(rf_reference=True,trees=100,mtry=2,min_leaf=3))
        elif profile=='gbm_full':args.update(models=['GBM'],tree=dict(gbm_subsample=1.))
        elif profile=='xgb_full':args.update(models=['XGBOOST'],tree=dict(subsample=1.))
        elif profile=='xgb_hist':args.update(models=['XGBOOST'],tree=dict(xgb_histogram=True,min_leaf=1))
        else:raise ValueError('unknown profile')
        result=api('POST','/api/runs',dict(kind='train',name=f'{tag}-{name}-{seed}',project=args))
        rid=result['id'];assert re.fullmatch('[A-Za-z0-9_-]+',rid)
        state=dict(id=rid,config=args,status='submitted',species=name,seed=seed,profile=profile,start=time.time())
        save(file,state)
    route='/api/runs/'+state['id'];deadline=time.monotonic()+1000
    while time.monotonic()<deadline:
        row=api('GET',route)
        assert row['id']==state['id'] and row['kind']=='train'
        if row['status'] in ('completed','failed','cancelled','interrupted'):
            state.update(status=row['status'],message=safe(row.get('message','')),ended=time.time())
            save(file,state);break
        time.sleep(1.0)
    else:raise TimeoutError(state['id'])
    if state['status']!='completed':
        print(name,seed,state['status'],state['message'],flush=True);return
    def get(f):return api('GET',route+'/file',raw=True,path=f)
    audit=json.loads(get('audit.json'))
    raw=get('artifacts.json')
    assert audit['status']=='complete' and audit['artifacts_sha256']==sha(raw)
    artifacts=json.loads(raw)
    for f in ['samples.csv','metrics.json','catalog.json','fitted_models.csv','project.json','artifacts.json','audit.json']:
        buf=get(f)
        if f in artifacts:assert sha(buf)==artifacts[f]
        if f=='samples.csv':
            rows=list(csv.DictReader(io.StringIO(buf.decode('utf-8-sig'))))
            assert len(rows)==2488
            assert all(int(r['source_row'])==i+2 and all(0.<=float(r['oof_'+m])<=1. for m in state['config']['models'])for i,r in enumerate(rows))
        (folder/(f+'.gz')).write_bytes(gzip.compress(buf,mtime=0))
    state.update(status='verified');save(file,state);print(name,seed,state['id'],'verified',flush=True)
try:
    paths=prepare()
    for seed in SEEDS:
        for species in SPECIES:
            if (ROOT/'STOP').exists():raise SystemExit(2)
            train(paths,species,seed)
except Exception as e:
    import traceback
    failure=dict(type=type(e).__name__,detail=safe(e),where=[f.lineno for f in traceback.extract_tb(e.__traceback__)])
    save(dest/(str(time.time_ns())+'-failure.json'),failure)
    print(failure);raise SystemExit(1)
