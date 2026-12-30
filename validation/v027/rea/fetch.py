"""Fetch version-specific public CRAN packages to the development container. Inspect without running package code."""
from pathlib import Path
import concurrent.futures as cf, hashlib,tarfile,json,os,subprocess,re,shutil,sys
root=Path('/work/v027')
out=root/'refs'
out.mkdir(parents=True,exist_ok=True)
packs=dict(xgboost='1.7.8.1',dismo='1.3-5',maxnet='0.1.4',glmnet='4.1-3',rpart='4.1.16',randomForest='4.7-1.2',gbm='2.1.8',mda='0.5-2',earth='5.3.1',nnet='7.3-17',mgcv='1.8-39',gam='1.20',cito='1.2.1',torch='0.17.0')
def sha(f):
 return hashlib.sha256(f.read_bytes()).hexdigest()
def unpack(args):
 name,v=args
 a=f'{name}_{v}.tar.gz'
 file=out/a
 if name=='maxnet'and not file.exists():shutil.copy2('/work/v026/reference/'+a,file)
 md='local fixed copy'
 url=None
 if (out/(name+'.json')).exists() and file.exists():
  old=json.loads((out/(name+'.json')).read_text())
  if old.get('version')==v and sha(file)==old['sha256']:return old
 for base in ['https://mirrors.tuna.tsinghua.edu.cn/CRAN/src/contrib/','https://cran.r-project.org/src/contrib/','https://mirrors.ustc.edu.cn/CRAN/src/contrib/']:
  for path in [f'Archive/{name}/{a}',a]:
   url=base+path
   if not file.exists():
    ret=subprocess.run(['curl','--retry','1','--retry-delay','1','-fsSL','--max-time','55','--connect-timeout','9',url,'-o',str(file)+'.part'],capture_output=True)
    if ret.returncode!=0 or not tarfile.is_tarfile(str(file)+'.part'):continue
    os.replace(str(file)+'.part',file)
   with tarfile.open(file)as tar:
    des=tar.extractfile(name+'/DESCRIPTION').read().decode(errors='replace')
    assert re.search('^Version: '+re.escape(v)+r'\s*$',des,re.M),name
    count=0
    for m in tar.getmembers():
     if not m.isfile():continue
     parts=Path(m.name).parts
     if len(parts)<2 or parts[0]!=name or parts[1] not in ['R','DESCRIPTION','NAMESPACE','src','COPYING','LICENSE']:continue
     t=(root/'upstream'/m.name).resolve()
     assert t.is_relative_to(root/'upstream'/name)
     t.parent.mkdir(parents=True,exist_ok=True)
     t.write_bytes(tar.extractfile(m).read());count+=1
    data=dict(package=name,version=v,sha256=sha(file),count=count,source=url if name!='maxnet' else 'https://cran.r-project.org/src/contrib/'+a,size=file.stat().st_size)
    (out/(name+'.json')).write_text(json.dumps(data,indent=2))
    print(name,v,count,file.stat().st_size,flush=True)
    return data
 print('FAILED',name,v,flush=True)
 return {}
if __name__=='__main__':
 if len(sys.argv)>1:packs=dict(w.split('=')for w in sys.argv[1:])
 with cf.ThreadPoolExecutor(6)as pool:
  for i in pool.map(unpack,packs.items()):pass
