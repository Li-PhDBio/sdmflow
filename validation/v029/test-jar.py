from pathlib import Path as P
import re,shutil,subprocess,sys,os,json,hashlib
tag=sys.argv[1]
src=P('/work/logs/029-'+tag+'.txt')
root=P('/work/spec/029/java-test')/tag
root.mkdir(parents=True,exist_ok=False)
shutil.copytree(P('/work/spec/029/Maxent'),root/'Maxent')
s=src.read_text()
def sha(p):return hashlib.sha256(p.read_bytes()).hexdigest()
counts=re.findall(r'test result: ok\. (\d+) passed; (\d+) failed; (\d+) ignored;',s)
base=[sum(int(t[j])for t in counts)for j in range(3)]
assert base[1:]==[0,2] and 'test result: FAILED'not in s,base
out={'base':base,'log_sha256':sha(src),'jar_sha256':sha(root/'Maxent/maxent.jar'),'tests':{}}
for name in ['enm_maxent','maxent_inner']:
 path=P(re.search('Running tests/'+name+r'.rs [(]([^)]+)[)]',s)[1])
 local=root/path.name
 shutil.copy2(path,local)
 log=root/(name+'.log')
 with log.open('w')as stream:
  result=subprocess.run([local,'--ignored'],cwd=root,stdout=stream,stderr=subprocess.STDOUT,timeout=450)
 r=log.read_text()
 print(name,result.returncode,r[-210:],flush=True)
 assert result.returncode==0 and '1 passed; 0 failed' in r,r[-320:]
 out['tests'][name]={'passed':1,'binary_sha256':sha(local),'log_sha256':sha(log)}
out['total_passed']=base[0]+len(out['tests'])
(root/'index.json').write_text(json.dumps(out,indent=2))
print(out['total_passed'])
