from pathlib import Path as P
import sys,csv,json
b=P(sys.argv[1])
def read(path):
 return list(csv.DictReader(path.open()))
expected=read(P('r2/random-mess.csv'))
observed=read(b/'random/env_similarity.csv')
assert len(expected)==len(observed)>0
errors=[]
for i,(a,z)in enumerate(zip(expected,observed)):
 assert a['partition']==z['partition']
 errors.append(abs(float(a['mess'])-float(z['mess'])))
report=dict(n=len(errors),max_abs=max(errors),outside_tolerance=sum(x>1e-9 for x in errors))
print(report)
(b/'mess-compare.json').write_text(json.dumps(report,indent=2))
assert max(errors)<=1e-9
