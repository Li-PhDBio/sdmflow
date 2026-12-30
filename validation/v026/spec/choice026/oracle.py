"""Black-box check. Only the staged QA program and synthetic input/output are used."""
from pathlib import Path
import math,json,hashlib,csv,statistics,collections
from fixture import ROOT,CLI
assert __debug__
J=lambda p: json.loads(p.read_text())
def C(p):
    with p.open(encoding="utf-8", newline="") as f:return list(csv.DictReader(f))
diff=collections.defaultdict(float)
counts=collections.Counter()
def verify(field,x,y,limit=1e-9):
    gap=abs(float(x)-float(y))
    assert math.isfinite(gap) and gap<=limit, (field,x,y,gap)
    diff[field]=max(diff[field],gap)
def quantile(x):
    x=sorted(x);at=(len(x)-1)*.1
    lo=math.floor(at); hi=math.ceil(at)
    return x[lo]*(1.-(at-lo))+x[hi]*(at-lo)

def replay(fit,obs):
    a,b=map(float,(obs['a'],obs['z']))
    raw=[max(0.,min(1.,(v-rng[0])/(rng[1]-rng[0]))) for v,rng in zip((a,b),fit['limits'])]
    # The selected original fields are a and z. dup = 2*a must never be used.
    values=[]
    for term in fit['terms']:
        k,arg=next(iter(term.items()))
        if k=="Linear":v=raw[arg]
        elif k=="Square":v=raw[arg]**2
        else: raise AssertionError(k)
        values.append(v)
    assert len(values)==len(fit['beta'])
    eta=fit['offset']+sum(c*x for c,x in zip(fit['beta'],values))
    return eta, 1./(1.+math.exp(-eta))

def fold(rows):
    train=[s for role,y,s in rows if role=='training' and y]
    vp=[s for role,y,s in rows if role=='validation' and y]
    vn=[s for role,y,s in rows if role=='validation' and not y]
    assert train and vp and vn
    cutoff=quantile(train)
    mtp=min(train)
    low=sum(v<mtp for v in vp)
    low10=sum(v<cutoff for v in vp)
    auc=sum(1 if p>n else .5 if p==n else 0 for p in vp for n in vn)/(len(vp)*len(vn))
    return dict(auc=auc,omitted10=low10,omitted_mtp=low,or10=low10/len(vp),or_mtp=low/len(vp),
                training_presences=len(train),validation_presences=len(vp),validation_negatives=len(vn),
                p10_threshold=cutoff,mtp_threshold=mtp)

def check_case(name):
    case=ROOT/name
    out=case/'out'
    doc=J(out/'metrics.json')['MAXNET']
    rows={n:r for n,r in enumerate(C(case/'input.csv'),2)}
    all_summary=[]
    for run in doc["tuning"]:
        excluded=run["holdout"]
        active={n:r for n,r in rows.items()if int(r['fold'])!=excluded}
        dest=out/run['selection']['folder']
        settings=J(dest/'selection.json')
        assert run['selection']==settings and settings['aicc_domain']=='training_background'
        observations=C(dest/'inputs.csv')
        assert sorted(int(x['source_row']) for x in observations)==sorted(active)
        assert run['n_train']==len(active)==len(observations)
        partition={int(v['source_row']):int(v['inner_fold']) for v in observations}
        candidates=C(dest/'candidates.csv')
        pred=C(dest/'predictions.csv')
        coeff=C(dest/'coefficients.csv')
        assert len(pred)==len(active)*(run['folds']+1)*len(candidates)
        assert len(candidates)==len(run['candidates'])==4
        assert len({(json.loads(c['value'])['maxnet_features'],json.loads(c['value'])['maxnet_penalty'])for c in candidates})==4
        counts['candidate_sets']+=1
        reconstructed=[]
        for record,candidate in zip(candidates,run['candidates']):
            counts['fits']+=1
            i=int(record['id'])
            assert i==candidate['id'] and candidate['value']==json.loads(record['value'])
            flist=[]
            covered=set()
            for f in range(1,run['folds']+1):
                model=J(dest/f'trial_{i:03}_inner_{f}.json')
                tpred=[v for v in pred if int(v['candidate'])==i and int(v['inner_fold'])==f]
                obs=check_model(model,tpred,f,partition,active)
                inner=fold(obs)
                flist.append(inner)
                counts['inner_folds']+=1
                given=candidate['inner'][f-1]
                for k,v in inner.items():verify(k,v,given[k])
                for v in tpred:
                    if v['partition']=='validation':
                        n=int(v['source_row']);assert n not in covered;covered.add(n)
                counts['validation_predictions']+=sum(v['partition']=='validation' for v in tpred)
            assert covered==set(active)
            metrics={}
            for key in ['auc','or10','or_mtp']:
                xs=[f[key]for f in flist]
                metrics[key]=statistics.mean(xs)
                metrics[key+'_sd']=statistics.stdev(xs)
            model=J(dest/f'trial_{i:03}_refit.json')
            saved=model['model']['fit']
            base=[v for v in pred if int(v['candidate'])==i and int(v['inner_fold'])==0]
            check_model(model,base,0,partition,active)
            beta=[float(item['coefficient']) for item in coeff if int(item['candidate'])==i]
            assert beta==saved['beta']
            k=sum(x!=0. for x in beta)
            assert k==int(record['ncoef'])==candidate['ncoef']
            metrics['ncoef']=k
            # Direct exponentials and an explicit normalization, rather than a
            # log-sum-exp implementation. Intensities are bounded in this fixture.
            intensity={n:math.exp(replay(saved,r)[0]) for n,r in active.items()}
            positives=[intensity[n]for n,r in active.items()if int(r['response'])]
            background=[intensity[n]for n,r in active.items()if not int(r['response'])]
            n=len(positives)
            assert n==candidate['presence_n'] and len(background)==candidate['background_n']
            den=n-k-1
            counts[f'denominator_{den if den<=1 else "normal"}']+=1
            if den<=0 or not saved['converged']:
                assert candidate.get("aicc") is None and record['aicc']==""
                assert candidate.get("delta_aicc") is None and candidate.get("aic_weight") is None
                assert not candidate['eligible']
                assert candidate['aicc_status']==('insufficient_presences' if saved['converged'] else 'refit_not_converged')
                counts['undefined_ic']+=1
            else:
                normalizer=math.fsum(background)
                ll=math.fsum(math.log(v/normalizer) for v in positives)
                metrics.update(log_likelihood=ll,log_normalizer=math.log(normalizer),
                               aic=2*k-2*ll,aicc=2*k-2*ll+2*k*(k+1)/den)
                assert candidate['eligible']
                counts['finite_ic']+=1
            for key,number in metrics.items():
                verify(key,number,candidate[key]);verify(key,number,record[key])
            reconstructed.append({'id':i,**metrics,'den':den})
        available=[q for q in reconstructed if 'aicc'in q]
        lo=min(q['aicc']for q in available)
        weights=[math.exp(-(q['aicc']-lo)*.5)for q in available]
        for c,w in zip(available,weights):
            index=c['id']-1
            for provided in [run['candidates'][index],candidates[index]]:
                verify('delta_aicc',c['aicc']-lo,provided['delta_aicc'])
                verify('aic_weight',w/sum(weights),provided['aic_weight'])
        order=settings['order']
        ranked=sorted(available,key=lambda q:tuple((-q[k]if k=='auc'else q[k])for k in order)+(q['id'],))
        for rank,q in enumerate(ranked,1):
            index=q['id']-1
            assert run['candidates'][index]['rank']==rank==int(candidates[index]['rank'])
            assert (rank==1)==run['candidates'][index]['selected']==(candidates[index]['selected']=='true')
        best=ranked[0]['id']
        assert best==settings['winner_id']
        assert run['chosen']==run['candidates'][best-1]['value']
        member=out/'models.json' if excluded==0 else out/'folds'/f'RUN{excluded}'/'MAXNET/models.json'
        assert J(member)['fits'][0]==J(dest/f'trial_{best:03}_refit.json')['model']
        counts['correct_rank_and_formal_winner']+=1
        all_summary.append(dict(holdout=excluded,order=order,winner=best,parameters=run["chosen"],
                                candidate_rows=reconstructed))
    return all_summary

def check_model(model,table,f,partition,active):
    assert not model['formal_member']
    assert model['model']['kind']=='Selected'
    transformation=model['model']['selection']
    assert transformation['original']==['a','dup','z'] and transformation['indices']==[0,2]
    assert transformation['retained']==['a','z'] and transformation['removed'][0]['variable']=='dup'
    fit=model['model']['fit']
    assert fit['kind']=='MaximumEntropy'
    train=[r for n,r in active.items()if partition[n]!=f]
    assert len(train)==transformation['n_train']
    for key,limits in zip(['a','z'],fit['limits']):
        values=[float(row[key])for row in train]
        verify('training_feature_min',min(values),limits[0])
        verify('training_feature_max',max(values),limits[1])
    counts['screened_models']+=1
    assert sorted(int(row['source_row'])for row in table)==sorted(active)
    parts=[]
    for record in table:
        n=int(record['source_row'])
        assert int(record['pixel_id'])==n-2
        y=int(active[n]['response'])
        assert float(record['response'])==y
        role='refit' if f==0 else 'validation' if partition[n]==f else 'training'
        assert record['partition']==role
        eta,prob=replay(fit,active[n])
        verify('log_raw',eta,record['log_raw'])
        verify('score',prob,record['score'])
        parts.append((role,y,prob))
        counts['row_predictions']+=1
    return parts

if __name__=='__main__':
    runs={name:check_case(name) for name in ['main','denom0','denom1','changed_hold','changed_external','within','flipped']}
    base=J(ROOT/'main/out/metrics.json')['MAXNET']
    sensitivity={}
    for variant in ['changed_hold','changed_external','flipped']:
        source='within' if variant=='flipped' else 'main'
        base=J(ROOT/source/'out/metrics.json')['MAXNET']
        m=J(ROOT/variant/'out/metrics.json')['MAXNET']
        if variant=='changed_hold':
            assert base['tuning'][0]==m['tuning'][0]
            assert base['folds'][0]['validation']!=m['folds'][0]['validation']
        else:
            assert base['tuning']==m['tuning']
            if variant=="flipped":
                assert base["evaluation"]!=m["evaluation"]
                assert abs(base["evaluation"]["raw"]["AUCroc"]-m["evaluation"]["raw"]["AUCroc"])>.5
            else:
                assert base["evaluation"]["raw"]["AUCroc"]==m["evaluation"]["raw"]["AUCroc"]==.5
        metric=lambda v: (v["folds"][0]["validation"] if variant=="changed_hold" else v["evaluation"])["raw"]["AUCroc"]
        sensitivity[variant]=[metric(base),metric(m)]
        verify("reversed_auc",metric(base)+metric(m),1.0)
        dirs=[1]if variant=='changed_hold'else[0,1,2,3]
        for k in dirs:
            a=ROOT/source/'out/folds/selection/MAXNET'/f'RUN{k}'
            b=ROOT/variant/'out/folds/selection/MAXNET'/f'RUN{k}'
            for path in a.iterdir():
                assert path.read_bytes()==(b/path.name).read_bytes()
                counts['unchanged_evidence_files']+=1
    out=dict(sensitivity=sensitivity,cli=str(CLI),sha256=hashlib.sha256(CLI.read_bytes()).hexdigest(),counts=dict(counts),max_abs_error=dict(diff),runs=runs)
    (ROOT/'numeric.json').write_text(json.dumps(out,indent=2))
    print('OK',dict(counts),dict(diff))
