"""Assemble the text-only QA evidence directory. Never copy files, binaries or secrets from a running deployment."""
from driver import *
import http.client,sys,collections
prefix=sys.argv[1]
assert re.fullmatch("[a-z0-9]+",prefix)
assert Path.cwd()==ROOT
code=ROOT/"scripts"
out=ROOT/"verification"
assert out.parent==ROOT and not out.is_symlink() and not any(out.iterdir())
key=TOKEN.read_bytes().strip()
assert key
def put(path,raw):
    p=out/path
    assert p.resolve().is_relative_to(out.resolve()) and p.suffix in (".json",".py",".csv",".txt")
    assert key not in raw and b"\0" not in raw and not re.search(rb"data:image/[^;]{1,20};base64,[A-Za-z0-9+/]{100}",raw)
    raw.decode("utf8")
    p.parent.mkdir(parents=True,exist_ok=True)
    with p.open("xb") as file:file.write(raw)
    return sha(raw)
def save(path,v):
    return put(path,(json.dumps(v,indent=2,ensure_ascii=False,allow_nan=False)+"\n").encode())
def copy(path):
    return put(path,(ROOT/path).read_bytes())
def data(path):
    return json.loads((ROOT/path).read_text())
old=ROOT/(prefix+"-suite")
legacy=data(old/"manifest.json")
more=data(old/"advanced.json")
assert legacy["image_id_as_supplied"]==more["candidate_image_as_provided"]==os.environ["QA_IMAGE"]
assert legacy["base"]==more["base"]==BASE and legacy["tag"]==more["tag"]==TAG
assert legacy["passed"]==legacy["total"]==25 and more["advanced_pass"]==more["advanced_total"]==17
hashes={name:put(name,(old/name).read_bytes()) for name in ("manifest.json","advanced.json")}
assert hashes["manifest.json"]==more["legacy_manifest_hash"]
evidence={}
scripts=set(legacy["scripts"])
scripts.update(("run_advanced.py","ui7_classic.py","ui7.py","collect27.py","driver.py"))
for label,row in list(legacy["evidence"].items())+list(more["workflows"].items()):
    assert row["status"]=="passed"
    file=row.get("source",row.get("path"))
    assert copy(file)==row["sha256"]
    content=data(file)
    assert content["status"]=="passed" and content["base"]==BASE and not content["issues"]
    evidence[label]=dict(path=file,sha256=row["sha256"],status="passed")
    if row.get("test_script"):
        name=row["test_script"]+".py"
        assert sha((code/name).read_bytes())==row["script_hash"]
        scripts.add(name)
assert len(evidence)==42
new={}
for label,case,module,inputs,extra in [
        ("drafts","default02","defaults27",[],{}),
        ("drafts_phone","defaultsphone01","defaults27",[],{"TOUCH_QA":"1"}),
        ("native","fresh01","fresh27",[],{}),
        ("solvers","solvers02","solvers27",[],{}),
        ("solvers_phone","solversphone01","solvers27",[],{"TOUCH_QA":"1"}),
        ("solver_export","solvervalues01","solver_audit27",[prefix+"-solvers01",prefix+"-solvers02"],{})]:
    folder=prefix+"-"+case
    path=folder+"/checks.json"
    result=data(path)
    assert result["status"]=="passed" and not result["issues"] and result["base"]==BASE
    new[label]=dict(path=path,sha256=copy(path),status="passed",script="scripts/"+module+".py",inputs=inputs,
                    cli_id=folder,environment=extra,steps=list(result["steps"]))
    scripts.add(module+".py")
earlier={}
for case,module,reason,rerun in [
    ("default01","defaults27.initial","The initial checker expected omitted default values to be present in the response. The corrected checker requires both actual browser values, independently interprets absent server keys as historical defaults, and verifies saving and reopening.","drafts"),
    ("solvers01","solvers27.initial","The first browser collector shadowed Python's built-in zip during report extraction. The initiated uncached run completed and was independently checked alongside its cached rerun.","solvers")]:
    path=prefix+"-"+case+"/checks.json"
    result=data(path)
    assert result["status"]=="failed" and result["base"]==BASE
    earlier[case]=dict(path=path,sha256=copy(path),status="test_harness_error",script="scripts/"+module+".py",
                       reason=reason,rerun=rerun,first_error=result["issues"][0]["error"])
    scripts.add(module+".py")
for n,v in legacy["scripts"].items(): assert sha((code/n).read_bytes())==v
for n,v in more["helper_hashes"].items(): assert sha((code/n).read_bytes())==v
assert sha((code/"run_advanced.py").read_bytes())==more["runner_sha256"]
script_hashes={k:copy("scripts/"+k) for k in sorted(scripts)}
for name in ("input.csv","new.csv","case.json"):
    copy("choice026/boundary/"+name)
assert copy("fixtures7/manifest.json")==legacy["fixture_sha256"]
web=Path("/work/v027/rc1/web")
client=http.client.HTTPConnection(HOST,PORT,timeout=30)
verified={}
for path in sorted(web.glob("*")):
    if not path.is_file(): continue
    client.request("GET","/" if path.name=="index.html" else "/"+path.name)
    response=client.getresponse()
    body=response.read()
    assert response.status==200 and sha(body)==sha(path.read_bytes()),path.name
    verified[path.name]=sha(body)
assert len(verified)==18
save("source-verification.json",dict(verified_ui_assets=verified,rust_source_sha256={str(p.relative_to(web.parent)):sha(p.read_bytes())
    for p in sorted((web.parent/"crates").rglob("*.rs"))}))
index=dict(service=BASE,tag=TAG,reported_image_id=os.environ["QA_IMAGE"],
    status="passed",previous_cases=42,added_cases=6,total_cases=48,passing_cases=48,
    version=data(prefix+"-api01/checks.json")["steps"]["authorization"]["version"],
    recorded_utc=time.strftime("%Y-%m-%dT%H:%M:%SZ",time.gmtime()),
    coverage_notes=[
        "Desktop Chromium and mobile touch emulation use only the isolated service endpoint.",
        "The image ID was supplied by the release coordinator. All 18 served static assets match the read-only candidate copy.",
        "Fresh examples require MAXNET 5000/true. Legacy projects use 600/false for absent keys individually.",
        "The same 42 regression workflows and numeric gates were retained. The new-example display expectation alone now uses 5000/true.",
        "The exported cold-fit and cache-hit data were both checked, including 3702 held-out values per run.",
        "The physical mobile device, native OS save dialog, production deployment and independent R parity for the new solver paths were outside this QA run."],
    scripts=script_hashes,previous_indices=hashes,previous=evidence,added=new,earlier_attempts=earlier,
    native=data(new["native"]["path"])["steps"]["fresh-runtime"],
    solver=data(new["solvers"]["path"])["steps"]["actual-fits"],
    numerical_checks=data(new["solver_export"]["path"])["steps"])
assert index["version"]=="0.27.0"
digest=save("index.json",index)
items=[f"{sha(f.read_bytes())}  {f.relative_to(out)}" for f in sorted(out.rglob("*")) if f.is_file()]
checksum=put("SHA256SUMS.txt",("\n".join(items)+"\n").encode())
for entry in items:
    expected,file=entry.split("  ",1)
    assert sha((out/file).read_bytes())==expected
print(digest,checksum,len(items)+1,len(scripts),len(verified))
