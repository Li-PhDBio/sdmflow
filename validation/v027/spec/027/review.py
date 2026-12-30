"""Long paired predictions plus an independent R statistics check with exact double exchange."""
from comparison import *
import subprocess
d=root/'results'/sys.argv[1]
ref=load_refs()
native=[load_native(p) for p in [baseline,root/'service/replays'/sys.argv[2]/'all_oof.csv.gz',root/'service/replays'/sys.argv[3]/'all_oof.csv.gz']]
lines=[]
with gzip.open(d/'paired_predictions.csv.gz','wt',encoding='utf-8',newline='')as fh,(d/'check.f64').open('wb')as h:
 w=csv.writer(fh);w.writerow(['algorithm','species','seed','source_row','pixel_id','fold','observed','rust_026','rust_027_native','r_native_target','rust_027_reference','r_reference_target'])
 for m,s,sd in itertools.product(models,sp_names,seeds):
  old,primary,align=(x[m,s,sd]for x in native)
  rbase=ref[m,s,sd,'matched']
  rr=ref[m,s,sd,'reference' if m in ('RFd','XGBOOST')else 'matched']
  assert np.isfinite(rr).all() and np.isfinite(rbase).all()
  y,f,pix=meta[s]
  np.asarray([y,old,primary,align,rbase,rr],dtype='<f8').tofile(h)
  for i in range(n):
   w.writerow([m,s,sd,i+2,pix[i],f[i],y[i],old[i],primary[i],rbase[i],align[i],rr[i]])
  changed=np.abs(align-rr)
  lines.append(dict(algorithm=m,species=s,seed=sd,max_abs=float(changed.max()),float32_max=float(max(abs(align.astype('f4').astype('f8')-rr))),flips=int(((align>=.5)!=(rr>=.5)).sum()),over_01=int((changed>.1).sum()),over_001=int((changed>.01).sum()),auc_diff_12digits=abs(auc(y,np.round(rr,12))-auc(y,np.round(align,12))),auc_diff_unrounded=abs(auc(y,rr)-auc(y,align))))
write(d/'precision.csv',lines)
subprocess.run(['Rscript','--vanilla',str(root/'independent.R')],cwd=d,check=True,timeout=140)
scores={(i['version'],i['algorithm'],i['species'],i['seed']):i for i in csv_records(d/'by_case.csv')}
deltas=defaultdict(float);total=0
for r in csv_records(d/'Rcheck.csv'):
 a=scores[tuple(r[x]for x in ['version','algorithm','species','seed'])]
 for field in ['auc_diff','pearson','mae','max_abs','rust_brier','r_brier','flips_0_5','over_1e_6']:
  deltas[field]=max(deltas[field],abs(float(r[field])-float(a[field])))
 total+=1
assert total==594 and max(deltas.values())<1e-11,(total,deltas)
checks={'cases':total,'maxima':deltas,'rows_per_protocol':len(lines)*n,'diagnostic_rounding_only':True}
(d/'independent.json').write_text(json.dumps(checks,indent=2))
print(checks)
