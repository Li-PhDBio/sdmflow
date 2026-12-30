"""Offline comparison only. Never contacts a service or changes the baseline."""
from pathlib import Path
from collections import defaultdict
import csv, gzip, json, re, argparse, hashlib, math

BASE=Path(__file__).resolve().parent
assert BASE==Path('/work/spec/all14')
KEYS=['species','seed','source_row','pixel_id','fold','response']
def data(path):return json.loads(path.read_text(encoding='utf8'))
def scores(folder):
    a=data(folder/'audit.json')
    for file in ['scores.csv','all_oof.csv.gz']:
        assert hashlib.sha256((folder/file).read_bytes()).hexdigest()==a['root_sha256'][file]
    with (folder/'scores.csv').open(encoding='utf8',newline='') as f:
        return {(r['species'],r['seed'],r['model']):r for r in csv.DictReader(f)}
def compare(other):
    first,second=map(scores,[BASE,other])
    assert set(first)==set(second) and len(first)==252
    m=data(BASE/'summary.json')['models']
    assert data(other/'summary.json')['models']==m
    records=defaultdict(list)
    with gzip.open(BASE/'all_oof.csv.gz','rt',encoding='utf8',newline='') as aa, gzip.open(other/'all_oof.csv.gz','rt',encoding='utf8',newline='') as bb:
        for x,y in zip(csv.DictReader(aa),csv.DictReader(bb),strict=True):
            if not all(x[k]==y[k] for k in KEYS):raise ValueError('Cannot align OOF identities')
            for model in m:
                records[x['species'],x['seed'],model].append(abs(float(x[model])-float(y[model])))
    assert set(records)==set(first)
    rows=[]
    for key,diffs in records.items():
        assert len(diffs)==2488 and all(math.isfinite(v) for v in diffs)
        x=first[key];y=second[key]
        rows.append(dict(species=key[0],seed=key[1],model=key[2],n=len(diffs),changed=sum(v!=0 for v in diffs),
                         max_abs_delta=max(diffs),mean_abs_delta=math.fsum(diffs)/len(diffs),
                         auc_delta=float(y['auc'])-float(x['auc']),brier_delta=float(y['brier'])-float(x['brier']),
                         warnings_before=int(x['warning_fits']),warnings_after=int(y['warning_fits'])))
    summary=dict(n_runs=len(rows),n_oof=sum(r['n']for r in rows),changed=sum(r['changed']for r in rows),
                 identical_runs=sum(r['changed']==0 for r in rows),
                 max_abs_delta=max(r['max_abs_delta']for r in rows),max_abs_auc_delta=max(abs(r['auc_delta'])for r in rows),
                 max_abs_brier_delta=max(abs(r['brier_delta'])for r in rows),
                 warning_count_changed=sum(r['warnings_before']!=r['warnings_after'] for r in rows))
    resultdir=other/'baseline_comparison';resultdir.mkdir()
    with (resultdir/'comparison.csv').open('x',encoding='utf8',newline='')as f:
        w=csv.DictWriter(f,fieldnames=list(rows[0]));w.writeheader();w.writerows(rows)
    (resultdir/'comparison.json').write_text(json.dumps(summary,indent=2)+'\n',encoding='utf8')
    print(summary)
if __name__=='__main__':
    parser=argparse.ArgumentParser(allow_abbrev=False)
    parser.add_argument('--tag',required=True)
    args=parser.parse_args()
    if not re.fullmatch(r'[A-Za-z0-9][A-Za-z0-9_-]{0,55}',args.tag):parser.error('Invalid tag')
    other=BASE/'replays'/args.tag
    if other.resolve()!=other:raise ValueError('Links are not supported')
    compare(other)
