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
for m in ['ENMeval/R/utilities.R','biomod2-git/R/biomod2_classes_5.R','flexsdm/R/sample_background.R','flexsdm/R/sample_pseudoabs.R','maxnet/R/maxnet.R','wallace/inst/htmlwidgets/bindings/lfx-draw-bindings.js','blockCV/R/cv_buffer.R','blockCV/R/cv_spatial.R']:
 tasks.append((m.split('/')[0]+'-'+Path(m).stem,'inspect-file-strings',base/m,'--encodings','utf-8','--detail','complete'))
with cf.ThreadPoolExecutor(2)as pool: result=list(pool.map(run,tasks))
(out/'extra.json').write_text(json.dumps(result,indent=2))
