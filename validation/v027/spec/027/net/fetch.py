from pathlib import Path
import os,subprocess,hashlib,re,gzip,sys,concurrent.futures
tgt=Path('/work/spec/027/net/downloads')
roots={'cran':'https://cloud.r-project.org/src/contrib/','ppm':'https://packagemanager.posit.co/cran/__linux__/jammy/latest/src/contrib/','torch':'https://torch-cdn.mlverse.org/packages/cpu/0.17.0/src/contrib/'}
def get(source,filename,saveas=None,hashcheck=None):
    dest=tgt/(saveas or (source+'-'+filename))
    if dest.is_file() and ((not hashcheck) or hashlib.md5(dest.read_bytes()).hexdigest()==hashcheck):return dest
    url=roots.get(source,source)+filename
    tmp=dest.with_name(dest.name+'.part')
    cmd=['curl','-fsSL','--retry','2','--max-time','300','--connect-timeout','20','-H','User-Agent: R (4.1.2 x86_64-pc-linux-gnu x86_64 linux-gnu)',url,'-o',str(tmp)]
    if subprocess.run(cmd).returncode:raise RuntimeError(filename)
    if hashcheck and hashlib.md5(tmp.read_bytes()).hexdigest()!=hashcheck:raise ValueError(dest)
    tmp.rename(dest)
    print(dest.name,dest.stat().st_size,flush=True)
    return dest
def index(source):
    file=get(source,'PACKAGES.gz')
    data=gzip.open(file,'rt').read().split('\n\n')
    parsed=[dict(i.split(': ',1)for i in re.sub(r'\n +',' ',p).splitlines() if ': ' in i)for p in data]
    return {r['Package']:r for r in parsed if 'Package'in r}
def package(name,source='cran'):
    idx=index(source)
    entry=idx[name]
    return get(source,name+'_'+entry['Version']+'.tar.gz',hashcheck=entry.get('MD5sum') if source=='cran' else None)
if __name__=='__main__':
    with concurrent.futures.ThreadPoolExecutor(2)as pool:
        print(list(pool.map(lambda src:get(src,'PACKAGES.gz'),['cran','ppm','torch'])))
