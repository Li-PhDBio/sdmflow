"""Integrated synthetic run. Rebuild stage identities independently from the published archive."""
from pathlib import Path
import csv,io,zipfile,time,json,sys,os,http.client,hashlib,math,re
from urllib.parse import urlencode
tag,port,folder=sys.argv[1:4]
assert re.fullmatch('028-[a-z0-9]+',tag) and 8410<=int(port)<=8420 and re.fullmatch('[a-z0-9]+',folder)
root=Path('/work/spec/028/integration')/folder;root.mkdir()
token=Path('/work/qa-'+tag+'.token').read_text().strip()
def api(method,path,data=None,raw=False,**args):
 c=http.client.HTTPConnection("127.0.0.1",int(port),timeout=65)
 h={"Authorization":"Bearer "+token,"Content-Type":"application/octet-stream" if isinstance(data,bytes)else "application/json"}
 if data is not None and not isinstance(data,bytes):data=json.dumps(data).encode()
 c.request(method,'/api/'+path+('?' + urlencode(args) if args else ''),data,h)
 r=c.getresponse();v=r.read();c.close()
 assert 200<=r.status<300,(path,r.status,v[:230])
 assert token.encode()not in v
 return v if raw else json.loads(v)
def get(p,**kw):return api('GET',p,**kw)
def post(p,d):return api('POST',p,d)
def save(f,d):
 text=json.dumps(d,ensure_ascii=False,indent=2,allow_nan=False)
 assert token not in text
 (root/f).write_text(text)
def submit(p,kind):
 r=post('runs',{'project':p,'kind':kind,'name':'blocks-'+folder})
 for _ in range(240):
  r=get('runs/'+r['id'])
  if r['status']=='completed':return 'runs/'+r['id']+'/'
  if r['status']!='running' and r['status']!='queued':raise AssertionError(r['message'])
  time.sleep(.18)
 raise TimeoutError(kind)
def csvrows(b):return list(csv.DictReader(io.StringIO(b.decode('utf-8-sig'))))
def checked(s):
 return hashlib.sha256(s).hexdigest()
boot=get('bootstrap')
assert boot['version']=='0.28.0'
src=['species,response,pa1,fold,lon,lat,a,b,z']
for i in range(270):
 j=i-(1 if i%15==1 else 0)
 lon=(j%20)*.4+(0.001 if j!=i else 0.)
 lat=12+(j//20)*.5
 a=(i*17)%47+1
 y=int((i%5==2 or i%5==3) or a>41)
 src.append(f'demo,{y},1,{i%3+1},{lon},{lat},{a},{a**3},{(i*7)%23}')
source=('\n'.join(src)+'\n').encode()
(root/'raw.csv').write_bytes(source)
up=api('PUT','upload',source,batch='int'+str(time.time_ns()),name='records.csv')['path']
p=dict(observations=up,models=['MAXNET','GLM'],response='presence',table_columns=['a','b','z'],weights='uniform',pseudo_absence='user',cv='user',folds=3,
 cv_buffer_km=.25,importance_reps=0,workers=1,seed=321,env_filter=[dict(variable='a',bins=40,range=[1,47])],env_keep='seeded',env_seed=71,
 screen=dict(method='spearman',max_correlation=.99999,max_vif=6,protect=['a']),tune=True,parameters={'maxnet_iterations':5000,'maxnet_restart':True},
 search=dict(MAXNET=dict(axes={'maxnet_features':['L','LQ'],'maxnet_penalty':[.5,2.]},budget=4,folds=2,selection=dict(order=['or10','auc','ncoef','aicc'],aicc_domain='training_background',retain_candidates=True)),
 GLM=dict(axes={'ridge':[.01,1.]},budget=2,folds=2)))
save('config.json',p)
result={};identities={};hashes={}
for mode in ['prepare','validate','train']:
 prefix=submit(p,mode)
 data=get(prefix+'archive',raw=True)
 with zipfile.ZipFile(io.BytesIO(data))as z:arch={n:z.read(n)for n in z.namelist()}
 sub=root/mode;sub.mkdir()
 if mode=='train':
  for name,b in arch.items():
   if name in ['samples.csv','cv_roles.csv','environment_bins.json','environment_bins.csv','calibration.csv','variable_selection.csv','cv_design.json','variable_selection.json']or(name.startswith('folds/selection/') and name.endswith('.csv')):
    f=(sub/name).resolve()
    assert sub in f.parents
    f.parent.mkdir(exist_ok=True,parents=True)
    f.write_bytes(b)
 ledger={}
 for name in ['environment_bins.json','environment_bins.csv','cv_roles.csv','calibration.csv']:
  files=[i for i in arch if i==name or i.endswith('/'+name)]
  if name=='calibration.csv' and mode=='validate':
   assert not files
   continue
  assert len(files)==1,(name,files)
  ledger[name]=checked(arch[files[0]])
 hashes[mode]=ledger
 idx=get(prefix+'stages');save(f'{mode}-index.json',idx)
 stages={};exported=set()
 for st in idx['stages']:
  key=st['id']
  with zipfile.ZipFile(io.BytesIO(get(prefix+'stages/'+key,raw=True)))as z:
   manifest=json.loads(z.read('stage-manifest.json'))
   assert manifest['run']==prefix.split('/')[1] and manifest['stage']==key
   assert len(manifest['files'])==st['files']==len(z.namelist())-1
   for row in manifest['files']:
    name=row['path']
    assert name not in exported and name in arch
    assert row['sha256']==checked(z.read(name))==checked(arch[name])
    exported.add(name)
   assert sum(m['bytes'] for m in manifest['files'])==st['bytes']
   stages[key]=st['files']
 assert set(json.loads(arch['artifacts.json']))==exported
 result[mode]=dict(stages=stages,files=len(exported))
 if mode=='prepare':continue
 cat=get(prefix+'candidates')
 save(f'{mode}-catalog.json',cat)
 assert cat['count']==(18 if mode=='validate' else 24),cat['count']
 folds=cat['folds']
 for g in folds:
  w=[v for v in g['rows'] if v['selected']]
  assert len(w)==1 and w[0]['id']==g['winner'] and w[0]['rank']==1 and w[0]['eligible']
  if g['algorithm']=='MAXNET':
   table=csvrows(arch[g['path']]);assert len(table)==4
   for v,l in zip(g['rows'],table):
    assert v['parameters']==json.loads(l['value'])
    for k in ['or10','or_mtp','auc','aicc','delta_aicc','aic_weight','ncoef']:
     if l[k]:assert abs(float(l[k])-v[k])<1e-10
 assert all(g['holdout']!=0 for g in folds) if mode=='validate' else sum(g['holdout']==0 for g in folds)==2
 result[mode]['candidate_rows']=cat['count']
 result[mode]['partitions']=len(folds)
 identities[mode]={g['id']:g['rows']for g in folds if g['holdout']!=0}
 print(mode,result[mode],flush=True)
assert identities['train']==identities['validate']
for k in ['environment_bins.json','environment_bins.csv']:
 assert len({m[k] for m in hashes.values()})==1,(k,hashes)
assert hashes['prepare']['calibration.csv']==hashes['train']['calibration.csv']
save('evidence.json',dict(version=boot['version'],modes=result,digests=hashes,outer_choices_equal=True))
print('passed',result)
