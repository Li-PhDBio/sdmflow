from defaults import run_case
from native import *
if not Path("checks/seed_reference.csv").exists():subprocess.run(["Rscript","--vanilla","seed_reference.R"],check=True)
rows=read(Path("checks/seed_reference.csv"))
out=[]
for s in seeds:
    _,fits=run_case("first_step",s,dict(decay=.05,epochs=1))
    for k,m in enumerate(fits):
        a=[v for layer in m["layers"]for v in layer["coefficients"]]
        subset=[r for r in rows if int(r["seed"])==s and int(r["fold"])==k]
        b=[float(r["after_one"])for r in subset]
        assert len(a)==len(b)==43 and all(int(x["start_seed"])==s+k for x in subset)
        diff=max(abs(x-y)for x,y in zip(a,b))
        assert diff<1e-11,(s,k,diff)
        out.append(dict(seed=s,fold=k,start_seed=s+k,first_weight=float(subset[0]["first_weight"]),coefficient_count=len(a),max_abs_after_one=diff))
write('checks/seed_check.csv',out)
print(len(out),max(r['max_abs_after_one'] for r in out))
