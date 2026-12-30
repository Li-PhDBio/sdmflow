"""Single-worker convergence check. Every condition gets a new cache and result path."""
from pathlib import Path
import os, sys, hashlib,json,csv,subprocess,time,resource,statistics,math
home=Path(__file__).resolve().parent
assert home==Path('/work/spec/choice026/convergence')
cli=Path('/work/spec/next/test-cli-026a')
inputs=Path('/work/spec/next/public6_r2')
climate=Path('/work/public-reference/biomod2/current')
layers=[climate/('bio'+str(i)+'.tif') for i in (3,4,7,11,12)]
os.environ.update(OMP_NUM_THREADS='1',RAYON_NUM_THREADS='1',OPENBLAS_NUM_THREADS='1',MKL_NUM_THREADS='1',NUMEXPR_NUM_THREADS='1',PYTHONDONTWRITEBYTECODE='1',HOME=str(home),TMPDIR=str(home))
def sha(f):return hashlib.sha256(f.read_bytes()).hexdigest()
def read(f):return json.loads(f.read_text())
def rows(f):
    with f.open()as stream:return list(csv.DictReader(stream))
def run(name,budget,restart):
    label=('restart' if restart else 'plain')+str(budget)
    d=home/name/label
    if (d/'proof.json').is_file(): return read(d/'proof.json')
    d.mkdir(parents=True)
    src=inputs/name/'observations.csv'
    before={str(f):sha(f) for f in [src,*layers]}
    cfg={'observations':str(src),'layers':list(map(str,layers)),'models':['MAXNET'],'response':'binary',
         'cv':'user','weights':'uniform','importance_reps':0,'seed':42,'workers':1,'cutoff':.5}
    if restart or budget!=600:cfg['parameters']={'maxnet_iterations':budget,'maxnet_restart':restart}
    (d/'case.json').write_text(json.dumps(cfg,indent=2))
    print('start',name,label,flush=True)
    us=resource.getrusage(resource.RUSAGE_CHILDREN)
    t=time.perf_counter()
    proc=subprocess.run([str(cli),'--project','case.json','out'],cwd=d,text=True,capture_output=True,timeout=600)
    elapsed=time.perf_counter()-t
    used=resource.getrusage(resource.RUSAGE_CHILDREN)
    cpu=(used.ru_utime+used.ru_stime)-(us.ru_utime+us.ru_stime)
    (d/'run.log').write_text(f'exit={proc.returncode} wall={elapsed} cpu={cpu}\n'+proc.stdout+'\n'+proc.stderr)
    assert proc.returncode==0,proc.stderr[-300:]
    out=d/'out'
    audit=read(out/'audit.json')
    assert audit['reused_folds']==audit['reused_full']==0 and audit['status']=='complete'
    assert {str(f):sha(f) for f in [src,*layers]}==before
    report=read(out/'metrics.json')['MAXNET']
    fits=[]
    for f in [*report['folds'],report]:
        row=dict(f['convergence'],fold=f.get('fold',0))
        assert row['limit']==budget and row['adaptive_restart']==restart and row['tolerance']==1e-6
        assert row['converged']==(row['final_change']<1e-6 and row['iterations']>=22)
        if not row['converged']:assert row['iterations']==budget
        assert f['effective_settings']['parameters']['maxnet_penalty']==1
        fits.append(row)
    records=rows(out/'samples.csv')
    reference=rows(src)
    assert len(records)==len(reference)==2488
    for r in records:
        identity=reference[int(r['source_row'])-2]
        assert r['fold']==identity['fold'] and float(r['response'])==float(identity['presence'])
    assert len(fits)==6
    n=sum(row['converged'] for row in fits)
    warnings=out/'convergence_warnings.csv'
    assert (len(rows(warnings)) if warnings.exists()else 0)==6-n
    passed=report['out_of_fold']['raw']
    rec={'name':name,'budget':budget,'restart':restart,'label':label,'elapsed':elapsed,'cpu':cpu,
         'converged':n,'fit_count':len(fits),'iterations':sum(r['iterations']for r in fits),
         'max_change':max(r['final_change'] for r in fits),'full_change':fits[-1]['final_change'],
         'oof_auc':passed['AUCroc'],'oof_tss':passed['TSS'],'fits':fits,
         'program_sha':sha(cli),'input_hashes':before}
    (d/'proof.json').write_text(json.dumps(rec,indent=2))
    print(name,label,f'{elapsed:.3f}s',f'{cpu:.3f}cpu',n,'/6',[r['iterations']for r in fits],rec['max_change'],rec['oof_auc'],flush=True)
    return rec
if __name__=='__main__':
    for species in sys.argv[1:]:
        for limit,use_restart in [(600,False),(600,True),(5000,True),(5000,False),(20000,True)]:
            run(species,limit,use_restart)
