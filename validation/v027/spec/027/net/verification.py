"""Assemble a text-only, hash-indexed QA evidence directory."""
from native import *
from score import ref
import gzip
from datetime import datetime,timezone
dest=home/'verification'
assert dest.resolve()==dest
dest.mkdir(exist_ok=True)
def save(relative,blob):
    file=dest/relative
    assert dest in file.resolve().parents
    assert file.suffix in ('.csv','.json','.R','.py','.log') or file.name=='Makevars'
    assert b'\x00' not in blob
    _=blob.decode('utf8')
    file.parent.mkdir(parents=True,exist_ok=True)
    temp=file.with_name(file.name+'.partial')
    temp.write_bytes(blob)
    temp.rename(file)
def include(file,relative=None):
    source=home/file
    assert source.resolve().is_relative_to(home)
    if source.is_file():save(relative or file,source.read_bytes())
def collect_original():
    with gzip.open(ref,'rt')as stream:
        original=[{k:r[k]for k in ('species','seed','source_row','fold','response','ANN','DNN')}for r in csv.DictReader(stream)]
    assert len(original)==18*2488
    write('verification/original026_networks.csv',original)
    baseline=[]
    for r in read(ref.parent/'scores.csv'):
        if r['model']not in ('DNN','ANN'):continue
        baseline.append({k:r[k]for k in ['species','seed','model','n','n_positive','n_negative','auc','warning_fits','warning_states','oof_sha256_f64le']})
    assert len(baseline)==36
    write('verification/original026_status.csv',baseline)
    snapshots=[]
    for p in sorted((home/'native'/'cli-ann1'/'ann').glob('*/*/fits.json')):
        for fit in json.loads(p.read_text()):
            snapshots.append(dict(species=p.parent.parent.name,seed=int(p.parent.name),**fit))
    assert len(snapshots)==108
    write('verification/ann_nnet_fits.csv',snapshots)
    tests=[]
    for p in sorted((home/'checks'/'implicit').glob('*/out')):
        for k in range(6):
            model=json.loads((p/(f'folds/RUN{k}/ANN' if k else '')/'models.json').read_text())['fits'][0]
            tests.append(dict(species='GuloGulo',seed=int(p.parent.name),fold=k,**model['nnet']))
    assert len(tests)==18 and all(not t['converged'] for t in tests)
    write('verification/ann_implicit_limits.csv',tests)
def collect():
    status=json.loads(Path("summary.json").read_text())
    for p in sorted(home.iterdir()):
        if not p.is_file():continue
        if p.suffix in ['.R','.py'] or p.name=='Makevars':include(p,Path('scripts')/p.name)
        elif p.suffix in ['.csv','.json']:include(p,p.name)
    for pattern in ['*.csv','*.json']:
        for p in sorted(Path('checks').glob(pattern)):include(p)
        for p in sorted(Path('checks').glob('*_*_*/'+pattern)):include(p)
    for p in sorted(Path('logs').glob('*.log')):
        include(p)
    for p in sorted(Path('outputs/DNN').glob('*/GuloGulo/42-1.csv')):
        include(p,Path("single_fold")/(p.parents[1].name+".csv"))
    for p in sorted(Path('native/cli-ann1').glob('*/GuloGulo/42/case.json')):
        include(p,Path('cases')/(p.parents[2].name+'.json'))
    for mode in ['implicit','explicit','first_step']:
        include(Path('checks')/mode/'42/case.json',Path('cases')/(mode+'.json'))
    collect_original()
    described={'purpose':'Reproducible single-model ANN and DNN comparisons, no model archives or executables bundled.',
       'data':'Six public data sets, 2488 rows per species. source_row uses the original observations.csv line number including the header. Five held-out folds per seed. Fixed weights=uniform.',
       'authority':'Original predictions from final026/all_oof.csv.gz. Direct R nnet and cito fit calls use original public matrix_raw predictors. No end-to-end biomod2 refit claimed.',
       'files':{'summary.json':'Design, parameter differences, backend, failures, coverage and aggregate statistics.',
                'r_oof.csv':'Long table. Only five-fold complete combinations. profile=matched for the principal direct R comparator.',
                'original026_networks.csv':'Original 0.26 paired ANN/DNN predictions. original026_status.csv retains the corresponding warning counts.',
                'ann_implicit_limits.csv':'Diagnostic-only GuloGulo run with nnet and omitted decay and epochs; optimizer limit statuses. Not the paired recipe.',
                'ann_nnet_fits.csv':'Paired Rust results including full fits, fold=0 indicates full data.',
                'single_fold':'Optional GuloGulo seed 42 fold 1 controls. Never included in three-seed screening.',
                'checks':'Seed, default-parameter and optional synthetic verification. Synthetic examples never enter benchmark metrics.',
                'logs':'Raw QA logs, including first torch loader incompatibility. runtime.log documents successful final C++ library loading.',
                'scripts':'Scripts use paths of the QA container. seed_reference.R and oracle.R are the R oracles. A private compatible R wrapper is required.',
                'sources.json':'Actual source and runtime download paths and SHA-256. Not all downloaded packages were installed. See summary.json.',
                'versions.json':'R package versions that passed the runtime smoke test.'}}
    save('index.json',json.dumps(described,indent=2).encode())
    entries=[]
    for p in sorted(dest.rglob('*')):
        if not p.is_file()or p.name=='manifest.json':continue
        assert not p.is_symlink() and p.suffix not in ('.so','.dll','.exe','.gz','.zip','.rds')
        entries.append(dict(file=str(p.relative_to(dest)),size=p.stat().st_size,sha256=sha(p)))
    body={'status':status['status'],'generated_utc':datetime.now(timezone.utc).isoformat(),'entries':entries}
    save('manifest.json',json.dumps(body,indent=2).encode())
    assert all(sha(dest/r['file'])==r['sha256'] for r in entries)
    print('verified',body['status'],len(entries),sum(r['size']for r in entries),'bytes')
if __name__=='__main__':collect()
