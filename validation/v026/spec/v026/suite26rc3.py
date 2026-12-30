"""Report results from one explicit service. Retain any superseded browser-instrumentation failures."""
from driver import *
import sys,subprocess
os.chdir(ROOT)
code=ROOT/"v026"
parser=argparse.ArgumentParser()
parser.add_argument("--prefix",required=True)
parser.add_argument("--collect",action="store_true")
parser.add_argument("--legacy-done",action="store_true")
parser.add_argument("--lpd",action="store_true")
opts=parser.parse_args()
prefix=opts.prefix
assert re.fullmatch("[a-zA-Z0-9_-]{1,16}",prefix)
os.environ["PLAYWRIGHT_BROWSERS_PATH"]="/work/browsers"
os.environ["PYTHONDONTWRITEBYTECODE"]="1"
system="/usr/bin/python3"
browser="/work/browser-env/bin/python"
if not opts.collect and not opts.legacy_done:
    rc=subprocess.run([system,"-B","v026/suite7.py","--prefix",prefix,"--suite","full","--image",os.environ["QA_IMAGE"]],timeout=900).returncode
    print("Legacy suite",rc,flush=True)
folder=ROOT/(prefix+"-suite")
first=folder/"manifest.json"
legacy=json.loads(first.read_text())
assert legacy["base"]==BASE
result=dict(base=BASE,tag=TAG,legacy_pass=legacy["passed"],legacy_total=legacy["total"],legacy_manifest_hash=sha(first.read_bytes()),
            workflows={},earlier_attempts={},notes=["All charts in this package were checked against sample data, not ecological forecasts.",
            "Derived CSV and mask validated over HTTP. Native browser Save As dialog not tested."])
for label,value in legacy["evidence"].items():
    if "sha256" in value: assert sha((ROOT/value["source"]).read_bytes())==value["sha256"]
entries=[
 ("fixtures","fixtures26",system,[prefix+"-api01"]),
 ("geo","geo_api_ui",browser,[]),
 ("features","feature_runs",system,[prefix+"-fixtures01"]),
 ("sci","scientific26",system,[prefix+"-fixtures01",prefix+"-features01",prefix+"-geo01"]),
 *[(k+"UI","new_ui26",browser,[k,prefix+"-fixtures01"]) for k in ("sample","aoa","climate","select")],
 ("policyUI","policy_ui",browser,[]),("policyvals","policy_values",system,[prefix+"-policyUI01"])]
if opts.lpd:
    entries.extend([("rangeui","range_ui",browser,[]),("geodownload","geo_download",browser,[])])
    entries.extend([("lpdui","lpd_ui",browser,[]),("lpdvals","lpd_values",system,[prefix+"-lpdui01"]),("lpdphone","lpd_phone",browser,[])])
entries.extend([("review","review_maxnet",browser,[]),("reviewphone","review_phone",browser,[prefix+"-review01"])])
proof=folder/"source-proof.json"
if proof.exists():
    result["source_proof"]={"path":str(proof),"sha256":sha(proof.read_bytes())}
recheck=folder/"review-check.json"
if recheck.exists(): result["review_check"]={"path":str(recheck),"sha256":sha(recheck.read_bytes())}
red=ROOT/"rc2-review-red/checks.json"
negative=json.loads(red.read_text())
assert negative["status"]=="failed" and negative["initial"]["default"]["buttons"]==0
result["negative_control"]={"case":"RC2 without the review button","path":str(red),"sha256":sha(red.read_bytes()),"reason":negative["issues"][0]["reason"],"script":"review_maxnet.py"}
manifest=folder/"advanced.json"
assert not manifest.exists()
for label,module,python,extra in entries:
    case=prefix+"-"+label+"01"
    cmd=[python,"-B","v026/"+module+".py",*extra,"--id",case]
    if not opts.collect:
        assert not (ROOT/case).exists()
        r=subprocess.run(cmd,stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True,timeout=210)
        print(label,r.returncode,flush=True)
    files=sorted(ROOT.glob(prefix+"-"+label+"[0-9][0-9]/checks.json"))
    assert files,case
    for i,file in enumerate(files):
        data=file.read_bytes()
        assert TOKEN.read_text().strip().encode() not in data
        rec=json.loads(data)
        assert rec["base"]==BASE
        evidence=dict(path=str(file.relative_to(ROOT)),sha256=sha(data),status=rec["status"],test_script=module,issues=rec.get("issues",[]),
                      script_hash=sha((code/(module+".py")).read_bytes()),steps=list(rec["steps"]))
        if i==len(files)-1:
            result["workflows"][label]=evidence
            if label=="sci":
                evidence["input_bundle"]=prefix+"-features"+file.parent.name[-2:]
        else:
            result["earlier_attempts"][file.parent.name]=evidence
            if module=="feature_runs":
                evidence["script_hash"]=sha((code/"feature_runs.rc1.py").read_bytes())
                evidence["note"]="Old-format request did not supply the newly added field. The saved RC2 project explicitly added the correct inclusive default. The replacement check requires that exact value and all original settings."
            if module=="scientific26":
                evidence["note"]="The first response schema assertion prevented the original AOA run ID from being recorded. Rechecked the full numerical suite with the complete job list. Original numeric tolerances retained."
            if module=="new_ui26":
                evidence["script_hash"]=sha((code/"new_ui26.initial.py").read_bytes())
                evidence["note"]="Chromium discarded the intercepted upload body. Rerun checks the actual upload target and saved project fields."
result["advanced_pass"]=sum(v["status"]=="passed" for v in result["workflows"].values())
result["advanced_total"]=len(entries)
result["overall_passed"]=result["advanced_pass"]==len(entries) and result["legacy_pass"]==result["legacy_total"]
result["candidate_image_as_provided"]=os.environ.get("QA_IMAGE","")
result["notes"].append("Chromium FileSystemAccessLocal disabled in a separate context to exercise the real browser download branch. The native OS save dialog is not covered.")
result["helper_hashes"]={name:sha((code/name).read_bytes()) for name in ["ui7.py","driver.py","ui7_classic.py"]}
result["all_workflows"]=result["advanced_total"]+result["legacy_total"]
result["passing_workflows"]=result["advanced_pass"]+result["legacy_pass"]
result["runner_sha256"]=sha(Path(__file__).read_bytes())
manifest.write_text(json.dumps(result,ensure_ascii=False,indent=2))
print("Legacy",result["legacy_pass"],"/",result["legacy_total"],"advanced",result["advanced_pass"],"/",len(entries),sha(manifest.read_bytes()))
sys.exit(int(not result["overall_passed"]))
