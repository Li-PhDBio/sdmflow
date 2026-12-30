from client import *
import gzip
def snapshot(folder, state):
    path=folder/"readback"
    path.mkdir(exist_ok=True)
    def fetch(name):
        data=artifact(state,name)
        (path/(name+'.gz')).write_bytes(gzip.compress(data,compresslevel=4,mtime=0))
        return data
    audit=json.loads(fetch('audit.json'))
    assert audit['status']=='complete' and audit['species']==state['name']
    assert audit['execution']['peak_active']<=2 and audit['execution']['jobs']==len(state['models'])*6
    meta=fetch('artifacts.json')
    assert digest(meta).lower()==audit['artifacts_sha256'].lower()
    checks=json.loads(meta)
    for name in ['project.json','fitted_models.csv','metrics.json','samples.csv','calibration.csv','convergence_warnings.csv','catalog.json']:
        if name=='convergence_warnings.csv' and name not in checks:continue
        b=fetch(name)
        assert digest(b).lower()==checks[name].lower(),name
        if name=='samples.csv':
            rows=records(b)
            assert len(rows)==2488
            assert all(0.<=float(r['oof_'+model])<=1. for r in rows for model in state['models'])
        if name=='project.json':
            p=json.loads(b)
            assert p['seed']==state['seed'] and p['workers']==2 and p['models']==state['models'] and p['cv']=='user'
    save(folder/'snapshot.json',dict(verified=True,models=state['models'],n=audit['n_observations'],execution=audit['execution'],at=stamp()))
def run(species,seed,models=MODELS,settings=None,label='default'):
    folder=ROOT/f'{species}-{seed}-{label}'
    try:
        if not folder.exists():folder=start(species,seed,models,settings,label)
        state=poll(folder)
        if state['status']=='completed':
            snapshot(folder,state)
            print(species,seed,label,'complete',state['id'],flush=True)
        else: print(species,seed,label,state['status'],state.get('message','')[:180],flush=True)
    except Exception as e:
        import traceback
        case=dict(species=species,seed=seed,label=label,time=stamp(),error=type(e).__name__,message=redact(e),frames=[f'{Path(c.filename).name}:{c.lineno}' for c in traceback.extract_tb(e.__traceback__)][-5:])
        save(ROOT/('failure-'+str(time.time_ns())+'.json'),case)
        print(case,flush=True);raise
