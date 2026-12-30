from pathlib import Path
import os,sys,time,json,hashlib,csv,subprocess,statistics
from score import home,write,auc,score,seeds,species,np
from collections import defaultdict
root=Path('/work/spec/027')
layers=[Path('/work/public-reference/biomod2/current')/('bio'+str(i)+'.tif') for i in (3,4,7,11,12)]
def sha(p): return hashlib.sha256(p.read_bytes()).hexdigest()
def read(p):
    with p.open()as stream:return list(csv.DictReader(stream))
def plan(kind):
    if kind=='ann':
        return 'ANN',{'parameters':dict(ann_units=6,ann_optimizer='nnet',decay=.05,epochs=300)}
    if kind in ('matched','population'):
        return 'DNN',{'parameters':dict(dnn_layers=[16,8],dnn_activation='tanh',dnn_optimizer='adam',learning_rate=.01,epochs=80,batch=32,dnn_sample_sd=(kind=='matched'),decay=0.,torch_cpu=True)}
    assert kind in ('cito_lower','cito_default')
    return 'DNN',{'dnn_recipe':kind}
def fit(artifact,kind,sp,s):
    cli=root/artifact
    a,overrides=plan(kind)
    folder=home/'native'/artifact/kind/sp/str(s)
    result=folder/'out'
    data=root/'matrix_raw'/(sp+'.csv')
    entry=Path('/work/spec/next/public6_r2')/sp/'observations.csv'
    hashes={str(p):sha(p) for p in [*layers,data,entry,cli]}
    cfg={'observations':str(entry),'layers':list(map(str,layers)),'models':[a],'response':'binary','cv':'user',
          'weights':'uniform','importance_reps':0,'seed':s,'workers':1,'cutoff':.5,**overrides}
    proof=folder/'verification.json'
    if not proof.exists():
        folder.mkdir(parents=True)
        (folder/'case.json').write_text(json.dumps(cfg,indent=2))
        t=time.perf_counter()
        with (folder/'run.log').open('w')as stream:
            proc=subprocess.run([str(cli),'--project','case.json','out'],cwd=folder,text=True,stdout=stream,stderr=subprocess.STDOUT,timeout=600)
        duration=time.perf_counter()-t
        assert proc.returncode==0,(folder/'run.log').read_text()[-430:]
        audit=json.loads((result/'audit.json').read_text())
        assert audit['reused_folds']==audit['reused_full']==0 and audit['status']=='complete'
        assert all(sha(Path(p))==value for p,value in hashes.items())
        proof.write_text(json.dumps({'hashes':hashes,'elapsed':duration},indent=2))
    assert json.loads(proof.read_text())['hashes']==hashes and json.loads((folder/'case.json').read_text())==cfg
    expected=read(data);actual=read(result/'samples.csv')
    assert len(actual)==len(expected)==2488
    actual.sort(key=lambda x:int(x['source_row']))
    for r,row in zip(expected,actual):
        assert row['source_row']==r['source_row'] and row['fold']==r['fold'] and float(row['response'])==int(r['observed'])
        assert max(abs(float(row['var_'+v.stem])-float(r[v.stem]))for v in layers)<1e-9
    if a=='ANN':
        reports=[]
        for k in range(6):
            doc=json.loads((result/(f'folds/RUN{k}/ANN'if k else '')/'models.json').read_text())
            meta=doc['fits'][0]['nnet']
            assert meta['limit']==300
            reports.append(dict(fold=k,**meta))
        (folder/'fits.json').write_text(json.dumps(reports,indent=2))
    print(artifact,kind,sp,s,round(json.loads(proof.read_text())['elapsed'],2),flush=True)
    return [dict(algorithm=a,species=sp,seed=s,source_row=r['source_row'],fold=r['fold'],observed=r['response'],rust_prediction=r['oof_'+a],profile='matched' if kind=='ann'else kind)for r in actual]
def reduce(artifact,kind,rows):
    prefix=f'native_{artifact}_{kind}'
    write(prefix+'_oof.csv',rows)
    lookup=defaultdict(list)
    for r in rows:lookup[r['species'],r['seed']].append(r)
    a=rows[0]['algorithm']
    profiles=sorted(p.name for p in (home/'outputs'/a).glob('*')if p.is_dir())
    results=[]
    for profile in profiles:
        for (sp,s),items in lookup.items():
            files=[home/'outputs'/a/profile/sp/(str(s)+'-'+str(k)+'.csv') for k in range(1,6)]
            if not all(f.exists()for f in files):continue
            rdata={r['source_row']:r for f in files for r in read(f)}
            assert len(rdata)==len(items)==2488
            assert all(rdata[row['source_row']]['fold']==row['fold']for row in items)
            y=np.array([int(float(r['observed']))for r in items],dtype=bool)
            p=np.array([float(rdata[row['source_row']]['r_prediction'])for row in items])
            q=np.array([float(r['rust_prediction'])for r in items])
            assert np.all(np.isfinite(q))
            results.append(dict(algorithm=a,species=sp,seed=s,profile=profile,**score(y,p,q)))
    if not results:return
    write(prefix+'_by_seed.csv',results)
    summary=[]
    for mode,sp in sorted(set((r['profile'],r['species'])for r in results)):
        group=[r for r in results if r['profile']==mode and r['species']==sp]
        rmin=min(r['pearson'] for r in group) if all(r['pearson']is not None for r in group)else None
        diff=statistics.mean(r['auc_diff'] for r in group)
        summary.append(dict(algorithm=a,profile=mode,species=sp,seeds=len(group),mean_abs_auc=diff,min_pearson=rmin,
                       passed=len(group)==3 and rmin is not None and rmin>=.9 and diff<=.03,
                       mae=statistics.mean(r['mae']for r in group),max_abs=max(r['max_abs']for r in group)))
        if mode==rows[0]['profile']:print(summary[-1],flush=True)
    write(prefix+'_by_species.csv',summary)
if __name__=='__main__':
    artifact,kind,*names=sys.argv[1:]
    assert artifact.startswith('cli-') and '/' not in artifact
    seq=names or species
    assert all(x in species for x in seq)
    runs=[i for sp in seq for seed in seeds for i in fit(artifact,kind,sp,seed)]
    reduce(artifact,kind,runs)
