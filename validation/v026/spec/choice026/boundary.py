"""An exact tie fixture: two sets of 40 duplicate feature rows, no coordinates."""
from fixture import *
case=ROOT/'boundary'
case.mkdir()
dump(case/'input.csv',['species','response','fold','a'],[('QA',(i//2)%2,1+(i//4)%2,i%2)for i in range(80)])
dump(case/'new.csv',['a'],[[0],[1],[0.5]])
cfg={'observations':'input.csv','table_columns':['a'],'response':'binary','models':['GLM'],'cv':'user','weights':'uniform',
     'workers':1,'importance_reps':0,'aoa':True,'aoa_options':{'density':True},'scenarios':{'novel':['new.csv']}}
(case/'case.json').write_text(json.dumps(cfg,indent=2),encoding='utf8')
r=subprocess.run([CLI,'--project','case.json','out'],cwd=case,capture_output=True,text=True,timeout=75)
(case/'run.log').write_text("exit=%d\n%s\n%s"%(r.returncode,r.stdout,r.stderr),encoding='utf8')
assert r.returncode==0, r.stderr
print((case/'out/novel/predictions.csv').read_text())
