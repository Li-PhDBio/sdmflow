"""Verify the complete pooled table independently by tied midranks and readback hashes."""
from client import *
import gzip,collections,math
import numpy as np

def rows(name):
    with Path(name).open(encoding="utf8",newline="") as f:return list(csv.DictReader(f))
def alternative(y,v):
    labels=np.asarray(y,dtype=bool); values=np.asarray(v,dtype=float)
    unique,inv,counts=np.unique(values,return_inverse=True,return_counts=True)
    inv=inv.reshape(-1)
    mid=np.cumsum(counts)-(counts-1)/2
    p=int(labels.sum());q=len(y)-p
    auc=(float(mid[inv][labels].sum())-.5*p*(p+1))/(p*q)
    brier=math.fsum((a-int(b))**2 for a,b in zip(v,y))/len(y)
    return auc,brier
def audit():
    summary=json.loads(Path('summary.json').read_text())
    assert summary['missing']==[] and summary['verified']==len(MODELS)*18
    scores=rows('scores.csv'); folds=rows('folds.csv')
    runrows=rows('runs.csv'); pairs=rows('seed_pairs.csv'); stability=rows('stability.csv')
    assert (len(scores),len(folds),len(pairs),len(stability))==(len(MODELS)*18,len(MODELS)*90,len(MODELS)*18,len(MODELS)*6)
    assert len({(s['species'],s['model'],int(s['seed']))for s in scores})==len(MODELS)*18
    assert len({(s['species'],s['model'],int(s['seed']),int(s['fold']))for s in folds})==len(MODELS)*90
    assert len({r['run_id']for r in runrows})==len(runrows)
    assert not any(x['status']=='running'for x in runrows)
    valid=[r for r in runrows if r['verified']=='True']
    assert all(r['status']=='completed' and int(r['max_active'])<=2 for r in valid)
    assert all(int(r['reused_folds'])==0 and int(r['reused_full'])==0 for r in valid)
    assert len(list(ROOT.glob("*/fold-readback/*.csv.gz")))==len(MODELS)*90
    assert all(s['replicates']=='3' and s['pairs']=='3' for s in stability)
    expected={(sp,sd,m) for sp in NAMES for sd in SEEDS for m in MODELS}
    ref={(r['species'],int(r['seed']),r['model']):r for r in scores}
    assert set(ref)==expected
    auc_err=brier_err=0.
    nrows=0
    cohorts={}
    with gzip.open("all_oof.csv.gz","rt",encoding="utf8",newline='')as fh:
        reader=csv.DictReader(fh)
        for sp in NAMES:
            original=rows(SOURCE/sp/"observations.csv")
            for sd in SEEDS:
                group=[next(reader)for _ in range(len(original))]
                assert len(group)==2488
                assert len({x['pixel_id'] for x in group})==2488
                assert all(r['species']==sp and int(r['seed'])==sd and r['response']==raw['presence'] and r['fold']==raw['fold'] and int(r['source_row'])==i for i,(raw,r) in enumerate(zip(original,group),2))
                labels=[int(r['response']) for r in group]
                nrows+=len(group)
                for m in MODELS:
                    values=[float(r[m])for r in group]
                    assert all(0.<=v<=1. for v in values)
                    u,v=alternative(labels,values)
                    row=ref[sp,sd,m]
                    assert digest(np.array(values,dtype='<f8').tobytes())==row['oof_sha256_f64le']
                    auc_err=max(auc_err,abs(u-float(row['auc'])))
                    brier_err=max(brier_err,abs(v-float(row['brier'])))
                    cohorts[sp,sd,m]=np.array(values)
        assert next(reader,None) is None
    assert nrows==44784 and max(auc_err,brier_err)<1e-12
    correrr=0.
    for r in pairs:
        x,y=[cohorts[r['species'],int(r[k]),r['model']] for k in ('seed_a','seed_b')]
        u=x-x.mean();v=y-y.mean()
        if r['pearson']:
            correrr=max(correrr,abs(float(r['pearson'])-float((u@v)/np.sqrt((u@u)*(v@v)))))
        else:assert u@u==0. or v@v==0.
    assert correrr<1e-12
    seed_diff=collections.defaultdict(list)
    for r in stability:
        seed_diff[r["model"]].append(bool(r["identical_all"]=="True"))
    assert len(seed_diff)==len(MODELS)
    names=sorted([x.name for x in ROOT.iterdir() if x.is_file() and x.name not in ('audit.json','evidence_files.sha256')])
    for file in ROOT.rglob('*'):
        if not file.is_file():continue
        data=gzip.decompress(file.read_bytes()) if file.suffix=='.gz' else file.read_bytes()
        assert key().encode() not in data
    metadata=dict(timestamp=stamp(),independent_auc_max_delta=auc_err,independent_brier_max_delta=brier_err,
       independent_pearson_max_delta=correrr,complete_runs=len(valid),n_rows=nrows,n_predictions=nrows*len(MODELS),
       archived_fold_files=len(folds),fold_prediction_rows=len(folds)*2488,raw_predictor_checks=18*2488*5,
       reused_fits=sum(int(r['reused_folds'])+int(r['reused_full']) for r in valid),
       seed_identical_by_model={m:sum(ss) for m,ss in seed_diff.items()},redaction_ok=True,
       peak_workers=max(int(r["max_active"])for r in valid),nonfailure_rows=len(scores),
       provenance='Read-only public input references, dedicated Docker 0.29.0 browser candidate. API train→completed→artifact readback. No external model comparison.',
       counts=dict(warning_models=dict(collections.Counter(r["member"].split("_")[-1] for r in rows("convergence.csv"))),
                   min_fold_presences=min(int(r['n_positive'])for r in folds),max_fold_presences=max(int(r['n_positive'])for r in folds)),
       method=dict(auc='P(score_positive>score_negative)+0.5*P(tie), checked by tied midranks.',brier='Mean squared score against 0/1 labels. Individual values are not assumed to be calibrated probabilities.',
         null_brier='Per-fold constant estimated from prevalence of that fold training subset; concatenate held predictions to score.',
         stability='Three unordered cross-seed pairs within each species and algorithm. Fixed user folds. Pairwise Pearson undefined for a constant prediction. SD uses denominator n-1.',
         warning='Reaching an iteration limit is not convergence. No R equivalence or field generalization claim.'),
       root_sha256={n:digest((ROOT/n).read_bytes())for n in names})
    save("audit.json",metadata)
    manifest=[(digest(f.read_bytes()),str(f.relative_to(ROOT)))for f in sorted(ROOT.rglob("*")) if f.is_file() and f.name!="evidence_files.sha256"]
    (ROOT/'evidence_files.sha256').write_text(''.join(f"{h}  {name}\n"for h,name in manifest),encoding="utf8")
    print({k:v for k,v in metadata.items() if k not in ('root_sha256','method','provenance')})
    print("manifest files",len(manifest))
if __name__=='__main__':audit()
