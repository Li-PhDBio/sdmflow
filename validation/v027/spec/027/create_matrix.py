from pathlib import Path
import csv,gzip,hashlib,json,math
base=Path('/work/spec'); root=base/'027'
ref=base/'next/public6_r2'
out=root/'matrix'
out.mkdir(exist_ok=True)
def read(f):
 with f.open(encoding='utf-8-sig')as h:return list(csv.DictReader(h))
xx=read(ref/'input-matrix.csv')
assert len(xx)==2488
cols=['bio3','bio4','bio7','bio11','bio12']
manifest={}
for f in sorted(ref.glob('*/observations.csv')):
 sp=f.parent.name
 obs=read(f)
 assert len(obs)==2488
 with (out/(sp+'.csv')).open('w')as h:
  c=csv.writer(h);c.writerow(['source_row','pixel_id','fold','observed',*cols])
  for i,(o,x) in enumerate(zip(obs,xx)):
   assert sp==o['species'] and int(o['fold']) in range(1,6) and int(o['presence']) in [0,1]
   c.writerow([i+2,int(x['id'])-1,o['fold'],o['presence'],*[x[k] for k in cols]])
 manifest[sp]={'observations':hashlib.sha256(f.read_bytes()).hexdigest(),'matrix':hashlib.sha256((out/(sp+'.csv')).read_bytes()).hexdigest(),'n':len(obs),'positive':sum(int(o['presence']) for o in obs)}
data={s:read(out/(s+'.csv'))for s in manifest}
seen=set()
with gzip.open(base/'all14/replays/final026/all_oof.csv.gz','rt')as h:
 for r in csv.DictReader(h):
  k=(r['species'],int(r['seed']),int(r['source_row']));assert k not in seen
  seen.add(k);o=data[k[0]][k[2]-2]
  assert int(o['pixel_id'])==int(r['pixel_id']) and float(o['observed'])==float(r['response']) and r['fold']==o['fold']
assert len(seen)==6*2488*3
(out/'manifest.json').write_text(json.dumps(manifest,indent=2))
print(len(manifest),len(seen))
