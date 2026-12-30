import os, subprocess,sys,time
from pathlib import Path
from concurrent.futures import ThreadPoolExecutor
home=Path("/work/spec/027/net")
assert Path.cwd()==home
algorithm,profile,num,*species=sys.argv[1:]
species=species or sorted(f.stem for f in Path('/work/spec/027/matrix_raw').glob('*.csv'))
def one(name):
 file=home/"logs"/(algorithm+'_'+profile+'_'+name+'.log')
 with file.open('a')as output:
  ret=subprocess.run(['Rscript','--vanilla','oracle.R',algorithm,profile,name],stdout=output,stderr=subprocess.STDOUT)
 print(name,ret.returncode,file.read_text()[-215:],flush=True)
 return ret.returncode
with ThreadPoolExecutor(int(num))as pool:
 results=list(pool.map(one,species))
sys.exit(max(results))
