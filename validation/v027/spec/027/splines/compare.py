"""Retain both pointwise and distribution differences. Do not remove failing seeds or folds."""
from pathlib import Path
import numpy as np,sys,csv,gzip,statistics,collections,json,hashlib
root=Path('/work/spec/027/splines')
target=root/sys.argv[1]
profile=sys.argv[2]
ref=root/(profile+'.csv')
rust=Path(sys.argv[3]) if len(sys.argv)>3 else Path('/work/spec/all14/replays/final026/all_oof.csv.gz')
assert not target.exists() and profile in ['matched','package_default']
def metrics(y,p):
 neg=np.sort(p[y==0]);pos=p[y==1]
 wins=(np.searchsorted(neg,pos,'right').sum()+np.searchsorted(neg,pos,'left').sum())/2
 return wins/(len(pos)*len(neg)),np.mean((p-y)**2)
def write_csv(path,data):
 with path.open("w")as f:
  w=csv.DictWriter(f,list(data[0]));w.writeheader();w.writerows(data)
def read(path):
 with (gzip.open(path,'rt') if path.suffix=='.gz' else path.open())as f:yield from csv.DictReader(f)
rustrows={}
for row in read(rust):
 key=row['species'],int(row['seed']),int(row['source_row'])
 assert key not in rustrows
 rustrows[key]=row
group=collections.defaultdict(dict)
for r in read(ref):
 if r['profile']!=profile:continue
 sp,algo,seed,i=r['species'],r['algorithm'],int(r['seed']),int(r['source_row'])
 rustrow=rustrows[sp,seed,i]
 assert int(rustrow['fold'])==int(r['fold']) and float(rustrow['response'])==float(r['observed'])
 case=group[sp,algo,seed]
 assert i not in case
 case[i]=(float(r['observed']),float(r['r_prediction'])if r['r_prediction']!='NA' else np.nan,float(rustrow[algo]),int(r["fold"]))
assert len(group)==54
results=[]
target.mkdir()
for (sp,algo,seed),batch in sorted(group.items()):
 assert len(batch)==2488
 y,rp,z,fold=np.array([batch[i]for i in sorted(batch)]).T
 valid=np.isfinite(rp)&np.isfinite(z)
 row=dict(species=sp,algo=algo,seed=seed,n=len(rp),n_valid=int(sum(valid)))
 for field in ['r_auc','rust_auc','r_brier','rust_brier','abs_auc_diff','pearson','mae','max_abs','flips','over1e6','max_row']:
  row[field]=None
 if np.all(valid):
  rauc,rb=metrics(y,rp);auc,b=metrics(y,z);d=np.abs(z-rp)
  row.update(r_auc=rauc,rust_auc=auc,r_brier=rb,rust_brier=b,abs_auc_diff=abs(auc-rauc),pearson=np.corrcoef(z,rp)[0,1],mae=d.mean(),max_abs=d.max(),flips=int(sum((z>=.5)!=(rp>=.5))),over1e6=int(sum(d>1e-6)),max_row=int(np.argmax(d))+2)
 results.append(row)
write_csv(target/'cases.csv',results)
summary=[]
for sp,algo in sorted(set((r['species'],r['algo'])for r in results)):
 rows=[r for r in results if r['species']==sp and r['algo']==algo]
 assert len(rows)==3 and sorted(r['seed']for r in rows)==[42,314,2718]
 ok=all(r['n_valid']==2488 for r in rows)
 mac=statistics.mean(r['abs_auc_diff']for r in rows)if ok else np.nan
 minr=min(r['pearson']for r in rows)if ok else np.nan
 summary.append(dict(species=sp,algorithm=algo,mean_abs_auc_diff=mac,min_pearson=minr,max_abs=max(r['max_abs']for r in rows)if ok else np.nan,mae=statistics.mean(r['mae']for r in rows)if ok else np.nan,passed=bool(mac<=0.03 and minr>=0.9)))
write_csv(target/'summary.csv',summary)
for r in summary:print('%-17s %4s auc %.5f r %.6f max %.3g mae %.4g %s'%(r['species'],r['algorithm'],r['mean_abs_auc_diff'],r['min_pearson'],r['max_abs'],r['mae'],r['passed']))
print(sum(int(r['passed'])for r in summary),'of',len(summary),profile)
(target/'inputs.json').write_text(json.dumps({str(f):hashlib.sha256(f.read_bytes()).hexdigest() for f in [ref,rust]},indent=2))
