"""Replay frozen public test jobs via the isolated authenticated HTTP service."""
from pathlib import Path as P
from urllib.request import Request,urlopen
from urllib.parse import urlencode
import re,csv,sys,zipfile,json,time,uuid,urllib.error,hashlib,io
root=P(__file__).parent.resolve()
tag,port,target=sys.argv[1:4]
assert re.fullmatch('029-[0-9a-z-]+',tag) and 8400<=int(port)<8500
dest=(root/target).resolve()
assert dest.parent==root and target.isalnum()
dest.mkdir()
sealed=P('/work/qa-'+tag+'.token')
token=sealed.read_text().strip()
assert token
def call(path,data=None,method=None,raw=False):
 headers={'Authorization':'Bearer '+token}
 if data is not None and not isinstance(data,bytes):
  headers.update({'Content-Type':'application/json'})
  data=json.dumps(data).encode()
 result=urlopen(Request('http://127.0.0.1:'+port+'/api/'+path,data,headers,method=method),timeout=60).read()
 assert token.encode() not in result
 return result if raw else json.loads(result)
src=root/'r2'
ver=call('bootstrap')
assert ver['version']=='0.29.0' and len(ver['models']['binary'])==14
files={};batch=uuid.uuid4().hex
def upload(name):
 if name not in files:
  source=(src/name).resolve(); assert source.parent in (src,root/'extraR')
  contents=source.read_bytes()
  data=call('upload?'+urlencode(dict(batch=batch,name=source.name)),contents,'PUT')
  assert data['size']==len(contents)
  files[name]=data['path']
 return files[name]
def save(path,data):path.write_text(json.dumps(data,indent=2,ensure_ascii=False))
results={}
def evaluate(case,cfg):
 cfg['workers']=2
 task=call('runs',dict(name='numerics '+case,kind='enmeval',project=cfg))
 key='runs/'+task['id']
 limit=time.monotonic()+360
 while True:
  assert time.monotonic()<limit,case
  task=call(key)
  if task['status']not in ['running','queued']:break
  time.sleep(.18)
 assert task['status']=='completed',(case,task['message'][:190])
 body=call(key+'/summary')['enmeval']
 models=call(key+'/models')
 assert models['total']==len(body['candidates']) and all(c['status']=='ok'for c in body['candidates']),(case,body['warnings'])
 assert body['execution']['requested']==2
 if case.startswith('java'):assert body['execution']['worker_limit']==1

 def readtable(name):
  data=call(key+'/file?'+urlencode({'path':name}),raw=True)
  (dest/f'{case}-{name}').write_bytes(data)
  return list(csv.DictReader(io.StringIO(data.decode("utf-8-sig"))))
 return body,readtable('groups.csv'),readtable('results.csv'),readtable('results_partitions.csv')
def extra(name):
 return list(csv.DictReader((root/'extraR'/name).open(encoding='utf-8-sig')))
def compare(ref,actual):
 assert len(ref)==len(actual)>0
 errors=[]
 for a,b in zip(ref,actual):
  for k in a:
   if k in ('fc','rm','tune.args') or a[k]=='NA':continue
   assert k in b and b[k] not in ('','NA'),k
   errors.append(abs(float(a[k])-float(b[k])))
 return dict(n=len(errors),max_abs=max(errors),diffs=sum(x>1e-8 for x in errors))
for size in [90,16,320]:
 opts=dict(algorithm='maxnet',partitions='randomkfold',fc=['L','LQ'],rm=[1],kfolds=4,predictions=False)
 cfg=dict(seed=42,observations=upload('../extraR/occs.csv'),layers=[upload('a.tif'),upload('b.tif')],response='presence',background=size,enmeval=opts)
 body,groups,rs,parts=evaluate('auto'+str(size),cfg)
 g=[int(row['fold'])for row in groups if row['role']=='occurrence']
 b=[int(row['cell'])for row in groups if row['role']=='background']
 assert b==[int(row['id']) for row in extra(f'bg{size}.csv')],(size,b[:16])
 assert g==[int(row['group'])for row in extra(f'group{size}.csv')],(size,g[:12])
 results[str(size)]=dict(folds=len(g),background=len(b),source=body['sampling'],metrics=compare(extra(f'results{size}.csv'),rs))
 print(size,results[str(size)],flush=True)
cfg=dict(seed=42,observations=upload('raw.csv'),evaluation=upload('../extraR/test.csv'),weights='uniform',table_columns=['a','b'],response='binary',
         enmeval=dict(algorithm='maxnet',partitions='user',fc=['L','LQ'],rm=[1],do_clamp=False))
body,groups,rs,parts=evaluate('grouped',cfg)
assert body['validation_source']=='independent_groups'and body['testing']==9
results['grouped']=dict(metrics=compare(extra('group_test.csv'),rs),parts=compare(extra('group_parts.csv'),parts))
print('user.val.grps',results['grouped'])
save(dest/'extra.json',results)
assert all(not r['metrics']['diffs'] for r in results.values())and not results['grouped']['parts']['diffs']
