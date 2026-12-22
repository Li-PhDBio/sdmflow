import csv,json,subprocess,time,sys
from pathlib import Path
exe=Path(sys.argv[1]).resolve(strict=True)
root=Path(sys.argv[2]).resolve(strict=True)
out=root/('test-'+str(time.time_ns()))
out.mkdir()
def read(path):
    with path.open(newline="",encoding="utf-8-sig") as f:return list(csv.DictReader(f))
errors=[]
for k in ('count','abundance','relative','multiclass','ordinal'):
    factor=k in ('multiclass','ordinal')
    model='CTA' if factor else 'GLM'
    p={"observations":str(root/(k+".csv")),"layers":[str(root/(n+".tif")) for n in ("bioA","bioB")],"models":[model],
        "cv":"user","ridge":0,"response":k,"ensemble":"EMmode" if factor else "EMmean","weights":"uniform"}
    file=out/(k+'.json')
    file.write_text(json.dumps(p),encoding='utf-8')
    subprocess.run([str(exe),"--project",str(file),str(out/k)],cwd=out,check=True,timeout=120)
    a=read(out/k/'samples.csv')
    b=read(root/(k+'-ref.csv'))
    assert len(a)==144
    scores={('full' if row["run"]=='allRun' else row["run"],int(row['points'])):float(row['pred'])-int(factor) for row in b}
    for group in ('full','oof'):
        differences=[]
        for i,row in enumerate(a,1):
            assert int(row['source_row'])==i+1
            ref=scores[('full' if group=='full' else 'RUN'+row['fold'],i)]
            differences.append(abs(ref-float(row[group+'_'+model])))
        print(k,group,len(differences),'max diff',max(differences),'different',sum(e>1e-6 for e in differences))
        if max(differences)>1e-6:errors.append((k,group))
if errors:raise ValueError(errors)
print("NONBINARY VERIFIED")
