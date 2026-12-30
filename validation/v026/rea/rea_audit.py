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
for sub in ('biomod2-git','blockCV','ENMeval','CAST','SDMtune','flexsdm','maxnet','wallace'):
 tasks.append((sub+'-inventory','inspect-artifact',base/sub,'--detail','complete'))
 tasks.append((sub+'-reference','import-reference-source',base/sub/'R','--detail','summary'))
for m in ['biomod2-git/R/BIOMOD_EnsembleModeling.R','biomod2-git/R/BIOMOD_EnsembleForecasting.R','SDMtune/R/varSel.R','SDMtune/R/aicc.R','blockCV/R/cv_spatial_autocor.R','flexsdm/R/calib_area.R','flexsdm/R/occfilt_env.R','CAST/R/aoa.R','CAST/R/trainDI.R','maxnet/R/predict.maxnet.R','maxnet/R/maxnet.formula.R','ENMeval/R/ENMevaluate.R','ENMeval/R/tune.enm.R','ENMeval/R/enm.maxnet.R']:
 tasks.append((m.split('/')[0]+'-'+Path(m).stem,'inspect-file-strings',base/m,'--encodings','utf-8','--detail','complete'))
tasks.append(('wallace-map','analyze-javascript-application',base/'wallace'/'inst','--source-path','htmlwidgets/bindings/lfx-draw-bindings.js','--source-path','shiny/www/js/shinyjs-funcs.js','--detail','complete'))
tasks.append(('SDMtune-ui','analyze-javascript-application',base/'SDMtune'/'inst'/'scripts','--source-path','varSelection.js','--detail','complete'))
tasks.append(('maxent-344','inspect-artifact','/opt/sdmflow-development/java/maxent.jar','--detail','complete'))
spec={'left':{'kind':'path','path':str(base/'biomod2'/'R')},'right':{'kind':'path','path':str(base/'biomod2-git'/'R')}}
(out/'diff-spec.json').write_text(json.dumps(spec))
tasks.append(('biomod-versions','compare-artifacts',out/'diff-spec.json'))
with cf.ThreadPoolExecutor(3)as pool: result=list(pool.map(run,tasks))
(out/'index.json').write_text(json.dumps(result,indent=2))
print(len(result),'tasks',sum(x['exit']==0 for x in result),'OK')
