"""Strict independent per-row, fold, seed, and species checks for the four tree families."""
import sys,os,json,csv,gzip,collections,itertools,hashlib
from pathlib import Path
import numpy as np
ROOT=Path('/work/spec/027/tree')
BASE=Path('/work/spec/all14/replays/final026')
MATRIX=ROOT.parent/'matrix_raw'
SPECIES='GuloGulo ConnochaetesGnou PantheraOnca PteropusGiganteus TenrecEcaudatus VulpesVulpes'.split()
ALGOS=['CTA','RFd','GBM','XGBOOST']
SEEDS=[42,314,2718]
HEAD=['algorithm','species','seed','source_row','fold','observed','r_prediction','profile','pixel_id']
def read(path):
    with (gzip.open(path,'rt',encoding='utf8',newline='')if path.suffix=='.gz'else path.open(encoding='utf8',newline=''))as f:return list(csv.DictReader(f))
def output(path,rows,fields=None):
    tmp=path.with_suffix(path.suffix+'.part')
    with tmp.open('w',encoding='utf8',newline='') as f:
        w=csv.DictWriter(f,fieldnames=fields or list(rows[0]));w.writeheader();w.writerows(rows)
    tmp.replace(path)
def auc(y,p):
    a=np.sort(p[y==0]);b=p[y==1]
    return float((np.searchsorted(a,b,side='left').sum()+np.searchsorted(a,b,side='right').sum())/(2.*len(a)*len(b)))
def vectors(path,sp,seed,model,ref):
    field='oof_'+model
    rows=sorted(read(path),key=lambda r:int(r['source_row']))
    assert len(rows)==len(ref)==2488
    assert all((int(r['source_row']),int(r['pixel_id']),int(r['fold']),int(r['response']))==(j,int(ref[j-2]['pixel_id']),int(ref[j-2]['fold']),int(ref[j-2]['observed']))for j,r in enumerate(rows,2))
    return np.array([float(r[field])for r in rows])
def compare(a,b,y):
    assert len(a)==len(b)==len(y) and np.isfinite(a).all() and np.isfinite(b).all()
    assert a.min()>=0 and b.min()>=0 and a.max()<=1 and b.max()<=1
    auc_r=auc(y,a);auc_native=auc(y,b)
    d=np.abs(a-b)
    corr=float(np.corrcoef(a,b)[0,1]) if np.ptp(a)>0 and np.ptp(b)>0 else None
    return dict(n=len(d),n_positive=int(y.sum()),auc_r=auc_r,auc_native=auc_native,auc_delta=abs(auc_r-auc_native),pearson=corr,
                brier_r=float(np.mean((a-y)**2)),brier_native=float(np.mean((b-y)**2)),mae=float(d.mean()),max_abs=float(d.max()),root_mse=float(np.sqrt((d*d).mean())),
                p95_abs=float(np.percentile(d,95)),above_1e_8=int((d>1e-8).sum()),above_000501=int((d>0.000501).sum()),different_at_half=int(((a>=.5)!=(b>=.5)).sum()))
def load_native():
    data=collections.defaultdict(list)
    for r in read(BASE/'all_oof.csv.gz'):data[r['species'],int(r['seed'])].append(r)
    assert len(data)==18
    return data
def inputs(sp):
    rows=read(MATRIX/(sp+'.csv'));assert len(rows)==2488 and len(set(int(r['pixel_id'])for r in rows))==2488
    source=read(Path('/work/spec/next/public6_r2')/sp/'observations.csv')
    assert all(r['species']==sp and r['presence']==rr['observed'] and r['fold']==rr['fold'] and int(rr['source_row'])==i for i,(r,rr) in enumerate(zip(source,rows,strict=True),2))
    return rows
def save_long():
    logs=[]; completed=0
    tmp=ROOT/'r_oof.csv.part'
    with tmp.open('w',encoding='utf8',newline='')as f:
        w=csv.DictWriter(f,fieldnames=HEAD);w.writeheader()
        for m in ALGOS:
            folder=ROOT/(m+'-matched')
            ledger=read(folder/'fold_log.csv')
            assert len(ledger)==90 and all(r['status']=='ok'for r in ledger)
            logs+=ledger
            for sp in SPECIES:
                refs=inputs(sp)
                for seed in SEEDS:
                    rows=read(folder/f"{m}-{sp}-{seed}-oof.csv")
                    assert len(rows)==len(refs)
                    for r,expected in zip(rows,refs):
                        assert all(r[k]==expected[k]for k in ['source_row','fold','observed','pixel_id'])
                        assert (r['algorithm'],r['species'],int(r['seed']),r['profile'])==(m,sp,seed,'matched')
                        assert 0<=float(r['r_prediction'])<=1
                    w.writerows(rows);completed+=len(rows)
    assert completed==179136
    tmp.replace(ROOT/'r_oof.csv')
    output(ROOT/'r_folds.csv',logs)
def run_comparison(label,models,reference,comparison='release',exports=None):
    output_dir=ROOT/label;output_dir.mkdir(exist_ok=True)
    current=load_native() if comparison=='release' else {}
    results=[];folds=[];summary=[]
    for m in models:
        folder=ROOT/reference[m]
        for sp in SPECIES:
            ref=inputs(sp)
            y=np.array([int(r['observed'])for r in ref])
            f=np.array([int(r['fold'])for r in ref])
            for seed in SEEDS:
                rr=read(folder/f"{m}-{sp}-{seed}-oof.csv")
                assert len(rr)==len(ref) and all(all(a[k]==b[k] for k in ['source_row','fold','observed','pixel_id']) for a,b in zip(rr,ref))
                a=np.array([float(r['r_prediction'])for r in rr])
                if comparison=='release':
                    nr=current[sp,seed]
                    assert all(int(n['pixel_id'])==int(v['pixel_id']) and int(n['source_row'])==int(v['source_row']) and n['fold']==v['fold'] and n['response']==v['observed'] for n,v in zip(nr,ref,strict=True))
                    b=np.array([float(r[m])for r in nr])
                elif comparison=='api':
                    src=ROOT/'api'/exports/f'{sp}-{seed}'/'samples.csv.gz'
                    b=vectors(src,sp,seed,m,ref)
                else:
                    src=ROOT/exports/f'{sp}-{seed}'/'samples.csv'
                    b=vectors(src,sp,seed,m,ref)
                key=dict(algorithm=m,species=sp,seed=seed,profile=rr[0]['profile'])
                net=compare(a,b,y)
                rounded=compare(np.round(a,3),b,y)
                net.update(rounded_auc_delta=rounded['auc_delta'],rounded_pearson=rounded['pearson'],rounded_max_abs=rounded['max_abs'],rounded_above_000501=rounded['above_000501'])
                results.append(key|net)
                for k in range(1,6):
                    held=f==k
                    folds.append(key|dict(fold=k)|compare(a[held],b[held],y[held]))
            selected=results[-3:]
            assert len(selected)==3 and all(r['species']==sp and r['algorithm']==m for r in selected)
            difference=sum(r['auc_delta']for r in selected)/3
            rmin=min(r['pearson'] for r in selected)if all(r['pearson']is not None for r in selected)else None
            passed=rmin is not None and difference<=.03 and rmin>=.90
            summary.append(dict(algorithm=m,species=sp,seeds=3,mean_auc_delta=difference,min_pearson=rmin,passed=passed,
                mean_mae=sum(r['mae']for r in selected)/3,max_abs=max(r['max_abs']for r in selected),
                max_rounded_abs=max(r['rounded_max_abs']for r in selected),above_1e_8=sum(r['above_1e_8']for r in selected),
                class_delta=sum(r['different_at_half']for r in selected)))
    output(output_dir/'summary.csv',summary)
    output(output_dir/'by_seed.csv',results)
    output(output_dir/'by_fold.csv',folds)
    for m in models:
        rr=[r for r in summary if r['algorithm']==m]
        print(m,sum(r['passed'] for r in rr),'of',len(rr),'max',max(r['max_abs']for r in rr),'diff rows',sum(r['above_1e_8']for r in rr))
        for r in rr:
            print(r['species'][:9],*(('NA'if r[n]is None else round(r[n],6)) for n in ('mean_auc_delta','min_pearson','max_abs','mean_mae')),r['above_1e_8'],r['passed'])
if __name__=='__main__':
    save_long()
    run_comparison('default026',ALGOS,{a:a+'-matched' for a in ALGOS})
    run_comparison('profile026',['RFd','XGBOOST'],{a:a+'-reference' for a in ['RFd','XGBOOST']},'api','base-ref')
