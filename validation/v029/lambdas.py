from pathlib import Path as P
from urllib.request import Request,urlopen
import json,time,csv,sys,urllib.parse,io,math,uuid
path,tag,port,key=sys.argv[1:5]
assert tag.startswith('029-') and 8400<=int(port)<8500
out=P(path)/key
out.mkdir()
token=P('/work/qa-'+tag+'.token').read_text().strip()
def call(url,data=None,method=None,raw=False):
 h={'Authorization':'Bearer '+token}
 if data is not None and not isinstance(data,bytes):
  h['Content-Type']='application/json'
  data=json.dumps(data).encode()
 req=Request('http://127.0.0.1:'+port+'/api/'+url,data,method=method,headers=h)
 b=urlopen(req,timeout=30).read()
 assert token.encode()not in b
 return b if raw else json.loads(b)
n=0;deltas=[];diff=[]
for p in sorted(P('partition/verification_optimized/rjar1').glob('*.lambdas')):
 y=json.load((P(path)/(p.name+'.json')).open())
 got=call("enmeval/lambdas",dict(text=p.read_text()))
 assert len(got['lambdas'])==len(y['lambdas'])
 for k,v in y.items():
  if k=='lambdas':continue
  deltas.append(abs(v-got[k])/max(1,abs(v)))
 for tri,(a,b) in enumerate(zip(y['lambdas'],got['lambdas'])):
  assert set(a)==set(b)
  n+=1
  for k in a:
   if type(a[k])==str:
    if a[k]!=b[k]:diff.append([p.name,tri,k,a[k],b[k]])
   else:deltas.append(abs(a[k]-b[k])/max(1,abs(a[k])))
 assert n>0
print("Lambda rows",n,"numbers",len(deltas),"numeric delta",max(deltas),"naming differences",len(diff),diff[:2])
upload=call('upload?batch='+uuid.uuid4().hex+'&name=raw.csv',P('pipeline/r2/raw.csv').read_bytes(),'PUT')
def job(cfg,files):
 body=dict(name='biomod2 standalone comparison',kind='biomod',project=dict(observations=upload['path'],seed=42,biomod=cfg,table_columns=['a','b']))
 sub=call('runs',body);path='runs/'+sub['id']
 for i in range(100):
  state=call(path)
  if state['status']=='completed':break
  if state['status']=='failed':raise ValueError(state['message'][:160])
  time.sleep(.1)
 assert state['status']=='completed'
 for filename in files:
  table=call(path+'/file?path='+urllib.parse.quote(filename),raw=True)
  doc=out/filename.replace('/','-');doc.write_bytes(table)
def read(p):return list(csv.DictReader(p.open(encoding='utf-8-sig')))
job(dict(tool='sre',observed='presence'),['sre_limits.csv','current/predictions.csv'])
job(dict(tool='sample',observed='presence',ratio=.7),['calibration.csv'])
ref=P(path)
sre=read(out/'current-predictions.csv');pred=read(ref/'sre-pred.csv')
cal=read(out/'calibration.csv');ro=read(ref/'sample.csv')
assert len(cal)==len(pred)==len(ro)==len(sre)==320
assert all((a['calibration'].lower(),a['validation'].lower())==(b['calibration'].lower(),b['validation'].lower()) for a,b in zip(ro,cal))
assert all(float(row['SRE'])==float(v['score']) for row,v in zip(sre,pred))
l1=read(out/'sre_limits.csv');l2=read(ref/'sre-range.csv')
err=[abs(float(a[k])-float(b[k]))for a,b in zip(l1,l2) for k in ['lower','upper']]
assert len(err)==4 and max(err)<1e-12
report=dict(files=12,lambda_features=n,numeric=len(deltas),max_scaled=max(deltas),names=diff,rows=len(sre),sre_max=max(err),sample_role_mismatch=0)
(out/'results.json').write_text(json.dumps(report,indent=2))
print(str(report)[:490])
assert not diff and max(deltas)<1e-12
