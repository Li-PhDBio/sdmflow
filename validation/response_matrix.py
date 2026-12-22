import csv,json,sys,subprocess,math,time
from pathlib import Path
exe=Path(sys.argv[1]).resolve(strict=True)
root=Path(sys.argv[2]).resolve(strict=True)
out=root/('matrix-'+str(time.time_ns()))
out.mkdir()
total=0
failed=[]
for family in ['count','relative','abundance','multiclass','ordinal']:
    nominal=family in ['multiclass','ordinal']
    choices=['CTA','DNN','FDA','MARS','RF','XGBOOST'] if nominal else ['GLM','CTA','DNN','GAM','GBM','MARS','RF','XGBOOST']
    if family=='ordinal':choices.extend(['GAM','GLM'])
    for algo in choices:
        project={"observations":str(root/(family+'.csv')),"layers":[str(root/(v+'.tif')) for v in ("bioA","bioB")],
                 "models":[algo],"response":family,"cv":"user","weights":"uniform","ensemble":"EMmode" if nominal else "EMmean"}
        key=f"{family}-{algo}"
        job=out/key
        file=out/(key+'.json')
        file.write_text(json.dumps(project),encoding='utf-8')
        status=subprocess.run([str(exe),'--project',str(file),str(job)],cwd=out,timeout=100)
        if status.returncode:
            failed.append(key)
            print("FAILED",key,status.returncode,flush=True)
            continue
        assert (job/'current/prediction.tif').is_file() and (job/'report.html').is_file()
        with (job/'samples.csv').open(encoding='utf8')as f:records=list(csv.DictReader(f))
        assert len(records)==144
        for r in records:
            for prefix in ("oof_","full_"):
                v=float(r[prefix+algo])
                assert math.isfinite(v)
                if nominal:assert v in (0,1,2)
                if family=="relative":assert 0.<=v<=1.
                if family=="count":assert v>=0.
        total+=1
        print('PASS',key,flush=True)
print("executed",total,"failed",failed)
if failed:sys.exit(1)
