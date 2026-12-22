"""Compare native scoring with published Maxent SWD predictions for every held-out row."""
import csv, json, subprocess, sys, time, os
from pathlib import Path

exe=Path(sys.argv[1]).resolve(strict=True)
data=Path(sys.argv[2]).resolve(strict=True)
adapter=exe.parent/'Maxent'
work=data/("maxent-"+str(time.time_ns()))
work.mkdir()
names=["bio3","bio4","bio7","bio11","bio12"]
project=work/"project.json"
project.write_text(json.dumps({"observations":str(data/"observations.csv"),"cv":"user","models":["MAXENT"],
    "weights":"uniform","response":"binary","layers":[str(data/"current"/(n+".tif")) for n in names],"importance_reps":0}),encoding="utf-8")
env={**os.environ,"PATH":"","JAVA_HOME":"","PYTHONPATH":"","R_HOME":""}
for k in ("JAVA_TOOL_OPTIONS","JDK_JAVA_OPTIONS","_JAVA_OPTIONS","CLASSPATH"):
    env.pop(k,None)
print("working",work,flush=True)
subprocess.run([str(exe),"--project",str(project),str(work/"native")],check=True,cwd=work,env=env,timeout=600)
def rows(p):
    with p.open(encoding='utf8',newline='') as f:return list(csv.DictReader(f))
env_data=rows(data/"reference_continuous.csv")
labels=rows(data/"observations.csv")
native=rows(work/"native"/"samples.csv")
assert len(env_data)==len(labels)==len(native)>0
for fold in range(6):
    directory=work/str(fold)
    (directory/"output").mkdir(parents=True)
    ix=[i for i,a in enumerate(labels) if not fold or int(a['fold'])==fold]
    for file,role in [('samples',1),('background',0),('test',None)]:
        with (directory/(file+'.csv')).open('w',newline='') as f:
            w=csv.writer(f)
            w.writerow(["species","longitude","latitude"]+[f'v{i}' for i in range(len(names))])
            for i,(a,b) in enumerate(zip(labels,env_data)):
                if role is None:
                    if fold and int(a['fold'])!=fold:continue
                elif int(a['presence'])!=role or int(a['fold'])==fold:continue
                w.writerow(["target",a["longitude"],a["latitude"]]+[float(b[n]) for n in names])
    cmd=[str(adapter/'runtime/bin/java.exe'),'-XX:-UsePerfData','-Djava.awt.headless=true','-Djava.io.tmpdir=.',
        '-Duser.home=.','-Djava.util.prefs.PreferencesFactory=LocalPreferences','-Xmx512m','-cp',
        os.pathsep.join([str(adapter),str(adapter/'maxent.jar')]),'density.MaxEnt','samplesfile=samples.csv',
        'environmentallayers=background.csv','outputdirectory=output','projectionlayers=test.csv','autorun',
        'nowarnings','noaskoverwrite','nopictures','nojackknife','noresponsecurves','outputformat=cloglog','visible=false','threshold=false']
    subprocess.run(cmd,cwd=directory,env=env,check=True,timeout=90)
    result=rows(directory/'output/target_test.csv')
    assert len(result)==len(ix)
    key='oof_MAXENT' if fold else 'full_MAXENT'
    error=max(abs(float(j['target cloglog values'])-float(native[i][key])) for j,i in zip(result,ix))
    print('fold',fold,'n',len(ix),'max error',error,flush=True)
    assert error<2e-5
print("MAXENT VERIFIED")
