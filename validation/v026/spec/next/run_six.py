"""Run the same explicit contracts on all public species, with first failures retained."""
import os,sys,json,hashlib,subprocess,time,csv
from pathlib import Path
root=Path(__file__).resolve().parent
exe=Path(sys.argv[1]).resolve(strict=True)
ref=(root/sys.argv[2]).resolve(strict=True)
dest=(root/sys.argv[3]).resolve()
assert ref.parent==dest.parent==root and not dest.exists()
dest.mkdir()
sha=lambda p:hashlib.sha256(Path(p).read_bytes()).hexdigest()
base=Path("/work/public-reference/biomod2/current")
features=["bio3","bio4","bio7","bio11","bio12"]
settings=dict(response="binary",layers=[str(base/(k+".tif")) for k in features],
              models=["GLM","SRE","RF"],cv="user",weights="uniform",ridge=0,
              formula="simple",interactions=0,sre_quantile=.025,importance_reps=0,workers=3,
              tree={"trees":500,"mtry":1,"min_leaf":1,"rf_reference":True})
criteria=dict(GLM_strict_max_exclusive=1e-6,SRE_strict_max=0.,RF_reference_profile_strict_max=0.,
              predictor_strict_max_exclusive=1e-8,RF_mean_absolute_auc_delta_max=.03,RF_min_Pearson=.90)
record=dict(binary=str(exe),sha256=sha(exe),base_hashes={p.name:sha(p) for p in base.glob("*.tif")},criteria=criteria,settings=settings,runs=[])
def snapshot(): (dest/"manifest.json").write_text(json.dumps(record,indent=2))
snapshot()
species=["GuloGulo","ConnochaetesGnou","PantheraOnca","PteropusGiganteus","TenrecEcaudatus","VulpesVulpes"]
for name in species:
 for seed in (42,314,2718):
  obs=ref/name/'observations.csv'
  assert obs.exists()
  key=f"{name}_{seed}"
  config=settings|dict(observations=str(obs),seed=seed)
  cfg=dest/(key+".json")
  cfg.write_text(json.dumps(config,indent=2))
  t=time.monotonic()
  with (dest/(key+".log")).open('x') as log:
   proc=subprocess.run([exe,"--project",cfg,dest/key],env={**os.environ,"R_HOME":"","JAVA_HOME":"","PATH":""},cwd=dest,
       stdout=log,stderr=subprocess.STDOUT,timeout=600)
  result=dict(species=name,seed=seed,settings=cfg.name,input_sha256=sha(obs),exit_code=proc.returncode,elapsed=time.monotonic()-t)
  if proc.returncode==0:
   result['samples_hash']=sha(dest/key/'samples.csv')
  else:
   result['message']=(dest/(key+".log")).read_text()[-300:]
  record["runs"].append(result)
  snapshot()
  print(key,proc.returncode,round(result["elapsed"],2),result.get("message",""),flush=True)
  if not result.get('samples_hash') and len(record["runs"])==1: break
assert len(record["runs"])==18 and all(x["exit_code"]==0 for x in record["runs"])
