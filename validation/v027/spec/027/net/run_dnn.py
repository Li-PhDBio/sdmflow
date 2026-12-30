from pathlib import Path
from concurrent.futures import ThreadPoolExecutor
import os,sys,subprocess,time
home=Path('/work/spec/027/net')
assert Path.cwd()==home
assert os.environ['OMP_NUM_THREADS']=='1' and os.environ['MKL_NUM_THREADS']=='1'
species=['TenrecEcaudatus','VulpesVulpes','ConnochaetesGnou','GuloGulo','PteropusGiganteus','PantheraOnca']
profile=sys.argv[1]
workers=int(sys.argv[2])
assert 1<=workers<=3
def run(sp,s):
    fpath=home/'logs'/(profile+'_'+str(s)+'_'+sp+'.log')
    begin=time.time()
    with fpath.open('a')as fp:
        result=subprocess.run(['Rscript','--vanilla','oracle.R','DNN',profile,sp,str(s)],stdout=fp,stderr=subprocess.STDOUT)
    msg=f'{profile} {s} {sp} exit={result.returncode} {round(time.time()-begin,1)}s'
    print(msg,flush=True)
    if result.returncode:
        print(fpath.read_text()[-600:],flush=True)
        raise RuntimeError(msg)
    return True
for seed in (42,314,2718):
    with ThreadPoolExecutor(workers) as pool:
        jobs=[pool.submit(run,sp,seed) for sp in species]
        assert all(j.result()for j in jobs)
    with (home/'logs'/(profile+'_seed_'+str(seed)+'.log')).open('w') as fp:
        subprocess.run(['python3','-B','score.py'],check=True,stdout=fp)
    print('Saved reference',seed,flush=True)
