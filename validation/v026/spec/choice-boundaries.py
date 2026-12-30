# Stage a read-only copy of the public fixture generators. Keep the original oracle untouched.
from pathlib import Path
import json,subprocess,os,sys,csv
base=Path('/work/spec/choice026')
tag=sys.argv[1]
assert tag.isalnum() and os.getuid()==1002 and tag.startswith('026')
exe=Path('/work/spec/next/test-cli-'+tag).resolve(strict=True)
totals={}
for rule in ['inclusive','strict']:
 dest=Path('/work/spec/choices-'+tag+'-'+rule)
 dest.mkdir()
 for name in ['fixture.py','boundary.py','oracle.py','oracle.R','summary.py']:
  s=(base/name).read_text().replace('/work/spec/next/test-cli-026a',str(exe)).replace(str(base),str(dest))
  if rule=='strict':
   if name in ['fixture.py','boundary.py']:
    assert "'density':True" in s
    s=s.replace("'density':True","'density':True,'lpd_boundary':'strict'")
   if name=='oracle.R':
    s=s.replace('inf$lpd_boundary=="inclusive"','inf$lpd_boundary=="strict"')
    s=s.replace('sum(meta$lpd_mismatch)==0','sum(meta$strict_lpd_mismatch)==0')
  (dest/name).write_text(s)
 for name in ['fixture.py','boundary.py','oracle.py','oracle.R']+(['summary.py'] if rule=='inclusive' else []):
  cmd=['Rscript','--vanilla'] if name.endswith('.R') else [sys.executable,'-B']
  with (dest/(name+'.log')).open('x')as f:subprocess.run([*cmd,name],cwd=dest,stdout=f,stderr=subprocess.STDOUT,check=True,timeout=210)
 rows=list(csv.DictReader((dest/'r-support.csv').open()))
 assert len(rows)==16
 sums={k:sum(int(r[k])for r in rows)for k in ['n_prediction','lpd_mismatch','strict_lpd_mismatch','support_mismatch']}
 assert sums['n_prediction']==938 and sums['support_mismatch']==0 and sums['strict_lpd_mismatch' if rule=='strict' else 'lpd_mismatch']==0
 assert sums['strict_lpd_mismatch' if rule=='inclusive' else 'lpd_mismatch']==82
 totals[rule]=sums
 print(rule,sums,flush=True)
(Path('/work/spec')/('choices-'+tag+'.json')).write_text(json.dumps(totals,indent=2))
