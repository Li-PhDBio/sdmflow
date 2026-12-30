"""Run selected headless checks or collect checks completed manually in the same QA sandbox."""
from driver import *
import sys,subprocess
os.chdir(ROOT)
code=ROOT/"independent"
parser=argparse.ArgumentParser()
parser.add_argument('--prefix',required=True)
parser.add_argument('--image',default='not supplied')
parser.add_argument('--collect',action='store_true')
parser.add_argument('--suite',choices=['smoke','ui','full'],default='full')
args=parser.parse_args()
assert re.fullmatch("[a-zA-Z0-9_-]{1,18}",args.prefix)
assert args.image=='not supplied' or re.fullmatch("sha256:[a-f0-9]{64}",args.image)
report=dict(time=time.strftime("%Y-%m-%dT%H:%M:%SZ",time.gmtime()),base=BASE,
    image_id_as_supplied=args.image,tag=TAG,suite=args.suite,
    evidence={},scripts={},not_covered=["production deployment","host environment","real mobile hardware"])
evidence=ROOT/(args.prefix+"-suite")
evidence.mkdir(mode=0o700,exist_ok=False)
system="/usr/bin/python3"
browser="/work/browser-env/bin/python"
cases=[("instant","instant_save",browser,None),("late","save_guard",browser,None),
       ("web","check_browser",browser,None),("api","check_api",system,None)]
if args.suite in ["full","ui"]:
    cases.extend([("latefields","late_fields",browser,None),("phone","phone",browser,None),
        ("keys","keys",browser,None),("mapkeys","webmap",browser,"web"),
        ("grid","mismatch_ui",browser,None),("validate","validate_ui",browser,None),
        ("valout","validate_outputs",system,"validate"),("plots","plots_ui",browser,"api"),
        ("compare","compare_ui",browser,"api")])
if args.suite=="full":
    cases.extend([("values","verify_products",system,"api"),("external","external",system,None),
        ("ordinal","ordinal",system,None),("isolation","isolation",system,None),("checkpoint","checkpoint",system,None)])
for name in ["driver.py","ui_support.py","suite.py"]+[v[1]+".py" for v in cases]:
    report["scripts"][name]=sha((code/name).read_bytes())
token=TOKEN.read_text().strip()
assert token
for label,module,python,depend in cases:
    case=args.prefix+"-"+label+"01"
    path=ROOT/case
    cli=[python,"-B","independent/"+module+".py"]
    if depend: cli.append(args.prefix+"-"+depend+"01")
    cli.extend(["--id",case])
    record={"command":cli,"source":case+"/checks.json","status":"not_run"}
    report["evidence"][label]=record
    if not args.collect:
        if depend and report["evidence"][depend]["status"]!="passed":
            record["status"]="blocked_by_"+depend
            continue
        if path.exists():
            record["status"]="refused_existing_output"
            continue
        try:
            response=subprocess.run(cli,env={**os.environ,"PYTHONDONTWRITEBYTECODE":"1",
                "PLAYWRIGHT_BROWSERS_PATH":"/work/browsers"},capture_output=True,timeout=250,text=True)
            record["exit"]=response.returncode
            if response.returncode:
                record["last_message"]=(response.stdout+response.stderr).replace(token,"<hidden>")[-380:]
        except subprocess.TimeoutExpired:
            record["status"]="timeout"
            continue
    if (path/"checks.json").exists():
        content=(path/"checks.json").read_bytes()
        assert token.encode() not in content
        results=json.loads(content)
        assert results["base"]==BASE
        record.update(status=results["status"],sha256=sha(content),steps=len(results["steps"]),
                      issues=results["issues"],engine=results.get("engine"))
        if record.get("exit",0)!=0 and record["status"]=="passed": record["status"]="process_error"
    print(label,record["status"],flush=True)
    (evidence/"manifest.json").write_text(json.dumps(report,ensure_ascii=False,indent=2)+"\n")
report["passed"]=sum(x["status"]=="passed" for x in report["evidence"].values())
report["total"]=len(cases)
result=json.dumps(report,ensure_ascii=False,indent=2)+"\n"
assert token not in result
(evidence/"manifest.json").write_text(result)
print(report["passed"],"/",len(cases))
sys.exit(int(report["passed"]!=len(cases)))
