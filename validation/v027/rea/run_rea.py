"""Reproducible local REA 7.2.0 evidence index. Never run any input package during static inspection."""
from pathlib import Path
import json,subprocess,hashlib,concurrent.futures,os,re,sys
root=Path('/work/v027')
src=root/'upstream';out=root/'rea';out.mkdir(exist_ok=True)
bio=Path('/work/v026/upstream/biomod2-git')
cli='/opt/sdmflow-development/rea/package/scripts/rea.mjs'
packages={i.stem:json.loads(i.read_text()) for i in sorted((root/'refs').glob('*.json'))}
sources={n:src/n for n in packages}|{'biomod2':bio}
wanted={
 'biomod2':r'R/(bm_RunModelsLoop|bm_MakeFormula|bm_ModelingOptions|biomod2_classes_[04]|bm_PseudoAbsences|biomod2_internal|bm_ModelingOptions)\.R',
 'rpart':r'R/(rpart|rpart.control|prune.rpart|predict.rpart|printcp|rpart.class)\.R|src/(gini|bsplit|partition|xval|rpart|make_cp_list|make_cp_table)\.c',
 'randomForest':r'R/(randomForest.default|predict.randomForest)\.R|src/(rf|rfutils)\.c|src/classTree.c|src/rfsub.f',
 'gbm':r'R/(gbm|gbm.fit|predict.gbm)\.R|src/(gbm|gbm_engine|bernoulli|node_search|tree|distribution)\.cpp',
 'xgboost':r'R/(xgb.train|xgb.DMatrix|xgb.Booster|predict.xgb.Booster|xgboost)\.R|src/src/(objective/regression_loss.h|tree/(param.h|hist/evaluate_splits.h|updater_colmaker.cc|updater_quantile_hist.cc)|gbm/gbtree.cc|common/quantile.h)',
 'mgcv':r'R/(mgcv|smooth|gam.fit3|gam.fit4|gam|bam)\.r|src/(tprs|mgcv|gcv)\.c',
 'gam':r'R/(gam|gam.fit|s|gam.s)\.[rR]',
 'earth':r'R/(earth|earth.prune|earth.glm|predict.earth|model.matrix.earth)\.[rR]|src/(earth|predict|leaps)\.(c|cpp|f)',
 'mda':r'R/(fda|mars|predict.fda|predict.mars|model.matrix.mars|polyreg|bruto|gen.ridge|gen.ridge.default)\.R|src/.*(mars|mda).*\.f',
 'nnet':r'R/(nnet|multinom)\.[rR]|src/nnet.c',
 'cito':r'R/(dnn|model|training|optimizer|loss|utils|predict|train_model|losses|preprocessing|activation)\.[rR]',
 'torch':r'R/(optim-adam|optim|nn-linear|nn-loss|nn-module)\.[rR]',
 'maxnet':r'R/.*\.R',
 'glmnet':r'R/(glmnet|lognet|predict.lognet|glmnet.control|predict.glmnet)\.[rR]|src/(glmnet5dpclean.f|glmnetpp/include/glmnetpp_bits/elnet_point/internal/binomial_base.hpp)',
 'dismo':r'R/(maxent.*|predict)\.[rR]'}
def hash(b):return hashlib.sha256(b).hexdigest()
def run(t):
 key,op,path,opts=t
 f=out/(key+'.json')
 if not f.exists() or f.stat().st_size<65 or b'"code":"invalid_request"' in f.read_bytes()[:65:]:
  with f.open('wb')as h,(out/(key+'.err')).open('wb')as e:
   v=subprocess.run(['node',cli,op,str(path),*opts,'--no-retain','--json'],stdout=h,stderr=e,timeout=150)
  if v.returncode:print('FAILED',key,flush=True);return None
 d=json.loads(f.read_bytes())
 rec=dict(key=key,action=op,relative='/'.join(key.split('__')),sha256=hash(f.read_bytes()),id=d.get('evidence_id')or d.get('manifest',{}).get('manifest_id'))
 assert rec['id'],key
 if path.is_file():rec['source_sha256']=hash(path.read_bytes())
 if op=='inspect-file-strings':
  raw=path.read_bytes();spans=d['normalized_result']['strings']
  for item in spans:
   i=item['offset'];n=item['byte_length'];value=raw[i:i+n].decode('utf-8');assert value.startswith(item['value'][:min(200,len(item['value']))]),(key,i)
   if value!=item['value']:rec['preview_only']=rec.get('preview_only',0)+1
  rec['spans']=len(spans)
 return rec
tasks=[]
for name,p in sources.items():
 tasks.extend([(name+'__inventory','inspect-artifact',p,['--detail','complete']),(name+'__source','import-reference-source',p/'R',['--detail','summary'])])
 for path in sorted(p.rglob('*')):
  rel=path.relative_to(p).as_posix()
  if path.is_file() and re.fullmatch(wanted[name],rel,re.I):
   tasks.append((name+'__'+rel.replace('/','__'),'inspect-file-strings',path,['--encodings','utf-8','--detail','complete']))
with concurrent.futures.ThreadPoolExecutor(4)as pool:res=list(pool.map(run,tasks))
ok=[t for t in res if t]
(out/'index.json').write_text(json.dumps(ok,indent=2))
print(len(ok),len(tasks),len(sources),sum(x.get('spans',0)for x in ok))
assert len(ok)==len(tasks)
