"""Synthetic QA samples only. Each run uses its own fresh directory."""
import csv, json, os, math, subprocess, hashlib
from pathlib import Path

ROOT=Path(__file__).resolve().parent
CLI=Path('/work/spec/next/test-cli-026a')
assert ROOT == Path('/work/spec/choice026') and os.getuid()==1002
os.environ.update(OMP_NUM_THREADS='1',RAYON_NUM_THREADS='1',OPENBLAS_NUM_THREADS='1',
                  MKL_NUM_THREADS='1',NUMEXPR_NUM_THREADS='1',PYTHONDONTWRITEBYTECODE='1',
                  HOME=str(ROOT),TMPDIR=str(ROOT))

def dump(path,cols,rows):
    with path.open("w",encoding="utf-8",newline="") as fp:
        writer=csv.writer(fp);writer.writerow(cols);writer.writerows(rows)

def make(name,perfold=None,flip='',order=('or10','auc','ncoef','aicc'),rm=(0.5,2.),cap=5000,varied=False):
    d=ROOT/name
    d.mkdir()
    k=2 if perfold else 3
    n=96 if perfold else 120
    obs=[]
    for i in range(n):
        fold=1+i%k
        y0=int(i//k<perfold) if perfold else int((i//3*17+i*3)%23<9)
        x=math.sin(0.71*i)+0.012*i+0.90*y0
        z=math.cos(i*1.13)+0.004*i-0.5*y0
        y=1-y0 if flip=="hold" and fold==1 else y0
        obs.append(("QA",y,1,fold,x,2*x,z))
    dump(d/'input.csv',['species','response','pa1','fold','a','dup','z'],obs)
    external=[("QA",i%2 ^ int(flip=="external"),2*i+10,4*i+20,-3.-i) for i in range(12)]
    if varied:
        external=[("QA",int(i>=6)^int(flip=="external"),-.6+.25*i,-1.2+.5*i,.7-.09*i) for i in range(12)]
    dump(d/'independent.csv' ,['species','response','a','dup','z'],external)
    query=[[obs[i][6],obs[i][4],obs[i][5]] for i in (0,1,2,3,4)]
    query.extend([[0.1,0.2,0.4],[0.1,0.2,-999],[9.,7.,14.],[-0.5,2.8,5.6]])
    dump(d/'new.csv',['z','a','dup'],query)
    cfg={
        'observations':'input.csv','evaluation':'independent.csv','table_columns':['a','dup','z'],
        'response':'presence','pseudo_absence':'user','cv':'user','models':['MAXNET'],
        'weights':'uniform','tune':True,'workers':1,'seed':112,'importance_reps':0,
        'parameters':{'maxnet_iterations':cap,'maxnet_restart':True},
        'screen':{'max_correlation':.999,'protect':['a']},
        'search':{'MAXNET':{'axes':{'maxnet_features':['L','LQ'],'maxnet_penalty':list(rm)},'folds':2,'budget':4,
            'selection':{'order':list(order),'aicc_domain':'training_background','retain_candidates':True}}},
        'scenarios':{'novel':['new.csv']},'aoa':True,'aoa_options':{'density':True}}
    (d/'case.json').write_text(json.dumps(cfg,indent=2),encoding="utf8")
    r=subprocess.run([str(CLI),'--project',str(d/'case.json'),str(d/'out')],cwd=d,capture_output=True,text=True,timeout=150)
    (d/'run.log').write_text("exit=%d\n%s\n%s"%(r.returncode,r.stdout,r.stderr),encoding='utf8')
    if r.returncode: raise RuntimeError((name,r.returncode,r.stderr[-240:]))
    return json.loads((d/'out/metrics.json').read_text())['MAXNET']['tuning']

if __name__=='__main__':
    for kwargs in [dict(name='main'),dict(name='denom0',perfold=5,rm=(.1,.3),order=('aicc','auc','ncoef')),
                   dict(name='denom1',perfold=6,rm=(.1,.3),order=('aicc','auc','ncoef')),
                   dict(name='changed_hold',flip='hold'),dict(name='changed_external',flip='external'),
                   dict(name="within",varied=True),dict(name="flipped",varied=True,flip="external")]:
        result=make(**kwargs)
        print(kwargs['name'],[(r['holdout'],[(c.get('ncoef'),c.get('aicc_status'),c.get('selected'))for c in r['candidates']])for r in result[:1]],flush=True)
