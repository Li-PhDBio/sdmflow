from pathlib import Path
import sys,json,subprocess
from analysis import run_comparison,SPECIES,SEEDS
prog,tag,algo,ref,config=sys.argv[1:6]
cfg=json.loads(config)
root=Path(__file__).resolve().parent
out=root/tag;out.mkdir()
species=SPECIES if len(sys.argv)==6 else [sys.argv[6]]
seeds=SEEDS if len(sys.argv)==6 else [42]
with open(out/"runs.txt","x")as log:
 for sp in species:
  for seed in seeds:
   args=[str(root/prog),str(root.parent/'matrix_raw'/f"{sp}.csv"),str(out/f"{sp}-{seed}"),str(seed),algo,"reference" if ref=='reference' or ref=='rf_vote100' else 'matched',config]
   print(args,file=log,flush=True)
   subprocess.run(args,stdout=log,stderr=log,check=True)
if len(sys.argv)==6:run_comparison('audit-'+tag,[algo],{algo:f"{algo}-{ref}"},'local',tag)
