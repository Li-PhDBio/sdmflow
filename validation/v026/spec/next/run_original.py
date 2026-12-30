"""Keep all three original scripts unchanged. Formal non-zero exit is a result, not a skipped check."""
from pathlib import Path
import os,sys,json,hashlib,subprocess,csv,time
root=Path(__file__).resolve().parent
base=Path('/work/public-reference/biomod2')
ref=base.parent/'folds_baseline'
val=Path('/work/qa-source/validation')
exe=Path(sys.argv[1]).resolve(strict=True)
case=(root/sys.argv[2]).resolve()
assert root==case.parent and not case.exists()
case.mkdir()
runs=case/'runs'
runs.mkdir()
def sha(p):return hashlib.sha256(Path(p).read_bytes()).hexdigest()
def inputs():
 return {str(f):sha(f) for top in (base,ref) for f in sorted(top.rglob('*')) if f.is_file()}
before=inputs()
record={"binary":str(exe),"binary_sha256":sha(exe),"inputs":before,
 "original_scripts":{str(val/n):sha(val/n) for n in ("fold_workflows.py","fold_reference.R","check_folds.R")},"steps":[]}
def write():
 (case/'provenance.json').write_text(json.dumps(record,ensure_ascii=False,indent=2))
def run(stage,cmd):
 t=time.monotonic()
 with (case/(stage+'.log')).open('x') as log:
  proc=subprocess.run(cmd,cwd=case,stdout=log,stderr=subprocess.STDOUT,timeout=350)
 record["steps"].append(dict(stage=stage,args=list(map(str,cmd)),rc=proc.returncode,elapsed=time.monotonic()-t))
 write()
 print(stage,proc.returncode,flush=True)
 return proc.returncode
write()
assert run("generate",[sys.executable,"-B",val/'fold_workflows.py',exe,base,runs])==0
for key,args,name in (("formal",[],"comparison.csv"),("reference",["--reference-layers"],"reference-comparison.csv")):
 rc=run(key,["Rscript","--vanilla",val/'check_folds.R',base,ref,runs,*args])
 path=runs/name
 if path.exists():
  rows=list(csv.DictReader(path.open()))
  record[key]=dict(sha256=sha(path),n=len(rows),passed=sum(r['passed']=='TRUE' for r in rows),max_error=max(float(r["error"]) for r in rows))
  print(record[key])
record["unchanged"]=before==inputs() and sha(exe)==record["binary_sha256"]
write()
assert record["unchanged"] and all(record[k]["n"]==190 for k in ("formal","reference"))
