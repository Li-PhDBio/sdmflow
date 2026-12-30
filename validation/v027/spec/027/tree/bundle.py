"""汇总原始概率、逐点差值及已完成的独立容器实验。只读已有实验。"""
import csv,gzip,json,hashlib,math,shutil
from pathlib import Path
from analysis import ROOT,ALGOS,SEEDS,SPECIES,HEAD,inputs,read,output,load_native
out=ROOT/'verification'
out.mkdir(exist_ok=True)
scenarios=[
 ('default026','release026','matched',ALGOS,'release',None),
 ('profile026','service026','reference',['RFd','XGBOOST'],'api','base-ref'),
 ('fullbag026','service026','fullbag',['GBM'],'api','base-full'),
 ('audit-origin-gbm','engine026','matched',['GBM'],'engine','origin-gbm'),
 ('audit-gbm1-a','engine027','matched',['GBM'],'engine','gbm1-a'),
 ('audit-gbm1-b','engine027','fullbag',['GBM'],'engine','gbm1-b'),
 ('audit-origin-rfd','engine026','reference',['RFd'],'engine','origin-rfd'),
 ('audit-rf1-a','engine027','reference',['RFd'],'engine','rf1-a'),
 ('audit-origin-rfd100','engine026','rf_vote100',['RFd'],'engine','origin-rfd100'),
 ('audit-rf1-b','engine027','rf_vote100',['RFd'],'engine','rf1-b')]
cases=[(a,p)for p,algs in [('matched',ALGOS),('reference',['RFd','XGBOOST']),('fullbag',['GBM']),('rf_vote100',['RFd']),('native_seed',['XGBOOST'])]for a in algs]
def long_rows(a,p):
 for sp in SPECIES:
  ref=inputs(sp)
  for s in SEEDS:
   rr=read(ROOT/f'{a}-{p}'/f'{a}-{sp}-{s}-oof.csv')
   for i,(r,x)in enumerate(zip(rr,ref,strict=True),2):
    assert int(r['source_row'])==i and all(r[k]==x[k]for k in ['source_row','fold','observed','pixel_id'])
    assert r['algorithm']==a and r['species']==sp and int(r['seed'])==s and 0<=float(r['r_prediction'])<=1
   yield sp,s,rr
for file,profs in [('r_oof',['matched']),('r_profile',['reference']),('r_controls',['fullbag','native_seed','rf_vote100'])]:
 output(out/(file+'.csv'),[r for a,p in cases if p in profs for sp,s,rr in long_rows(a,p) for r in rr],HEAD)
 if (ROOT/(file+'.csv')).exists():assert (out/(file+'.csv')).read_bytes()==(ROOT/(file+'.csv')).read_bytes()
logs=[];cases_out=[]
for a,p in cases:
 folder=ROOT/f'{a}-{p}'
 ledger=read(folder/'fold_log.csv')
 assert len(ledger)==90 and all(r['status']=='ok' for r in ledger)
 logs+=ledger
 cases_out.append(dict(algorithm=a,directory=folder.name,profile=ledger[0]['profile'],package=ledger[0]['package'],version=ledger[0]['version'],seed_rule='seed' if all(r['seed']==r['fit_seed']for r in ledger) else 'seed + fold',options=(folder/'options.R').read_text().strip()))
output(out/'folds.csv',logs)
output(out/'profiles.csv',cases_out)
for filename in ['summary.csv','by_seed.csv','by_fold.csv']:
 rows=[]
 for folder,source,profile,algs,kind,tag in scenarios:
  for row in read(ROOT/folder/filename):rows.append(dict(case=folder,source=source)|row)
 output(out/filename,rows)
released=load_native()
def native(kind,tag,a,sp,seed):
 if kind=='release':return released[sp,seed],a
 path=ROOT/'api'/tag/f'{sp}-{seed}'/'samples.csv.gz'if kind=='api'else ROOT/tag/f'{sp}-{seed}'/'samples.csv'
 return sorted(read(path),key=lambda r:int(r['source_row'])),'oof_'+a
with gzip.open(out/'point_errors.csv.gz','wt',encoding='utf-8',newline='')as f:
 w=csv.writer(f)
 w.writerow(['case','source']+HEAD+['native','native_minus_r'])
 n=0
 for folder,source,p,algs,kind,tag in scenarios:
  for a in algs:
   for sp,seed,rr in long_rows(a,p):
    nr,field=native(kind,tag,a,sp,seed)
    for r,v in zip(rr,nr,strict=True):
     assert all(int(v[k])==int(r[k])for k in ['source_row','fold','pixel_id']) and int(v['response'])==int(r['observed'])
     x=float(v[field]);assert 0<=x<=1
     w.writerow([folder,source]+[r[k]for k in HEAD]+[x,x-float(r['r_prediction'])]);n+=1
for name in ['reference.R','alt-seed.R','analysis.py','api_run.py','compare.py','bundle.py','rfR.R','edge.R']:
 shutil.copyfile(ROOT/name,out/name)
shutil.copyfile(ROOT/'sandbox/crates/sdmflow-engine/examples/tree_compare027.rs',out/'tree_compare027.rs')
info=json.loads(((ROOT/'tree-index.base.json') if (ROOT/'tree-index.base.json').exists() else ROOT/'tree-index.json').read_text())
info['cases']=[dict(case=folder,origin=source,r_folder_suffix=profile,models=algs,source_kind=kind,export=tag)for folder,source,profile,algs,kind,tag in scenarios]
info['point_rows']=n
info['sha256']={p.name:hashlib.sha256(p.read_bytes()).hexdigest()for p in sorted(out.glob('*'))if p.name!='tree-index.json'}
(out/'tree-index.json').write_text(json.dumps(info,ensure_ascii=False,indent=2)+'\n')
print(n,len(logs),len(cases_out),len(info['sha256']))
