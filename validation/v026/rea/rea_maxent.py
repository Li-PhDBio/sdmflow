from pathlib import Path
import json,hashlib,subprocess,concurrent.futures as cf,sys,os
root=Path('/work/v026')
base=root/'upstream'
out=root/'rea';out.mkdir(exist_ok=True)
rea='/opt/sdmflow-development/rea/package/scripts/rea.mjs'
def run(spec):
 k,kind,*args=spec
 file=out/(k+'.json')
 with file.open('w') as f, (out/(k+'.err')).open('w')as log:
  r=subprocess.run(['node',rea,kind,*map(str,args),'--json','--no-retain'],stdout=f,stderr=log,timeout=150)
 d=json.load(file.open())
 print(k,r.returncode,d.get('evidence_id','')[:14],flush=True)
 return dict(key=k,exit=r.returncode,operation=kind,id=d.get('evidence_id'),sha256=hashlib.sha256(file.read_bytes()).hexdigest(),path=[str(v) for v in args])
tasks=[]
import zipfile
target=root/'maxent344';target.mkdir(exist_ok=True)
with zipfile.ZipFile('/opt/sdmflow-development/java/maxent.jar')as z:
 for name in ['Project','FeaturedSpace','Runner','Sequential']:
  b=z.read('density/'+name+'.class')
  assert b[:4]==bytes.fromhex('cafebabe')
  f=target/(name+'.class')
  f.write_bytes(b)
  tasks.append(('Maxent344-'+name,'inspect-file-strings',f,'--encodings','utf-8','--detail','complete'))
with cf.ThreadPoolExecutor(2)as pool: result=list(pool.map(run,tasks))
(out/'jar.json').write_text(json.dumps(result,indent=2))
for name in result:
 d=json.load(open(out/(name['key']+'.json')))['normalized_result']['strings'];print(name['key'],[x['value'] for x in d if any(word in x['value'].lower() for word in ['clamp','logistic','entropy','hinge','regularization','feature','lambda','converge']) and len(x['value'])<39][:17])
