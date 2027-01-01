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
  source=(src/name).resolve(); assert source.parent==src
  contents=source.read_bytes()
  data=call('upload?'+urlencode(dict(batch=batch,name=name)),contents,'PUT')
  assert data['size']==len(contents)
  files[name]=data['path']
 return files[name]
def save(path,data):path.write_text(json.dumps(data,indent=2,ensure_ascii=False))
results={}
def run_case(case):
 cfg=json.load((src/(case+'.json')).open())
 for k in ['observations','evaluation']:
  if k in cfg:cfg[k]=upload(cfg[k])
 if 'layers'in cfg:cfg['layers']=[upload(n)for n in cfg['layers']]
 if case=='random':cfg['enmeval'].update(mess=True)
 cfg['workers']=4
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
 assert body['execution']['requested']==4
 if case.startswith('java'):assert body['execution']['worker_limit']==1
 raw=call(key+'/archive',raw=True)
 with zipfile.ZipFile(io.BytesIO(raw))as z:
  assert z.testzip()is None
  manifest=z.read('artifacts.json');audit=json.loads(z.read('audit.json'))
  assert hashlib.sha256(manifest).hexdigest()==audit['artifacts_sha256']
  for name,digest in json.loads(manifest).items():
   data=z.read(name)
   assert hashlib.sha256(data).hexdigest()==digest
   if name in ['project.json']:continue
   path=(dest/case/name).resolve()
   assert (dest/case)in path.parents and not path.exists()
   path.parent.mkdir(parents=True,exist_ok=True)
   path.write_bytes(data)
   if name.endswith('.lambdas'):
    parsed=call('enmeval/lambdas',dict(text=data.decode('utf8')))
    assert parsed==json.loads(z.read(name[:-8]+'.features.json'))
 return dict(status='ok',candidates=models['total'],folds=body['folds'],archive_files=len(json.loads(manifest)),manifest_sha256=hashlib.sha256(manifest).hexdigest(),execution=body['execution'])
for case in json.load((src/'reference.json').open()):
 try: results[case]=run_case(case)
 except Exception as err:
  results[case]=dict(status='failed',reason=str(err).replace(token,'<secret>')[:180])
 print(case,results[case]['status'],results[case].get('reason',''),flush=True)
 save(dest/'runs.json',results)
assert len(results)==15 and all(v['status']=='ok' for v in results.values())
