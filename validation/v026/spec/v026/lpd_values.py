"""Independent LPD zero-radius calculation from the public synthetic CSV, with fold exclusions."""
from driver import *
import sys
ui=Path(sys.argv.pop(1)).resolve()
ref=json.loads((ui/"checks.json").read_text())
assert ui.parent==ROOT and ref["base"]==BASE
cfg,a=new_case("lpd-verified")
import numpy as np
def check():
    source=ROOT/"choice026/boundary"
    samples=read_csv((source/"input.csv").read_bytes())
    vals=np.array([float(r["a"]) for r in samples])
    folds=np.array([int(r["fold"]) for r in samples])
    queries=np.array([float(r["a"]) for r in read_csv((source/"new.csv").read_bytes())])
    distances=np.abs(vals[None,:]-vals[:,None])/vals.std(ddof=1)
    paired=distances[np.triu_indices(len(vals),1)].mean()
    distances[folds[:,None]==folds[None,:]]=np.inf
    oof=distances.min(1)/paired
    assert len(oof)==80 and np.all(oof==0)
    d=np.abs(vals[None,:]-queries[:,None])/vals.std(ddof=1)
    di=d.min(1)/paired
    assert np.allclose(di,[0,0,.9875])
    models=set()
    outputs={}
    for tag in ("inclusive","strict","off"):
        rid=ref["runs"][tag]
        report=json.loads(a.file(rid,"aoa.json"))
        models.add(sha(a.file(rid,"models.json")))
        rows=read_csv(a.file(rid,"novel/predictions.csv"))
        assert np.allclose(di,[float(r["DI"]) for r in rows],rtol=0,atol=1e-10)
        assert np.array_equal((di<=0).astype(int),[int(r["AOA"]) for r in rows])
        assert abs(report["mean_pairwise_distance"]-paired)<1e-11
        assert np.array_equal(report["training_di_in_samples_csv_order"],oof)
        if tag!="off":
            compare=np.less_equal if tag=="inclusive" else np.less
            counts=compare(d,0).sum(1)
            assert np.array_equal(counts,[int(r["LPD"]) for r in rows])
            assert report["lpd_boundary"]==tag and report["lpd_reference_boundary"]=="strict"
        else:
            assert not report["density"] and not any("LPD" in row for row in rows)
        outputs[tag]=rows
    assert len(models)==1
    return {"predictions":outputs,"model_sha256":models.pop(),"n":len(vals),"pair_mean":float(paired)}
a.test("independent-zero-radius",check)
sys.exit(a.finish())
