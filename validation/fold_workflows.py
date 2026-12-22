"""Create independent Sdmflow runs on the same inputs as fold_reference.R."""
import json
import os
from pathlib import Path
import subprocess
import sys

exe, baseline, out = (Path(arg).resolve(strict=True) for arg in sys.argv[1:])
names = ["bio3", "bio4", "bio7", "bio11", "bio12"]
for by in ["all", "PA+run", "algo"]:
    config = dict(
        observations=str(baseline / "observations.csv"),
        layers=[str(baseline / "current" / f"{v}.tif") for v in names],
        scenarios={"future": [str(baseline / "future" / f"{v}.tif") for v in names]},
        models=["GLM", "SRE"],
        cv="user",
        weights="uniform",
        response="binary",
        ridge=0,
        sre_quantile=0.025,
        member_source="folds",
        em_by=by,
        selection_metric="AUCroc",
        selection_dataset="validation",
        score_threshold=0,
        importance_reps=0,
    )
    settings = out / f"{by}.json"
    settings.write_text(json.dumps(config, indent=2), encoding="utf-8")
    subprocess.run([str(exe), "--project", str(settings), str(out / by)],
                   env={**os.environ, "PATH": "", "R_HOME": "", "JAVA_HOME": ""}, cwd=out,
                   timeout=300, check=True)
    print("Built", by, flush=True)
