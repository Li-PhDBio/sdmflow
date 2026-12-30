"""Combine verified seed-specific records, with separate denominators for each metric."""
from verify import *
from itertools import combinations
from statistics import mean,stdev
def write_csv(file,rows):
    if not rows:return
    tmp=ROOT/(file+'.part')
    fields=list(dict.fromkeys(k for row in rows for k in row))
    with tmp.open('w',encoding='utf8',newline='') as f:
        writer=csv.DictWriter(f,fieldnames=fields)
        writer.writeheader()
        for row in rows:
            assert all(not isinstance(v,float) or math.isfinite(v) for v in row.values()),row.get('model')
            writer.writerow(row)
    tmp.replace(ROOT/file)
def summarize():
    cases={};scores=[];folds=[];alerts=[];seeds=[];warnings=[];stability=[];runs=[];probs={}
    for state_file in sorted(ROOT.glob("*/state.json")):
        folder=state_file.parent
        state=json.loads(state_file.read_text())
        ok=folder/'verified.json'
        info=dict(species=state["name"],seed=state["seed"],profile=state["label"],run_id=state.get('id'),status=state["status"],verified=ok.exists(),message=state.get('message',state.get('error','')),started=state['started'],ended=state.get('ended'))
        if not ok.is_file():
            runs.append(info)
            continue
        report=json.loads(ok.read_text());audit=met(folder,'audit.json');p=met(folder,'project.json')
        assert state['status']=='completed' and report['archives'] is True
        assert all(audit['execution'][k]<=2 for k in ('worker_limit','peak_active'))
        assert p['bias_layer'] is None if 'bias_layer' in p else True
        assert p['seed']==state['seed']
        assert all(p[k]==setting for k,setting in SETTINGS.items())
        info.update(jobs=audit['execution']['jobs'],max_active=audit['execution']['peak_active'],reused_folds=audit.get("reused_folds"),reused_full=audit.get("reused_full"),warnings=len(report['warnings']),predictor_error=max(v for key,v in report['input_deltas'].items() if key.startswith('var_')))
        runs.append(info)
        sp=report['name']; seed=report['seed']
        ref=reference(sp); n=len(ref['response'])
        y,fold=ref["response"],ref["fold"]
        null=np.zeros(len(y),dtype=float)
        for f in range(1,6):
            null[fold==f]=float(y[fold!=f].mean())
        baseline=float(np.mean((null-y)**2))
        samples=ordered(records(read(folder,'samples.csv')),n)
        for row in report['algorithms']:
            rank_key=(sp,seed,row['model'])
            assert rank_key not in cases,rank_key
            cases[rank_key]=row
            row['prevalence']=row['n_positive']/row['n']
            row['fold_train_prevalence_brier']=baseline
            row['brier_skill']=1.-row['brier']/baseline
            row['worse_than_fold_prevalence']=row['brier']>baseline
            probabilities=np.asarray([float(r['oof_'+row['model']])for r in samples])
            assert len(probabilities)==row['archive_n']==row['n_oof_valid']==row['n']==2488
            probs[rank_key]=probabilities
            row['oof_sha256_f64le']=digest(probabilities.astype('<f8').tobytes())
            local=[f for f in report['folds']if f['model']==row['model']]
            assert len(local)==5 and sum(f['n']for f in local)==n
            weighted=sum(f['n']*f['brier']for f in local)/n
            assert abs(row['brier']-weighted)<1e-13
            scores.append(row)
            if row['worse_than_fold_prevalence'] or row['flag_auc_under_half'] or row['warning_fits'] or row['oof_distinct']==1:alerts.append(row)
        folds.extend(report['folds'])
        warnings.extend([dict(species=sp,seed=seed,run_id=state['id'],**w) for w in report['warnings']])
    scores.sort(key=lambda x:(NAMES.index(x['species']),MODELS.index(x['model']),SEEDS.index(x['seed'])))
    missing=[dict(species=s,seed=t,model=m) for s in NAMES for t in SEEDS for m in MODELS if (s,t,m) not in cases]
    write_csv("runs.csv",runs)
    write_csv("scores.csv",scores)
    write_csv("folds.csv",folds)
    if warnings:
        write_csv("convergence.csv",warnings)
    else:
        (ROOT/'convergence.csv').write_text("species,seed,run_id,run,member,status,iterations,limit,final_change,tolerance\n")
    write_csv("flags.csv",alerts)
    for sp in NAMES:
        for m in MODELS:
            included=[t for t in SEEDS if (sp,t,m) in cases]
            if len(included)<2:continue
            data=[cases[(sp,t,m)]for t in included]
            assert len({row['profile'] for row in data})==1
            pair_rows=[]
            for a,b in combinations(included,2):
                x,y=probs[sp,a,m],probs[sp,b,m]
                absdiff=np.abs(x-y)
                r=None if x.min()==x.max() or y.min()==y.max() else float(np.corrcoef(x,y)[0,1])
                if r is not None and np.array_equal(x,y):r=1.0
                pair=dict(species=sp,model=m,seed_a=a,seed_b=b,n=len(x),identical=bool(np.array_equal(x,y)),pearson=r,correlation_status="ok" if r is not None else "constant_prediction",mean_abs_diff=float(absdiff.mean()),max_abs_diff=float(absdiff.max()),auc_abs_diff=abs(cases[sp,a,m]['auc']-cases[sp,b,m]['auc']),brier_abs_diff=abs(cases[sp,a,m]['brier']-cases[sp,b,m]['brier']))
                pair_rows.append(pair);seeds.append(pair)
            corr=[r['pearson'] for r in pair_rows if r['pearson'] is not None]
            ss=dict(species=sp,model=m,replicates=len(included),n=data[0]['n'],n_positive=data[0]['n_positive'],n_negative=data[0]['n_negative'])
            for field in ('auc','brier','brier_skill'):
                v=[r[field] for r in data]
                ss.update({field+'_mean':mean(v),field+'_sd':stdev(v),field+'_min':min(v),field+'_max':max(v),field+'_range':max(v)-min(v)})
            ss.update(pairs=len(pair_rows),valid_correlations=len(corr),min_pearson=min(corr) if corr else None,pred_mae_mean=mean(z['mean_abs_diff'] for z in pair_rows),pred_max_abs_diff=max(z['max_abs_diff']for z in pair_rows),identical_all=all(z['identical']for z in pair_rows),warning_fits=sum(z['warning_fits']for z in data),below_baseline_runs=sum(z['worse_than_fold_prevalence']for z in data))
            stability.append(ss)
    write_csv('seed_pairs.csv',seeds)
    write_csv('stability.csv',stability)
    for dimension,categories in [('species',NAMES),('model',MODELS)]:
        grouped=[]
        for name in categories:
            ss=[s for s in scores if s[dimension]==name]
            rr=[s for s in stability if s[dimension]==name]
            if not ss:continue
            defined=[s['min_pearson']for s in rr if s['min_pearson'] is not None]
            g={dimension:name}
            if dimension=='species':g.update(n=ss[0]['n'],n_positive=ss[0]['n_positive'],prevalence=ss[0]['prevalence'],null_brier=ss[0]['fold_train_prevalence_brier'])
            g.update(runs=len(ss),auc_mean=mean(s['auc']for s in ss),auc_min=min(s['auc'] for s in ss),auc_max=max(s['auc']for s in ss),brier_mean=mean(s['brier'] for s in ss),brier_min=min(s['brier'] for s in ss),brier_max=max(s['brier'] for s in ss),worse_than_prevalence=sum(s['worse_than_fold_prevalence'] for s in ss),warning_fits=sum(s['warning_fits']for s in ss),seed_groups=len(rr),identical_groups=sum(s['identical_all']for s in rr),min_pearson=min(defined)if defined else None,max_seed_auc_range=max([s['auc_range']for s in rr],default=None))
            grouped.append(g)
        write_csv('by_'+dimension+'.csv',grouped)
    if not missing:
        part=ROOT/'all_oof.csv.gz.part'
        with gzip.open(part,'wt',encoding='utf8',newline='')as f:
            w=csv.writer(f);w.writerow(['species','seed','source_row','pixel_id','fold','response',*MODELS])
            for sp in NAMES:
                ref=reference(sp)
                for t in SEEDS:
                    for i in range(len(ref['response'])):
                        w.writerow([sp,t,ref['source_row'][i],ref['pixel_id'][i],ref['fold'][i],ref['response'][i],*[float(probs[sp,t,m][i])for m in MODELS]])
        part.replace(ROOT/'all_oof.csv.gz')
    summary=dict(at=stamp(),version="0.27.0",source="dedicated Docker publication image API",species=NAMES,models=MODELS,seeds=SEEDS,
                 expected=len(MODELS)*18,verified=len(scores),folds=len(folds),fits=sum(s.get('jobs',0)for s in runs),oof=sum(s['n_oof_valid']for s in scores),archive_verified=sum(s['archive_n']for s in scores),run_count=len(runs),failed_runs=[r for r in runs if r['status']in ('failed','submit_failed','cancelled')],missing=missing,
                 verification_errors=[f.name for f in ROOT.glob('*failure-*.json')],max_auc_delta=max(s['auc_abs_delta']for s in scores),max_fold_auc_delta=max(s['auc_abs_delta']for s in folds),max_archive_oof_delta=max(s['archive_abs_delta']for s in scores),
                 max_predictor_error=max(r.get('predictor_error',0)for r in runs),warnings=dict(collections.Counter(w['status']for w in warnings)),auc_lt_half=sum(s['flag_auc_under_half']for s in scores),constant=sum(s["oof_distinct"]==1 for s in scores),worse_than_prevalence=sum(s['worse_than_fold_prevalence']for s in scores),pair_count=len(seeds),unavailable_pearson=sum(s['pearson']is None for s in seeds),stability_groups=len(stability),identical_groups=sum(s['identical_all']for s in stability),variance_criteria='Descriptive only. No independent performance/reproducibility pass threshold.',
                 pooled_auc_range=[min(s['auc']for s in scores),max(s['auc']for s in scores)],pooled_brier_range=[min(s['brier']for s in scores),max(s['brier']for s in scores)],profile=SETTINGS)
    for key in ['auc_range','brier_range','pred_max_abs_diff','min_pearson']:
        rg=[s for s in stability if s.get(key)is not None]
        if rg:summary['extreme_'+key]={field:((min if key=='min_pearson'else max)(rg,key=lambda s:s[key]))[field] for field in ['species','model',key]}
    save('summary.json',summary)
    print({k:v for k,v in summary.items() if k not in ['species','models','missing','profile','variance_criteria']})
    return summary
if __name__=='__main__':summarize()
