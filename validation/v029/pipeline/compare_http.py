"""Independent comparison of complete ENMevaluate and ENMnulls jobs."""
from pathlib import Path as P
import sys,math,csv,json,hashlib,collections
import rasterio
r=P(sys.argv[1]); t=P(sys.argv[2]);out=P(sys.argv[3]);out.mkdir(exist_ok=True)
read=lambda p:list(csv.DictReader(p.open(encoding='utf-8-sig')))
report,allrows,skipped={},{},[]
for case,info in json.load((r/'reference.json').open()).items():
 cfg=json.load((r/(case+'.json')).open())
 dest=t/case
 if info['status']!='ok' or not (dest/'enmeval.json').exists():
  report[case]=dict(status='failed',reference=info,output=dest.exists());continue
 def ref(s):return read(r/(case+'-'+s+'.csv'))
 details=[]
 def add(group,name,i,x,y,tol=1e-9):
  missing=['','NA','NaN','Inf','-Inf',None]
  if x in missing:
   skipped.append([case,group,name,i,x,y]);return
  dx=abs(float(x)-float(y)) if y not in missing else math.inf
  details.append([case,group,name,i,x,y,dx,tol,dx<=tol])
 g=ref('groups')
 gg=[row for row in read(dest/'groups.csv')if row['role']!='testing']
 assert len(g)==len(gg),(case,len(g),len(gg))
 for i,(a,b) in enumerate(zip(g,gg)):add('groups','group',i+1,a['group'],b['fold'],0)
 rc=ref('results');rt=read(dest/'results.csv')
 assert len(rc)==len(rt)==info['n']
 for i,(a,b) in enumerate(zip(rc,rt)):
  if 'fc'in a:assert a['fc']==b['fc'] and float(a['rm'])==float(b['rm']),(case,a['fc'],b['fc'])
  for k,x in a.items():
   if k in ('tune.args','tails','fc','rm'):continue
   target=k if k in b else k+'.avg'
   assert target in b,(case,target)
   tol=2e-5 if case.startswith('java') and k in ('AICc','delta.AICc','w.AIC') else 1e-9
   add('summary',k,i+1,x,b[target],tol)
 p=ref('parts'); pt=read(dest/'results_partitions.csv')
 assert len(p)==len(pt)==info['cv'],(case,len(p),len(pt))
 for i,(a,b) in enumerate(zip(p,pt)):
  assert int(a['fold'])==int(b['fold'])
  for k,x in a.items():
   if k not in ('tune.args','fold'):add('partitions',k,i+1,x,b[k])
 if (r/(case+'-pred.csv')).is_file():
  rows=ref('pred')
  for j,col in enumerate(rows[0]):
   with rasterio.open(dest/f'current/ENM{j+1:03d}.tif') as src:
    v=src.read(1).ravel()
    assert len(v)==len(rows)
    for i,x in enumerate(v):add('projection',col,i+1,rows[i][col],float(x),1e-6)
 if (r/(case+'-null-null.results.csv')).exists():
  nu=ref('null-null.results');nt=read(dest/'null_iterations.csv')
  assert len(nu)==len(nt)
  for i,(a,b) in enumerate(zip(nu,nt)):
   for k in a:
    if k in b:add('null-iteration',k,i+1,a[k],b[k])
  foldref=ref('null-null.results.partitions')
  parsed=read(dest/'null_partitions.csv')
  assert len(foldref)==len(parsed)
  for i,(a,b) in enumerate(zip(foldref,parsed)):
   assert a['iter']==b['iter'] and int(a['fold'])==int(b['fold'])
   for key in ('auc.val','auc.diff','cbi.val','or.mtp','or.10p'):
    add('null-partition',key,i+1,a[key],b[key])
  tests=json.load((dest/'nulls.json').open())['metrics']
  for a in ref('null-null.emp.results'):
   key=a['statistic'].replace('.','_')
   if key in ('null_mean','null_sd','zscore','pvalue'):
    for k in a:
     if k!='statistic':add('null-test',k+'.'+key,1,a[k],tests.get(k,{}).get(key))
 bad=[d for d in details if not d[-1]]
 per={}
 for group in sorted(set(row[1] for row in details)):
  q=[x for x in details if x[1]==group]
  per[group]=dict(total=len(q),different=sum(not x[-1] for x in q),max_abs=max(x[6] for x in q))
 report[case]=dict(status='different' if bad else 'ok',checks=len(details),diffs=len(bad),max_abs=max(x[6] for x in details),groups=per)
 allrows[case]=details
 print(case,len(details),len(bad),max(x[6] for x in details),collections.Counter(x[2] for x in bad).most_common(5))
hdr='case category field index R Rust absolute_error tolerance pass'.split()
flat=[x for a in allrows.values() for x in a]
for name,rows in [('all',flat),('differences',[x for x in flat if not x[-1]]),('not_available',skipped)]:
 with (out/(name+'.csv')).open('w') as f:
  w=csv.writer(f);w.writerow(hdr[:6] if name=='not_available' else hdr);w.writerows(rows)
(out/'comparison.json').write_text(json.dumps(report,indent=2,allow_nan=False))
print('TOTAL',len(flat),'different',sum(not row[-1] for row in flat),'missing R',len(skipped))
