"""Reproduce the previously frozen R 4.6.2 / biomod2 4.3-4-9 GLM/SRE benchmark via HTTP."""
from pathlib import Path
import csv,json,os,math,sys,io
import numpy as np
from rasterio.io import MemoryFile
import driver
driver.PORT=int(os.environ['QA_PORT']);driver.BASE='http://127.0.0.1:'+str(driver.PORT)
driver.TOKEN=Path('/work/qa-'+os.environ['QA_TAG']+'.token')
opts,a=driver.new_case("biomod")
data=Path('/work/public-reference/biomod2')
env=['bio3','bio4','bio7','bio11','bio12']
def upload(folder,name):
 f=data/folder/name
 fs=a.request('PUT','/api/upload',f.read_bytes(),batch=opts.id+'-'+(folder or 'table'),name=name)
 assert fs['size']==f.stat().st_size
 return fs['path']
def fit():
 p=dict(observations=upload("","observations.csv"),cv="user",weights="uniform",models=['GLM','SRE'],
     response='binary',ridge=0,sre_quantile=.025,cutoff=.50,
     layers=[upload('current',v+'.tif') for v in env],scenarios={'future':[upload('future',v+'.tif')for v in env]})
 r=a.submit("train",p,label='GuloGulo')
 id=r["id"]
 ref=driver.read_csv((data/'reference_continuous.csv').read_bytes())
 rows=driver.read_csv(a.file(id,"samples.csv"))
 qual=driver.read_csv((data/'reference_predictions.csv').read_bytes())
 sre={(x["run"],int(x["points"])):float(x["pred"]) for x in qual if x['algo']=='SRE'}
 assert len(ref)==len(rows)==2488 and len(sre)==14928
 assert set(sre.values()) in ({0.,1000.},{0.,1.})
 scale=max(sre.values())
 diffs={"environment":0.,"oof_glm":0.,"full_glm":0.,"sre_mismatch":0}
 for i,(r,t) in enumerate(zip(rows,ref),1):
  assert (int(r['source_row']),int(r['pixel_id']),r['fold'],r['response'])==(i+1,int(t['id']),t['fold'],t['resp'])
  diffs['environment']=max(diffs['environment'],*(abs(float(r['var_'+v])-float(t[v]))for v in env))
  for run,scope in [('allRun','full'),('RUN'+r['fold'],'oof')]:
   delta=abs(float(t[f'GuloGulo_allData_{run}_GLM'])-float(r[f'{scope}_GLM']))
   diffs[scope+'_glm']=max(diffs[scope+'_glm'],delta)
   diffs['sre_mismatch']+=int(float(r[scope+'_SRE'])!=sre[(run,i)]/scale)
 assert diffs['environment']<1e-8 and max(diffs['oof_glm'],diffs['full_glm'])<1e-6 and not diffs['sre_mismatch']
 def raster(path):
  with MemoryFile(a.file(id,path)) as f, f.open() as src:return src.read(1,masked=True)
 x,y=raster('current/binary.tif'),raster('future/binary.tif')
 m=raster('future/change.tif')
 valid=~np.ma.getmaskarray(x)&~np.ma.getmaskarray(y)
 assert np.array_equal(valid,~np.ma.getmaskarray(m))
 counts=[int((m.compressed()==v).sum())for v in (-2,-1,0,1)]
 assert counts==[123,714,1488,18] and int(valid.sum())==2343
 q=json.loads(a.file(id,"future/range.json"))
 return dict(run=id,n=len(rows),diffs=diffs,counts=counts,common=q['common_cells'],centroid=q.get('centroid'))
a.test('public_reference',fit)
a.data['status']='failed' if a.data['issues'] else 'passed'
a.save()
print(str(a.data['steps'])[:590],a.data['issues'])
if a.data['issues']:sys.exit(1)