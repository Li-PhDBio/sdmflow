"""Check a geometry-only WGS84 template in a high latitude UTM study."""
import csv
import json
import subprocess
import sys
import time
from pathlib import Path

if not __debug__:
    raise RuntimeError("Assertions required")
exe, data, dest = [Path(v).resolve(strict=True) for v in sys.argv[1:]]
run = dest / ("template-" + str(time.time_ns()))
run.mkdir()
d=data/"32622"
cfg=dict(observations=str(d/"records.csv"),layers=[str(d/"projected.tif")],response="binary",
         models=["GLM"],alignment="bilinear",cv="user",importance_reps=0)
def perform(label, options, error=None):
    f=run/(label+".json")
    f.write_text(json.dumps(options),encoding="utf8")
    out=run/label
    p=subprocess.run([exe,"--project",f,out],cwd=run,capture_output=True,timeout=90)
    if error:
        assert p.returncode and error in p.stderr.decode("utf8","replace") and not out.exists(),p.stderr
    else:
        assert p.returncode==0,p.stderr.decode("utf8","replace")
    return out

perform("collision",cfg,"同像元")
cfg["template"]=str(d/"anchor.tif")
cfg["scenarios"]={"repeat":cfg["layers"]}
result=perform("aligned",cfg)
assert json.loads((result/"models.json").read_bytes())["variables"]==["projected"]
assert json.loads((result/"repeat/layers.json").read_bytes())["range_comparison"]=="aligned"
assert (result/"repeat/change.tif").is_file()
assert (result/"repeat/probability.tif").read_bytes()==(result/"current/probability.tif").read_bytes()
with (result/"samples.csv").open(encoding="utf8") as stream:
    rows=list(csv.DictReader(stream))
with (d/"records.csv").open(encoding="utf8") as stream:
    reference=list(csv.DictReader(stream))
assert len(rows)==len(reference)==437
assert max(abs(float(r["var_projected"])-float(t["bilinear"])) for r,t in zip(rows,reference))<1e-7
assert str(d/"anchor.tif") in json.loads((result/"audit.json").read_bytes())["input_sha256"]
perform("bad",dict(cfg,template=cfg["layers"][0]),"SDMFLOW_TEMPLATE_CRS")
perform("strict",dict(cfg,alignment="strict"),"SDMFLOW_CRS_ALIGNMENT")
portable=run/"portable"
subprocess.run([exe,"--portable",result,portable],cwd=run,check=True)
options=json.loads((portable/"project.json").read_bytes())
assert (portable/options["template"]).is_file() and not Path(options["template"]).is_absolute()
forecast=run/"forecast"
subprocess.run([exe,"--forecast",portable,forecast,*cfg["layers"]],cwd=run,check=True)
assert (result/"current/probability.tif").read_bytes()==(forecast/"current/probability.tif").read_bytes()
print("TEMPLATE VERIFIED",len(rows))
