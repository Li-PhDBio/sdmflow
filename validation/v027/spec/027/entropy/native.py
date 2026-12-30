"""Run Sdmflow's MAXNET against a held-out population seeded independently in R."""
import sys,hashlib,subprocess,csv,json,time,os,gzip
from pathlib import Path
import numpy as np
base=Path('/work/spec/027')
test=base/'entropy'
exe=Path(sys.argv[1]).resolve(strict=True)
label=sys.argv[2]
solver=sys.argv[3] if len(sys.argv)>3 else 'glmnet'
out=test/label;out.mkdir(exist_ok=True)
def rows(f):
 with f.open(encoding='utf-8-sig')as stream:return list(csv.DictReader(stream))
def rankauc(y,v):
 a=np.sort(v[y==0]);b=v[y==1]
 return ((np.searchsorted(a,b,'left')+np.searchsorted(a,b,'right')).sum()/2)/(len(a)*len(b))
settings=dict(response='binary',cv='user',weights='uniform',models=['MAXNET'],formula='simple',importance_reps=0,workers=2,folds=5,parameters=dict(maxnet_solver=solver,maxnet_iterations=5000,maxnet_restart=True),layers=[f'/work/public-reference/biomod2/current/{b}.tif'for b in ['bio3','bio4','bio7','bio11','bio12']])
(out/'manifest.json').write_text(json.dumps(dict(exe=str(exe),sha256=hashlib.sha256(exe.read_bytes()).hexdigest(),settings=settings),indent=2))
ledger=[]
for seed in ([42,314,2718] if 'all' in sys.argv[4:] else [42]):
 for f in sorted((base/'matrix_raw').glob('*.csv')):
  sp=f.stem; key=f'{sp}_{seed}'
  cfg=out/(key+'.json')
  cfg.write_text(json.dumps(dict(**settings,seed=seed,observations=str(Path('/work/spec/next/public6_r2')/sp/'observations.csv')),indent=2))
  t=time.monotonic()
  with (out/(key+'.log')).open('w')as l:
   result=subprocess.run([str(exe),'--project',str(cfg),str(out/key)],stdout=l,stderr=subprocess.STDOUT,cwd=out,timeout=600)
  if result.returncode:raise RuntimeError((key,(out/(key+'.log')).read_text()[-240:]))
  pred=sorted(rows(out/key/'samples.csv'),key=lambda r:int(r['source_row']))
  truth=rows(test/'MAXNET_matched'/(key+'.csv'))
  assert len(pred)==len(truth)==2488
  assert all(r['source_row']==o['source_row'] and float(o['response'])==float(r['observed']) and r['fold']==o['fold']for r,o in zip(truth,pred))
  x=np.array([float(r['oof_MAXNET'])for r in pred]);y=np.array([float(r['r_prediction'])for r in truth]);o=np.array([int(r['observed'])for r in truth]);err=abs(x-y)
  metric=[key,abs(rankauc(o,x)-rankauc(o,y)),np.corrcoef(x,y)[0,1],np.max(err),np.mean(err),int((err>1e-6).sum()),round(time.monotonic()-t,2)]
  print(*metric,flush=True);ledger.append(metric)
  with (out/'summary.csv').open('w')as h:
   w=csv.writer(h);w.writerow(['key','auc_delta','pearson','max_abs','mae','over_1e-6','seconds']);w.writerows(ledger)
