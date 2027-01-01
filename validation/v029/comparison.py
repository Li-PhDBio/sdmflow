"""Locked out-of-fold acceptance. Raw R probabilities; two declared settings, no per-species selection."""
import sys, csv, gzip, io, json, os, time, itertools, hashlib, math
from pathlib import Path
from collections import defaultdict
import numpy as np
dest=Path(__file__).resolve().parent
root=dest.parent/'027'
models=['CTA','RFd','GBM','XGBOOST','GAM','MARS','FDA','ANN','DNN','MAXNET','MAXENT']
seeds=[42,314,2718]
sp_names=sorted(p.stem for p in (root/'matrix_raw').glob('*.csv'))
assert len(sp_names)==6
baseline=root.parent/'all14/replays/final026/all_oof.csv.gz'
n=2488
def csv_records(f):
 opener=gzip.open if str(f).endswith('.gz')else open
 with opener(f,'rt',encoding='utf-8-sig',newline='')as h:yield from csv.DictReader(h)
def checksum(f):return hashlib.sha256(f.read_bytes()).hexdigest()
def write(f,rows):
 assert rows
 with f.open('w',encoding='utf-8-sig',newline='')as h:
  w=csv.DictWriter(h,fieldnames=rows[0].keys());w.writeheader();w.writerows(rows)
def auc(y,x):
 pos=x[y==1];neg=np.sort(x[y==0])
 assert len(neg)*len(pos)>0
 return float((np.searchsorted(neg,pos,side='left')+np.searchsorted(neg,pos,side='right')).sum()/(2*len(pos)*len(neg)))
def corr(a,b):
 x=a-a.mean();y=b-b.mean()
 if np.ptp(a)==0 or np.ptp(b)==0:return None
 return float((x@y)/np.sqrt((x@x)*(y@y)))
def metrics(y,a,b):
 assert a.shape==b.shape==y.shape and np.isfinite(a).all() and np.isfinite(b).all()
 assert a.max()<=1 and b.max()<=1 and a.min()>=0 and b.min()>=0
 d=a-b; e=np.abs(d)
 x=auc(y,a);z=auc(y,b)
 return dict(n=len(a),positive=int(y.sum()),rust_auc=x,r_auc=z,auc_diff=abs(x-z),pearson=corr(a,b),mae=float(e.mean()),rmse=float(np.sqrt(np.mean(d*d))),max_abs=float(e.max()),over_1e_6=int((e>1e-6).sum()),over_2e_5=int((e>2e-5).sum()),higher=int((d>1e-6).sum()),lower=int((d< -1e-6).sum()),flips_0_5=int(((a>=.5)!=(b>=.5)).sum()),rust_brier=float(np.mean((y-a)**2)),r_brier=float(np.mean((y-b)**2)))
meta={}
for s in sp_names:
 rows=list(csv_records(root/'matrix_raw'/f'{s}.csv'))
 assert [int(r['source_row']) for r in rows]==list(range(2,n+2))
 meta[s]=tuple(np.array([int(r[k])for r in rows])for k in ['observed','fold','pixel_id'])
def key(r):
 s=r['species'];sd=int(r['seed']);i=int(r['source_row'])-2
 assert s in sp_names and sd in seeds and 0<=i<n
 y,f,pix=meta[s]
 assert int(r['fold'])==f[i] and float(r.get('response',r.get('observed')))==y[i]
 if 'pixel_id'in r and r['pixel_id']:assert int(r['pixel_id'])==pix[i]
 return s,sd,i
def load_native(path):
 vals={(m,s,sd):np.full(n,np.nan)for m,s,sd in itertools.product(models,sp_names,seeds)}
 count=0
 for r in csv_records(path):
  s,sd,i=key(r)
  assert np.isnan(vals[models[0],s,sd][i])
  for m in models:vals[m,s,sd][i]=float(r[m])
  count+=1
 assert count==len(sp_names)*len(seeds)*n
 return vals
def reference_files():
 for name in ['tree/r_oof.csv','tree/r_profile.csv','splines/r_oof.csv','net/r_oof.csv']:yield root/name
 for m in ['MAXNET','MAXENT']:
  for s,sd in itertools.product(sp_names,seeds):yield root/'entropy'/(m+'_matched')/(s+'_'+str(sd)+'.csv')
def load_refs():
 profiles={}
 for file in reference_files():
  for r in csv_records(file):
   if r['profile']not in ('matched','reference'):continue
   s,sd,i=key(r);m=r['algorithm'];k=(m,s,sd,r['profile'])
   if k not in profiles:profiles[k]=np.full(n,np.nan)
   assert np.isnan(profiles[k][i]),(k,i)
   profiles[k][i]=float(r['r_prediction'])
 return profiles
def aggregate(rows):
 assert rows
 z=lambda k:[r[k]for r in rows]
 cc=z('pearson')
 return dict(cases=len(rows),n=sum(z('n')),mean_abs_auc=float(np.mean(z('auc_diff'))),max_abs_auc=max(z('auc_diff')),min_pearson=min(cc)if None not in cc else None,mae=float(np.mean(z('mae'))),max_abs=max(z('max_abs')),over_1e_6=sum(z('over_1e_6')),over_2e_5=sum(z('over_2e_5')),flips_0_5=sum(z('flips_0_5')))
def score(label,programs,preview=False):
 output=dest/'results'/label;output.mkdir(exist_ok=False,parents=True)
 refs=load_refs()
 case=[];fold=[];species=[];warn=[];summary=[];sources=[]
 for p in list(reference_files())+[f for l,f in programs]:
  sources.append(dict(file=os.path.relpath(p,root),sha256=checksum(p)))
 for version,path in programs:
  pred=load_native(path)
  for m in models:
   family='reference' if version=='029_reference'and m in ('RFd','XGBOOST')else 'matched'
   group=[];batch=[]
   for s in sp_names:
    y,f,p=meta[s];pool=[]
    for sd in seeds:
     k=(m,s,sd,family)
     if k not in refs or not np.isfinite(refs[k]).all():
      if preview and m=='DNN':continue
      raise ValueError(('missing reference',k))
     a=pred[m,s,sd];b=refs[k]
     v=dict(version=version,algorithm=m,species=s,seed=sd,r_profile=family)
     j=int(np.argmax(np.abs(a-b)))
     item=v|metrics(y,a,b)|dict(max_source_row=j+2,max_pixel=int(p[j]),max_fold=int(f[j]),rust_at_max=float(a[j]),r_at_max=float(b[j]))
     pool.append(item);case.append(item);batch.append(item)
     for h in range(1,6):
      test=f==h;fold.append(v|dict(fold=h)|metrics(y[test],a[test],b[test]))
    if not pool:continue
    v=dict(version=version,algorithm=m,species=s,r_profile=family)|aggregate(pool)
    v['passed']=len(pool)==3 and v['mean_abs_auc']<=.03 and v['min_pearson'] is not None and v['min_pearson']>=.90
    if m=='MAXENT':v['passed'] &= v['max_abs']<=2e-5
    species.append(v);group.append(v)
   if not group:continue
   summary.append(dict(version=version,algorithm=m,r_profile=family,subjects=len(group),subjects_passed=sum(t['passed']for t in group),worst_species_mean_auc=max(t['mean_abs_auc']for t in group))|aggregate(batch))
  print(version,sum(t['subjects_passed']for t in summary if t['version']==version),[(t['algorithm'],t['species']) for t in species if not t['passed']and t['version']==version],flush=True)
 if not preview:
  assert len(case)==198*len(programs) and len(fold)==990*len(programs) and len(species)==66*len(programs)
 for name,rows in [('by_algorithm',summary),('by_species',species),('by_case',case),('by_fold',fold),('inputs',sources)]:
  write(output/(name+'.csv'),rows)
 config=dict(status='preview' if preview else 'complete',matched_profiles={'026':'matched','029_native':'matched','029_reference':'reference for XGBOOST and RFd, matched for other algorithms'},subjects=sp_names,seeds=seeds,algorithms=models,folds=5,n=n,primary='mean abs AUC across 3 seeds <= .03 and every Pearson >= .90; MAXENT also requires elementwise max <= 2e-5',probability_scale='raw, unrounded; dismo uses Maxent 3.4.4; no biomod2 post-hoc calibration',rows_per_complete_run=198*n)
 (output/'protocol.json').write_text(json.dumps(config,indent=2))
if __name__=='__main__':
 programs=[('026',baseline)]
 for v,tag in zip(['029_native','029_reference'],sys.argv[2:4]):
  if tag!='-':programs.append((v,dest/'service/replays'/tag/'all_oof.csv.gz'))
 score(sys.argv[1],programs,'--preview'in sys.argv)
