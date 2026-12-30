"""End-to-end checks for the QA service. No server setup or product writes."""
import io
import json
import sys
import zipfile
from pathlib import Path
from driver import new_case, METRICS, MISSING, read_csv, project_upload, sha


def main():
    cfg,a = new_case("api")
    def authorization():
        health = a.get("/api/health", auth=False, raw=True)
        bad = a.get("/api/bootstrap",auth=False,error=True)
        assert bad["http_status"] in (401,403)
        boot = a.get("/api/bootstrap")
        keys = ("version","defaults","models","metrics","upload_limit","data_configured")
        assert all(k in boot for k in keys) and boot["models"] and boot["metrics"]
        return dict(version=boot["version"],unauthorized=bad["http_status"],
                    data_configured=boot["data_configured"],health_bytes=len(health))
    if not a.test("authorization",authorization) or cfg.smoke:
        return a.finish()

    def read_only():
        root=Path("/work/v028/rc2/examples/abies-alba")
        paths=["observations.csv","climate/bio01.tif","climate/bio07.tif","climate/bio12.tif"]
        digests = {name: sha((root/name).read_bytes()) for name in paths}
        entries = a.get("/api/files",path_arg="data/冷杉")["entries"]
        assert {"observations.csv","climate"}<={x["name"] for x in entries}
        climate=a.get("/api/files",path_arg="data/冷杉/climate")["entries"]
        assert {"bio01.tif","bio07.tif","bio12.tif"}<={x["name"] for x in climate}
        preview = a.get("/api/preview",path_arg="data/冷杉/observations.csv")
        assert preview["headers"] and preview["rows"]
        return digests
    initial=a.test("readonly-data",read_only)

    def upload():
        result=a.request("PUT","/api/upload",MISSING,batch=cfg.id,name="两折.csv")
        assert result["size"]==len(MISSING) and result["path"]
        preview=a.get("/api/preview",path_arg=result["path"])
        assert preview["headers"]==["species","response","fold","x"] and len(preview["rows"])==4
        assert preview["truncated"] is False
        return result
    uploaded=a.test("csv-upload",upload)
    def invalid():
        return a.request("PUT","/api/upload",MISSING,batch="invalid batch",name="bad.csv",error=True)
    a.test("reject-invalid-batch",invalid)
    def deficient():
        p=project_upload(uploaded["path"])
        reviewed=a.submit("prepare",p,label="missing-class")
        s=a.summary(reviewed["id"])
        assert s["validation_ready"] is False and s["issues"],"missing-class check must block fitting"
        failed=a.submit("train",p,invalid=True,label="blocked")
        assert failed["message"]
        return dict(ready=False,issues=s["issues"],training=failed["status"])
    if uploaded:
        a.test("deficient-fold",deficient)

    def example():
        doc=a.request("POST","/api/example")
        p=doc["project"]
        assert len(p["layers"])==3 and p["observations"] and not p.get("scenarios")
        assert p["seed"]==42 and p["background"]==1000 and p["folds"]==5
        assert set(p["models"])=={"GLM","SRE"}
        assert {Path(x).name for x in p["layers"]}=={"bio01.tif","bio07.tif","bio12.tif"}
        return p
    p=a.test("example",example)
    if not p:
        return a.finish()
    def save_reload():
        created=a.request("POST","/api/projects",{"name":cfg.id+"-冷杉","project":p})
        restored=a.get("/api/projects/"+created["id"])
        assert restored["project"]==created["project"] and restored["name"]==created["name"]
        assert any(row["id"]==created["id"] for row in a.get("/api/projects"))
        for key in ("observations","layers","models","seed","folds","background"):
            assert restored["project"][key]==p[key],key
        return dict(id=created["id"],name=restored["name"])
    a.test("save-reload",save_reload)

    def review():
        row=a.submit("prepare",p)
        s=a.summary(row["id"])
        assert s["validation_ready"] is True and s["records"]==1234 and s["presences"]==234
        return dict(id=row["id"],records=s["records"],presences=s["presences"])
    if not a.test("prepare",review):
        return a.finish()
    fit=a.test("train",lambda:a.submit("train",p))
    if not fit:
        return a.finish()
    rid=fit["id"]
    prefix="/api/runs/"+rid
    def training_summary():
        s=a.summary(rid)
        assert s["records"]==1234 and s["presences"]==234 and s["metrics"]
        assert s["layers"] and s["files"]
        assert "projection/thresholds.json" in {x["path"] for x in s["files"]}
        cuts=json.loads(a.file(rid,"projection/thresholds.json"))
        assert cuts["ensemble"]["metrics"]["TSS"]["cutoff"]==0.718
        for model,cut in (("GLM",0.444),("SRE",0.505)):
            assert cuts["members"][model]["metrics"]["TSS"]["cutoff"]==cut
        rows=read_csv(a.file(rid,"samples.csv"))
        assert len(rows)==1234 and len({r["pixel_id"] for r in rows})==1234
        assert len(read_csv(a.file(rid,"fitted_models.csv")))==12
        page=a.get(prefix+"/table",path_arg="samples.csv",offset=1,limit=4)
        assert len(page["rows"])==4
        return dict(layers=len(s["layers"]),samples=len(rows),threshold=0.718,fits=12)
    a.test("outputs",training_summary)
    def map_probe():
        import base64
        import numpy as np
        from rasterio.io import MemoryFile
        layer=next(x for x in a.summary(rid)["layers"] if "probability" in x["name"].lower())
        raster=a.file(rid,"current/probability.tif")
        with MemoryFile(raster) as mf, mf.open() as src:
            z=src.read(1,masked=True)
            assert src.shape==(120,150) and int(z.count())==5176
            cells=np.argwhere(~np.ma.getmaskarray(z))
            row,col=map(int,cells[len(cells)//2])
        img=a.get(prefix+"/map",layer=layer["index"],width=600,height=480,zoom=1,x=.5,y=.5)
        probe_only=a.get(prefix+"/map",layer=layer["index"],width=600,height=480,zoom=1,x=.5,y=.5,
                  px=int(col*4+2),py=int(row*4+2))
        assert img["image"].startswith("data:image/png;base64,") and img["legend"]
        assert base64.b64decode(img["image"].partition(",")[2]).startswith(b"\x89PNG\r\n\x1a\n")
        assert (img["cols"],img["rows"])==(150,120)
        assert "probe" in probe_only and "image" not in probe_only
        probe=probe_only["probe"]
        assert probe["value"] is not None
        expected=float(z[int(probe["row"]),int(probe["col"])])
        assert abs(expected-float(probe["value"]))<1e-6,(expected,probe)
        return dict(size=[img["width"],img["height"]],probe=probe,expected=expected,valid=5176)
    a.test("map-pixel",map_probe)
    def archive():
        data=a.get(prefix+"/archive",raw=True)
        with zipfile.ZipFile(io.BytesIO(data)) as z:
            assert z.testzip() is None
            entries=z.namelist()
            assert all(any(name.endswith(key) for name in entries) for key in ("models.json","samples.csv","audit.json"))
            return dict(count=len(entries),sha256=sha(data))
    a.test("archive",archive)
    def project():
        opts=dict(layers=p["layers"][::-1],binary_metrics=METRICS,filter_metrics=METRICS,
                  projection_members=["base","PA1_RUN1_GLM"])
        row=a.submit("project",opts,source=rid)
        s=a.summary(row["id"])
        paths={i["path"] for i in s["files"]}
        def read(key):
            assert key in paths,key
            return a.file(row["id"],key)
        index=json.loads(read("jobs/J001/projection/index.json"))
        assert len(index["products"])==94 and len(index["unavailable"])==2
        assert {x["kind"] for x in index["unavailable"] if x["target"]=="SRE" and x["metric"]=="BOYCE"}=={"binary","filtered"}
        fold=json.loads(read("jobs/J002/projection/thresholds.json"))["ensemble"]
        assert fold["n"]==987 and fold["metrics"]["TSS"]["cutoff"]==0.469
        for key in ("current/probability.tif","projection/thresholds.json"):
            assert sha(read("jobs/J001/"+key))==sha(a.file(rid,key)),key
        return dict(id=row["id"],generated=94,skipped=2,fold_n=987,fold_tss=0.469)
    a.test("projection",project)
    if initial:
        def unchanged():
            assert all(sha((Path("/work/v028/rc2/examples/abies-alba")/name).read_bytes())==digest for name,digest in initial.items())
            return {"unchanged":len(initial)}
        a.test("source-integrity",unchanged)
    return a.finish()


if __name__=="__main__":
    sys.exit(main())
