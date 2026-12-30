from fixture import *
from collections import Counter
doc=json.loads((ROOT/'numeric.json').read_text())
assert hashlib.sha256(CLI.read_bytes()).hexdigest()==doc['sha256']
def rows(path):
    with path.open()as f:return list(csv.DictReader(f))
data=rows(ROOT/'r-support.csv')
stats=rows(ROOT/'r-choice.csv')
assert len(stats)==104 and len(data)==16
result={'cli':doc['cli'],'sha256':doc['sha256'],'runtime':'Python 3.10.12 + R 4.1.2 + preinstalled jsonlite, no CAST/ENMeval libraries',
    'scope':'synthetic, no ecological validation. 7 selection runs include repeated probes, not 7 biological replicates.',
    'counts':doc['counts'],'worst_errors':doc['max_abs_error'],'sensitivity':doc['sensitivity'],
    'r_aoa':{
        'test_runs':8,'training_neighbor_rows':sum(int(r['n_training'])for r in data if r['scenario']=='current'),
        'queried_points':sum(int(r['n_prediction'])for r in data),
        'max_abs_error':{key:max(float(r[key])for r in data) for key in data[0]if key.endswith('_error')},
        'differences':{key:sum(int(r[key])for r in data) for key in data[0]if key.endswith('_mismatch')},
        'strict_lpd_diff_nonzero_radius':sum(int(r['strict_lpd_mismatch'])for r in data if r['case']!='boundary'),
        'boundaries':'Closed sphere counted exact duplicates at radius zero. Strict CAST definition excluded them.'},
    'r_choice':{key:max(float(r[key])for r in stats if r[key]!='NA') for key in stats[0] if key.endswith(('_error','_mismatch'))},
    'method':'ENMeval-style formula using equal-weight explicit training background rows. Counting nonzero native MAXNET terms only; excludes intercept. No Java equivalence claim.',
    'winner_examples':[(r['holdout'],r['parameters'])for r in doc['runs']['main']],
    'near_singular':[(name,z['holdout'],r['id'],r['den'],r.get('aicc'))for name in ['denom0','denom1']for z in doc['runs'][name]for r in z['candidate_rows']if r['den']<=1]
}
assert result['counts']['correct_rank_and_formal_winner']==26
assert result['r_aoa']['differences']['lpd_mismatch']==0 and result['r_aoa']['differences']['support_mismatch']==0
assert all(v<1e-9 for v in result['worst_errors'].values())
assert all(v<1e-9 for v in result['r_choice'].values())
assert all(v<1e-9 for v in result['r_aoa']['max_abs_error'].values())
(ROOT/'verified.json').write_text(json.dumps(result,indent=2)+'\n')
print(result['r_aoa'],result['winner_examples'],result['near_singular'])
print('PASS')
