"""Rebuild summaries from immutable HTTP readbacks without refitting or accessing production."""
from pathlib import Path
import os, json, sys, csv, gzip,hashlib,re
from collections import Counter
d=Path(__file__).resolve().parent
os.chdir(d)
sys.dont_write_bytecode=True
import client
tag=sys.argv[1]
assert re.fullmatch(r'[a-z0-9]+',tag)
root=(d/'replays'/tag).resolve()
assert root.parent==d/'replays'
port=int(json.loads((root/'defaults.json').read_text())['endpoint'].split(':')[-1])
tok=Path('/work/qa-027-'+tag+'.token')
client.key=lambda:tok.read_text().strip()
client.PORT=port
client.ROOT=root
os.chdir(root)
import verify,aggregate,check_final
cases=sorted(root.glob('*/verified.json'))
assert len(cases)==18
expected=len(client.MODELS)
assert expected==(11 if client.PROFILE=='r' else 14)
warning_files=[];diagnostics=[]
for f in cases:
 sub=f.parent
 state=json.loads((sub/'state.json').read_text())
 assert state['models']==client.MODELS
 p=verify.met(sub,'project.json')
 assert p['parameters']['maxnet_iterations']==5000 and p['parameters']['maxnet_restart'] is True
 checked=verify.inspect(sub,True)
 if 'convergence_warnings.csv'in verify.met(sub,'artifacts.json'):warning_files.append(sub.name)
 m=verify.met(sub,'metrics.json')
 for row in [m['MAXNET']]+m['MAXNET']['folds']:
  diag=row['convergence']
  if client.PROFILE=='r':
   assert diag['solver']=='glmnet' and diag['path_levels']==200 and diag['adaptive_restart']==False
  else:assert diag['adaptive_restart']==True and diag['limit']==5000
  diagnostics.append(dict(model='MAXNET',species=state['name'],seed=state['seed'],fold=row.get('fold',0),**diag))
 if client.PROFILE=='r':
  for row in [m['ANN']]+m['ANN']['folds']:
   diagnostics.append(dict(model='ANN',species=state['name'],seed=state['seed'],fold=row.get('fold',0),**row['nnet']))
  dnn=m['DNN']['dnn_training']
  assert dnn['sample_sd'] and dnn['epochs']==80 and dnn['batch_size']==32
aggregate.write_csv('optimizer_status.csv',diagnostics)
summary=aggregate.summarize()
assert summary['verified']==expected*18 and len(summary['missing'])==0
assert summary['archive_verified']==expected*18*2488
assert summary['fits']==expected*18*6 and summary['folds']==expected*18*5
assert (len(warning_files)>0)==(len(summary['warnings'])>0)
check_final.audit()
report=json.loads((root/'audit.json').read_text())
assert report['n_predictions']==expected*18*2488 and report['archived_fold_files']==expected*90
print('verified',tag,expected,summary['verified'],summary['archive_verified'],summary['warnings'])
print('convergence',Counter((x["model"],x["converged"])for x in diagnostics))
