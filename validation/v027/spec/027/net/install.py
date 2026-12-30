from pathlib import Path
import os,sys,subprocess,hashlib
home=Path('/work/spec/027/net')
assert Path.cwd()==home
os.environ.update(MAKEFLAGS='-j2',TORCH_INSTALL='0',R_LIBS_USER=str(home/'lib')+':/work/spec/027/lib:/work/spec/next/r-lib')
for p in sys.argv[1:]:
  label='torch-torch' if p=='cpu' else 'cran-'+p
  f=next((home/'downloads').glob(label+'_*.tar.gz'))
  log=home/'logs'/('install-'+p+'.log')
  args=['R','CMD','INSTALL','--no-multiarch','--no-docs','--no-help','--no-html','--no-demo','-l',str(home/'lib'),str(f)]
  with log.open('w')as fp:
    result=subprocess.run(args,stdout=fp,stderr=subprocess.STDOUT)
  print(p,result.returncode,log.read_text()[-850:] if result.returncode else "ok",flush=True)
