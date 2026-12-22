"""Compare WGS84 target pixel centers with independently projected terra points."""
from pathlib import Path
import csv
import json
import sys
import subprocess
import time

if not __debug__:
    raise RuntimeError("Assertions required")
if len(sys.argv) not in (4,5) or (len(sys.argv)==5 and sys.argv[4]!="all"):
    raise ValueError("expected executable, source, work and optionally all")
exe, source, work = [Path(arg).resolve(strict=True) for arg in sys.argv[1:4]]
codes = [3857,*range(32601,32661),*range(32701,32761)] if len(sys.argv)==5 else [3857,32650,32756]
job = work / ("crs-" + str(time.time_ns()))
job.mkdir()
print(job, flush=True)


def read(path):
    with path.open(encoding="utf8", newline="") as stream:
        return list(csv.DictReader(stream))


for epsg in codes:
    d = source / str(epsg)
    truth = read(d / "records.csv")
    assert len(truth) == 437
    for mode in ["strict", "nearest", "bilinear"]:
        config = dict(observations=str(d/"records.csv"), response="binary", models=["GLM"],
                      layers=[str(d/(v+".tif")) for v in ["anchor","projected","class"]],
                      categorical=["class"], cv="user", alignment=mode, importance_reps=0)
        out = job / f"{epsg}-{mode}"
        project = out.with_suffix(".json")
        project.write_text(json.dumps(config), encoding="utf8")
        child = subprocess.run([exe, "--project", project, out], cwd=job, capture_output=True, timeout=90)
        if mode == "strict":
            assert child.returncode != 0 and not out.exists()
            continue
        assert child.returncode == 0, child.stderr.decode("utf8","replace")
        samples = read(out/"samples.csv")
        assert len(samples) == len(truth)
        errors = []
        for i, (actual, expected) in enumerate(zip(samples, truth)):
            assert int(actual["source_row"]) == i+2
            assert float(actual["var_class"]) == float(expected["category"])
            errors.append(abs(float(actual["var_projected"])-float(expected[mode])))
        print(epsg, mode, len(errors), max(errors), flush=True)
        assert max(errors) < 1e-7
        config["mask"] = str(d/"mask.tif")
        config["observations"] = str(out.with_suffix(".csv"))
        kept = [r for r in truth if r["keep"] == "1"]
        with Path(config["observations"]).open("w", newline="", encoding="utf8") as f:
            writer=csv.DictWriter(f,fieldnames=list(truth[0]))
            writer.writeheader()
            writer.writerows(kept)
        project = job / f"masked-{epsg}-{mode}.json"
        project.write_text(json.dumps(config), encoding="utf8")
        target = project.with_suffix("")
        subprocess.run([exe,"--project",project,target],cwd=job,check=True,timeout=90)
        assert json.loads((target/"current/layers.json").read_bytes())["valid_pixels"] == len(kept)
    single = dict(observations=str(d/"records.csv"), response="binary", models=["GLM"],
                  layers=[str(d/"projected.tif")], cv="user", alignment="bilinear",
                  importance_reps=0, deduplicate=False)
    one = job / f"only-{epsg}.json"
    one.write_text(json.dumps(single), encoding="utf8")
    dst = one.with_suffix("")
    proc=subprocess.run([exe,"--project",one,dst],cwd=job,capture_output=True,timeout=90)
    assert proc.returncode==0,(epsg,proc.stderr.decode("utf8","replace"))
    meta = json.loads((dst/"current/layers.json").read_bytes())
    assert meta["input_epsg"]==[epsg] and meta["output_epsg"]==4326
    assert 437 <= meta["valid_pixels"] <= (49*73 if len(codes)>3 else 33*37)
    assert len(read(dst/"samples.csv")) == len(truth)
    print("primary",epsg,meta["valid_pixels"])
print("PROJECTED INPUTS VERIFIED",len(codes))
