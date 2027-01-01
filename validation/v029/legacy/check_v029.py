"""Exercise the candidate server through the authenticated browser API, using the original public reference case."""
from pathlib import Path
from urllib.parse import urlencode
import io, os, sys, csv, subprocess, hashlib, json, zipfile, time, http.client, re
root=Path(__file__).resolve().parent
sys.path.insert(0,str(Path('/work/spec')/'independent'))
import driver
tag,port,label=sys.argv[1:4]
assert re.fullmatch('029-[a-z0-9-]+',tag) and re.fullmatch('[a-z0-9]+',label) and 8390<=int(port)<=8499
driver.PORT=int(port)
case=root/label
case.mkdir()
os.chdir(case)
runs=case/'runs';runs.mkdir()
audit=driver.Audit(label,Path('/work/qa-'+tag+'.token').read_text().strip(),330)
audit.data['base']=f'http://127.0.0.1:{port}'
boot=audit.get('/api/bootstrap')
assert boot['version']=='0.29.0' and len(boot['models']['binary'])==(13 if tag.endswith('native') or tag=='029-small9' else 14)
audit.step('bootstrap',dict(version=boot['version'],model_count=len(boot['models']['binary'])))
files={}
def upload(path):
 p=Path(path).resolve(strict=True)
 assert Path('/work/public-reference') in p.parents or (Path('/work/spec')/'next/baseline026a/runs') in p.parents
 if p not in files:
  batch='c'+label+str(len(files))
  resp=audit.request('PUT','/api/upload',p.read_bytes(),batch=batch,name=p.name)
  files[p]=resp['path']
 return files[p]
for by in ['all','PA+run','algo']:
 cfg=json.loads((Path('/work/spec')/'next/baseline026a/runs'/(by+'.json')).read_text())
 cfg['observations']=upload(cfg['observations'])
 cfg['layers']=list(map(upload,cfg['layers']))
 cfg['scenarios']={k:list(map(upload,v)) for k,v in cfg['scenarios'].items()}
 job=audit.submit('train',cfg,label=by)
 raw=audit.get('/api/runs/'+job['id']+'/archive',raw=True)
 dest=runs/by;dest.mkdir()
 with zipfile.ZipFile(io.BytesIO(raw))as z:
  for asset in z.infolist():
   if asset.is_dir():continue
   file=(dest/asset.filename).resolve()
   assert dest in file.parents and not file.exists()
   file.parent.mkdir(parents=True,exist_ok=True)
   file.write_bytes(z.read(asset))
 assert (dest/'metrics.json').exists()
 audit.step(by,dict(bytes=len(raw),sha256=hashlib.sha256(raw).hexdigest()))
assert audit.finish()==0
for name,opt,want,n in [('formal',[],1,172),('reference',['--reference-layers'],0,190)]:
 cmd=['Rscript','--vanilla','/work/qa-source/validation/check_folds.R','/work/public-reference/biomod2','/work/public-reference/folds_baseline',str(runs),*opt]
 with (case/(name+'.log')).open('w') as f:r=subprocess.run(cmd,stdout=f,stderr=subprocess.STDOUT,timeout=150)
 assert r.returncode==want
 data=list(csv.DictReader((runs/('reference-comparison.csv' if opt else 'comparison.csv')).open()))
 assert len(data)==190 and sum(x['passed']=='TRUE' for x in data)==n
 print(name,n,len(data),flush=True)
subprocess.run([sys.executable,'-B',root/'decompose.py',label],cwd=root,stdout=(case/'decompose.log').open('w'),check=True)
def read(f):
 with f.open(encoding='utf-8-sig')as stream:return list(csv.DictReader(stream))
table=read(case/'explanation/failures18.csv')
assert len(table)==18
checked=0
for row in table:
 d=runs/row['by']/'ensembles'/row['group']
 entries=read(d/'projection/ensemble_differences.csv')
 col=next(i for i in entries if i['method']==row['method'] and i['scenario']==row['period'])
 for key,against in [('common','n'),('mask_difference','mask'),('over_tolerance','failed_pixels'),('higher','higher'),('lower','lower'),('classification_flips_at_0_5','flips_at_common_0_5')]:
  assert int(col[key])==int(row[against]),(row['id'],key,col[key],row[against])
 assert abs(float(col['max_abs_delta'])-float(row['formal_error']))<1e-7
 entries=read(d/'ensemble_policy.csv')
 assert len(entries)>0 and all(i['metric']=='AUCroc' for i in entries)
 if row['method']=='EMwmean':
  assert abs(sum(float(i['weight']) for i in entries)-1)<1e-10
  assert abs(sum(float(i['reference_weight']) for i in entries)-1.001)<1e-10
 else:
  assert all(i['actual_cutoff']=='0.5' and i['reference_cutoff']==i['training_cutoff'] for i in entries)
 checked+=1
report=dict(edition=tag,version=boot['version'],models=len(boot['models']['binary']),cases=190,formal=172,reference=190,mismatch=18,verified_by_exported_stats=checked,uploaded=len(files),source='HTTP upload, train, archive + frozen R script')
(case/'acceptance.json').write_text(json.dumps(report,indent=2))
print(report)
