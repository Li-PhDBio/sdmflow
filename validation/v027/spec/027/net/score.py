"""Join by source identity, never a sorted-row assumption. Report OOF AUC, Pearson, MAE."""
from pathlib import Path
import csv,gzip,math,sys,statistics,json
import numpy as np
home=Path("/work/spec/027/net")
assert Path.cwd()==home
ref=Path("/work/spec/all14/replays/final026/all_oof.csv.gz")
species=sorted(f.stem for f in Path("/work/spec/027/matrix_raw").glob("*.csv"))
seeds=[42,314,2718]
def auc(y,p):
    order=np.argsort(p)
    vals,inv,counts=np.unique(p,return_inverse=True,return_counts=True)
    midranks=counts.cumsum()-(counts-1)/2
    n1=y.sum()
    return (midranks[inv][y].sum()-n1*(n1+1)/2)/(n1*(len(p)-n1))
def score(y,p,q):
    r=auc(y,p);s=auc(y,q)
    d=abs(q-p)
    corr=float(np.corrcoef(q,p)[0,1]) if np.ptp(q)>0 and np.ptp(p)>0 else None
    return dict(r_auc=r,rust_auc=s,auc_diff=abs(r-s),pearson=corr,mae=d.mean(),max_abs=d.max(),rmse=np.sqrt(np.mean(d*d)),r_distinct=len(np.unique(p)),rust_distinct=len(np.unique(q)))
def write(name,rows):
    assert rows
    t=home/(name+".partial")
    with t.open('w',newline='')as f:
        out=csv.DictWriter(f,fieldnames=list(rows[0]))
        out.writeheader()
        out.writerows(rows)
    t.rename(home/name)
def all_reference():
    data=[]
    for alg in ['ANN','DNN']:
        for folder in sorted((home/'outputs'/alg).glob('*')):
            if not folder.is_dir():continue
            for sp in species:
                for seed in seeds:
                    folds=[folder/sp/(str(seed)+'-'+str(k)+'.csv')for k in range(1,6)]
                    if not all(i.exists() for i in folds):continue
                    block=[]
                    for k,t in enumerate(folds,1):
                        with t.open()as f:part=list(csv.DictReader(f))
                        assert all(r['algorithm']==alg and r['profile']==folder.name and r['species']==sp and int(r['seed'])==seed and int(r['fold'])==k and 0<=float(r['r_prediction'])<=1 for r in part)
                        block.extend(part)
                    block.sort(key=lambda r:int(r['source_row']))
                    assert [int(r['source_row'])for r in block]==list(range(2,2490))
                    data.extend(block)
    write('r_oof.csv',data)
    return data
def evaluate(rust_path,tag):
    data=all_reference()
    variants={}
    for r in data:
        variants.setdefault((r['algorithm'],r['profile'],r['species'],r['seed']),[]).append(r)
    with (gzip.open(rust_path,'rt')if str(rust_path).endswith('.gz') else open(rust_path)) as f:
        original={(r['species'],r['seed'],r['source_row']):r for r in csv.DictReader(f)}
    stats=[]
    for (a,mode,sp,seed),obs in variants.items():
        joined=[original[(sp,seed,r['source_row'])] for r in obs]
        assert all(int(r['fold'])==int(x['fold']) and int(r['observed'])==int(x['response'])and r['source_row']==x['source_row'] for r,x in zip(obs,joined))
        y=np.array([int(r['observed'])for r in obs],dtype=bool)
        p=np.array([float(r['r_prediction'])for r in obs])
        q=np.array([float(r[a])for r in joined])
        stats.append(dict(algorithm=a,profile=mode,species=sp,seed=seed,**score(y,p,q)))
    write(tag+'_by_seed.csv',stats)
    out=[]
    for a,mode,sp in sorted(set((r['algorithm'],r['profile'],r['species'])for r in stats)):
        subset=[r for r in stats if (r['algorithm'],r['profile'],r['species'])==(a,mode,sp)]
        worst=min(r['pearson']for r in subset) if all(r['pearson']is not None for r in subset)else None
        mean=statistics.mean(r['auc_diff']for r in subset)
        out.append(dict(algorithm=a,profile=mode,species=sp,seeds=len(subset),mean_abs_auc=mean,min_pearson=worst,
           passed=len(subset)==3 and worst is not None and worst>=.90 and mean<=.03,
           mean_mae=statistics.mean(r['mae']for r in subset),max_abs=max(r['max_abs']for r in subset)))
    write(tag+'_by_species.csv',out)
    for r in out:
        print(r['algorithm'],r['profile'],r['species'],round(r['mean_abs_auc'],5), round(r['min_pearson'],5) if r['min_pearson']is not None else 'NA',r['passed'])
if __name__=='__main__':evaluate(ref,'baseline026')
