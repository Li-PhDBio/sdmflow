"""Independent controls, from three different public runs. Never select model variants using the held rows."""
from comparison import *
from collections import Counter
ctrl=root/'results/controls'
ctrl.mkdir(parents=True,exist_ok=True)
def getwar(f):
 rows=list(csv_records(f));z=Counter((r['algorithm'],r['warnings'])for r in rows if r.get('warnings'))
 return [{'model':k[0],'warning':k[1],'folds':n}for k,n in z.items()]
warn=getwar(root/'splines/fixed_matched/fits.csv')
write(ctrl/'spline-warnings.csv',warn)
sensitivity=[]
for s in sp_names:
 p=root/'entropy'
 b=list(csv_records(p/'MAXENT_bundled343'/(s+'_42.csv')))
 candidate=list(csv_records(p/'MAXENT_matched'/(s+'_42.csv')))
 assert len(b)==len(candidate)==n
 assert all(key(x)==key(y)for x,y in zip(b,candidate))
 a=np.array([float(t['r_prediction'])for t in b]);c=np.array([float(t['r_prediction'])for t in candidate])
 sensitivity.append(dict(species=s,n=n,n_changed=int(np.sum(a!=c)),max_abs=float(max(abs(a-c))),mae=float(np.mean(abs(a-c)))))
write(ctrl/'dismo-versions.csv',sensitivity)
d1=load_native(baseline);d2=load_native(root/'service/replays/native1/all_oof.csv.gz')
d3=load_native(root/'service/replays/r1/all_oof.csv.gz')
r0=load_refs()
comparison=[];rank=[];java=[]
for m in models:
 a=np.concatenate([d1[m,s,k]for s in sp_names for k in seeds])
 b=np.concatenate([d2[m,s,k]for s in sp_names for k in seeds])
 err=abs(a-b)
 comparison.append(dict(algorithm=m,changed=int((err>0).sum()),n=len(a),mae=float(err.mean()),max_abs=float(err.max()),flips=int(((a>=.5)!=(b>=.5)).sum())))
 for s,k in itertools.product(sp_names,seeds):
  if m not in ['CTA','MAXENT']: continue
  x=d3[m,s,k];z=r0[m,s,k,'matched']; y=meta[s][0]
  if m=='CTA':
   rank.append(dict(algorithm=m,species=s,seed=k,direct_auc_gap=abs(auc(y,x)-auc(y,z)),after_round12_auc_gap=abs(auc(y,np.round(x,12))-auc(y,np.round(z,12)))))
  else:
   java.append(dict(species=s,seed=k,max_abs=float(max(abs(x-z))),max_after_float32=float(max(abs(x.astype('f4').astype('f8')-z))),n_exceeding_2e_minus5=int((abs(x-z)>2e-5).sum())))
write(ctrl/'old-vs-new-native.csv',comparison)
write(ctrl/'ties.csv',rank)
write(ctrl/'java-precision.csv',java)
for a in [sensitivity,warn,comparison,java]:print(str(a[:1])[:270])
print('dismo-version',sum(i['n_changed']for i in sensitivity),'CTA-12',max(i['after_round12_auc_gap']for i in rank),'after cast',max(i['max_after_float32']for i in java))
