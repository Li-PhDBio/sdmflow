"""Pointwise and rank diagnostics with paired row/label/partition checks."""
from pathlib import Path
import sys,os,csv,math,json,hashlib,statistics,itertools,gzip
import numpy as np
root=Path(__file__).resolve().parent
ref=(root/sys.argv[1]).resolve(strict=True)
native=(root/sys.argv[2]).resolve(strict=True)
assert native.parent==ref.parent==root
dest=native/'paired'
dest.mkdir()
def read(path):
 with path.open(encoding='utf-8-sig',newline='') as f:return list(csv.DictReader(f))
def write(name,x):
 with (dest/name).open('x',encoding='utf8',newline="") as fp:
  w=csv.DictWriter(fp,fieldnames=list(x[0]));w.writeheader();w.writerows(x)
def sha(path):return hashlib.sha256(path.read_bytes()).hexdigest()
def col(rows,key,integer=False):return np.array([r[key] for r in rows],dtype=int if integer else float)
def auc(y,p):
 a=np.sort(p[y==0]); b=p[y==1]
 left=np.searchsorted(a,b,'left');right=np.searchsorted(a,b,'right')
 return float((left+right).sum()/(2*len(b)*len(a)))
def diagnostic(y,actual,reference,pixel,part,model,seed,species):
 n=len(y);npres=int(y.sum())
 assert 0<npres<n and len(actual)==len(reference)==len(pixel)==n
 assert np.isfinite(actual).all() and np.isfinite(reference).all()
 error=np.abs(actual-reference)
 i=int(np.argmax(error))
 rule="<1e-6" if model=="GLM" else "==0"
 bad=error>=1e-6 if model=="GLM" else error!=0
 r,s=auc(y,reference),auc(y,actual)
 pearson=float(np.corrcoef(actual,reference)[0,1]) if min(np.std(actual),np.std(reference))>0 else None
 return dict(species=species,seed=int(seed),model=model,partition=part,n=n,presences=npres,negatives=n-npres,
   max_abs_error=float(error[i]),rule=rule,over=int(bad.sum()),pointwise=not bool(bad.any()),mae=float(error.mean()),
   native_at_max=float(actual[i]),r_at_max=float(reference[i]),pixel0_at_max=int(pixel[i]),r_cell1_at_max=int(pixel[i])+1,
   r_auc=r,native_auc=s,abs_auc_delta=abs(r-s),pearson=pearson)
summary=[];folds=[];matches=[];all_hashes={}
plan=json.loads((native/'manifest.json').read_text())
m=read(ref/'input-matrix.csv')
assert len(plan['runs'])==18 and all(r["exit_code"]==0 for r in plan["runs"]) and (ref/'complete.txt').exists()
with gzip.open(dest/'predictions.csv.gz','wt',encoding='utf8',newline='') as fp:
 fields=['species','seed','pixel0','source_row','fold','presence']
 score_headers=[f'{source}_{part}_{alg}' for source in ['r','native'] for part in ['oof','full'] for alg in ['GLM','SRE','RF']]
 w=csv.writer(fp);w.writerow(fields+score_headers)
 for job in plan['runs']:
  species=job['species'];seed=job['seed']
  path=native/f'{species}_{seed}'/'samples.csv'
  a,b,c=ref/species/'observations.csv',ref/species/'glm_sre.csv',ref/species/f'rf_{seed}.csv'
  for f in [path,a,b,c]:all_hashes[str(f)]=sha(f)
  assert sha(path)==job["samples_hash"] and sha(a)==job["input_sha256"]
  obs,gm,forest,rows=map(read,[a,b,c,path])
  assert len(rows)==len(m)==len(gm)==len(forest)==len(obs)==2488
  y=col(rows,'response',True);fold=col(rows,'fold',True);pid=col(rows,'pixel_id',True)
  assert np.array_equal(col(rows,'source_row',True),np.arange(2,len(y)+2))
  assert len(set(pid))==len(pid) and set(fold)=={1,2,3,4,5}
  assert np.array_equal(pid+1,col(m,'id',True))
  for data in [gm,forest,obs]:
   assert np.array_equal(y,col(data,'presence',True)) and np.array_equal(fold,col(data,'fold',True))
  assert all(np.array_equal(pid+1,col(d,'id',True)) for d in [gm,forest])
  max_x=max(float(np.max(np.abs(col(rows,"var_"+v)-col(m,v)))) for v in ("bio3","bio4","bio7","bio11","bio12"))
  assert max_x<1e-8,max_x
  matches.append(dict(species=species,seed=seed,n=len(y),positives=int(y.sum()),matched_ids=len(pid),predictor_max_error=max_x))
  values={}
  for alg in ["GLM","SRE","RF"]:
   for part in ['oof','full']:
    key=f'{part}_{alg}'
    actual=col(rows,key)
    expected=col(forest if alg=='RF' else gm,key)
    values["native_"+key]=actual;values["r_"+key]=expected
    summary.append(diagnostic(y,actual,expected,pid,part,alg,seed,species))
    if part=='oof':
     for j in range(1,6):
      use=fold==j
      folds.append(diagnostic(y[use],actual[use],expected[use],pid[use],f"RUN{j}",alg,seed,species))
  for i in range(len(rows)):
   w.writerow([species,seed,pid[i],i+2,fold[i],y[i]]+[values[k][i] for k in score_headers])
write('per_case.csv',summary)
write('per_fold.csv',folds)
write('row_checks.csv',matches)
screen=[]
for key in sorted(set((x['species'],x['model']) for x in summary)):
 vals=[x for x in summary if (x['species'],x['model'])==key]
 held=[x for x in vals if x['partition']=='oof']
 assert len(vals)==6 and {x["seed"] for x in held}=={42,314,2718}
 delta=statistics.mean(z["abs_auc_delta"] for z in held)
 corr=min(z["pearson"] for z in held) if all(z["pearson"] is not None for z in held) else None
 screen.append(dict(species=key[0],model=key[1],seeds=3,observations=held[0]['n'],positive=held[0]['presences'],
   max_abs_oof=max(r['max_abs_error'] for r in held),max_abs_full=max(r['max_abs_error'] for r in vals if r["partition"]=="full"),
   over=sum(r['over'] for r in vals),pointwise=all(r['pointwise'] for r in vals),
   oof_mean_abs_auc_diff=delta,oof_min_pearson=corr,RF_screen=(delta<=.03 and corr is not None and corr>=.90) if key[1]=='RF' else None))
write("three_seeds.csv",screen)
stats=dict(rows=len(matches),paired_row_instances=sum(x["n"] for x in matches),model_seed_pairs=len(summary)//2,fold_rows=len(folds),
  cases=len(summary),predictions_checked=sum(x["n"] for x in summary),predictor_max=max(x["predictor_max_error"] for x in matches),
  warnings=[r for r in read(ref/'fit_checks.csv') if r["glm_converged"]!='TRUE' or r["glm_warning"]],algorithms={})
for alg in ['GLM','SRE','RF']:
 rows=[r for r in summary if r['model']==alg]
 stats['algorithms'][alg]=dict(cases=len(rows),passed=sum(r["pointwise"] for r in rows),max_abs=max(r['max_abs_error'] for r in rows),over=sum(r["over"] for r in rows),n=sum(r["n"] for r in rows))
stats['rf_statistical_passes']=sum(1 for s in screen if s["RF_screen"])
stats['strict_ok']=all(r['pointwise'] for r in summary) and stats['rf_statistical_passes']==6
for f in [ref/'input-matrix.csv',ref/'fit_checks.csv',ref/'R-session.txt',root/'DataSpecies.rda',root/'bm_SRE.R',root/'biomod2_internal.R',root/'multispecies.R',root/'compare_six.py',root/'run_six.py',native/'manifest.json',*dest.glob('*')]:
 all_hashes[str(f)]=sha(f)
(dest/'summary.json').write_text(json.dumps(stats,indent=2,ensure_ascii=False,allow_nan=False))
(dest/'files.json').write_text(json.dumps(all_hashes,indent=2))
print(json.dumps(stats,ensure_ascii=False)[-1140:])
sys.exit(0 if stats["strict_ok"] else 1)
