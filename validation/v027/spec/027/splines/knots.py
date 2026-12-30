"""Back-transform knots, align held-out rows, and attribute residual differences by fold."""
import csv, json, numpy as np, collections, sys
from pathlib import Path
base=Path(sys.argv[1])
profile=sys.argv[2] if len(sys.argv)>2 else 'matched'
def read(f):
 with Path(f).open()as h:yield from csv.DictReader(h)
cols=['bio3','bio4','bio7','bio11','bio12']
def r_terms(file):
 with file.open()as h:
  it=csv.reader(h);next(it)
  for row in it:
   if row[1]!='TRUE' or row[0]=='1':continue
   m=[i for i,x in enumerate(row[2:7])if int(x)!=0]
   assert len(m)==1
   i=m[0]
   yield (i,int(row[2+i]),round(float(row[7+i]),5))
def s_terms(v):
 for term in v['terms'][1:]:
  if 'Linear' in term: yield (term['Linear'],2,0);continue
  i,x,side=term['Hinge']
  yield (i,int(side),round(float(x*v['scale']['sd'][i]+v['scale']['mean'][i]),5))
preds=collections.defaultdict(dict)
for d in read(profile+'.csv'):
 if d['seed']=='42':preds[d['species'],d['algorithm']][int(d['source_row'])]=float(d['r_prediction'])
def auc(y,p):
 neg=np.sort(p[y==0]);pos=p[y==1]
 return np.mean((np.searchsorted(neg,pos,'left')+np.searchsorted(neg,pos,'right'))*.5)/len(neg)
stats=[]
for sp,model in sorted(preds):
 if model=='GAM':continue
 folder=base/(sp+'_42')
 b=list(read(folder/'samples.csv'))
 for fold in range(1,6):
  v=json.loads((folder/'folds'/('RUN'+str(fold))/model/'models.json').read_text())['fits'][0]
  actual=set(s_terms(v)); ref=set(r_terms(Path('fixed_'+profile)/(model+'_'+sp+'_'+profile+'_'+str(fold)+'-basis.csv')))
  t=[r for r in b if int(r['fold'])==fold]
  p,q,y=np.array([(preds[sp,model][int(r['source_row'])],float(r['oof_'+model]),float(r['response']))for r in t]).T
  d=abs(p-q)
  stats.append(dict(model=model,species=sp,fold=fold,n=len(p),n_present=int(y.sum()),max_abs=d.max(),mae=d.mean(),auc_r=auc(y,p),auc_rust=auc(y,q),n_knots_r=len(ref),n_knots_rust=len(actual),same_knots=actual==ref,missing=str(sorted(ref-actual)),extra=str(sorted(actual-ref)),r_floor=sum(p<=3e-16),rust_floor=sum(q<=3e-16)))
  if actual!=ref or d.max()>0.01:print(sp,model,fold,'max=%.3g'%d.max(),'auc_delta=%.5f'%(auc(y,p)-auc(y,q)),sum(p<=3e-16),sum(q<=3e-16),'r-only',sorted(ref-actual)[:5],'rust-only',sorted(actual-ref)[:5])
print('matched knots',sum(s['same_knots']for s in stats),'/',len(stats))
with (base/('knots-'+profile+'.csv')).open('w') as h:
 w=csv.DictWriter(h,list(stats[0]));w.writeheader();w.writerows(stats)
