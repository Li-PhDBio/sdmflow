"""Run six public species on the independently compiled Rust candidate."""
from pathlib import Path
import csv,subprocess,os,json,sys,hashlib,time
root=Path(__file__).resolve().parent
base=Path('/work/public-reference/biomod2/current')
obs=Path('/work/spec/next/public6_r2')
cli=(Path(sys.argv[1]) if len(sys.argv)>1 else root/'target/release/sdmflow-desktop').resolve(strict=True)
dest=root/sys.argv[2]
assert dest.parent==root and not dest.exists()
dest.mkdir()
seeds=[42] if 'pilot' in sys.argv[3:] else [42,314,2718]
models=['GAM','MARS','FDA']
cols=['bio3','bio4','bio7','bio11','bio12']
template=dict(models=models,cv='user',folds=5,response='binary',weights='uniform',workers=2,formula='simple',interactions=0,importance_reps=0,ridge=0,sre_quantile=.025,layers=[str(base/(v+'.tif')) for v in cols])
meta=dict(binary=str(cli),sha256=hashlib.sha256(cli.read_bytes()).hexdigest(),configs=template,attempts=[])
with (dest/'oof.csv').open('x')as f:
 w=csv.writer(f);w.writerow(['species','seed','source_row','pixel_id','fold','response',*models])
 for file in sorted((root.parent/'matrix_raw').glob('*.csv')):
  sp=file.stem
  with file.open()as m: original=list(csv.DictReader(m))
  for seed in seeds:
   key=sp+'_'+str(seed)
   path=dest/key
   cfg=dest/(key+'.json')
   cfg.write_text(json.dumps({**template,'observations':str(obs/sp/'observations.csv'),'seed':seed},indent=2))
   tic=time.monotonic()
   with (dest/(key+'.log')).open('x')as log:
    p=subprocess.run([cli,'--project',cfg,path],env={**os.environ,'R_HOME':'','JAVA_HOME':'','PATH':''},cwd=dest,stdout=log,stderr=subprocess.STDOUT,timeout=380)
   meta['attempts'].append(dict(key=key,elapsed=time.monotonic()-tic,exit=p.returncode))
   (dest/'manifest.json').write_text(json.dumps(meta,indent=2));print(key,p.returncode,round(time.monotonic()-tic,2),flush=True)
   if p.returncode:print((dest/(key+'.log')).read_text()[-360:]);continue
   with (path/'samples.csv').open()as h:samples=list(csv.DictReader(h))
   assert len(samples)==len(original)==2488
   for row in samples:
    r=original[int(row['source_row'])-2]
    assert all(r[k]==row[k]for k in ['source_row','pixel_id','fold'])
    assert float(row['response'])==float(r['observed'])
    assert max(abs(float(row['var_'+v])-float(r[v]))for v in cols)<1e-10
    w.writerow([sp,seed,row['source_row'],row['pixel_id'],row['fold'],row['response'],*[row['oof_'+m]for m in models]])
   f.flush()
assert len(meta['attempts'])==6*len(seeds)and all(a['exit']==0 for a in meta['attempts'])
