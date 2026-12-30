"""Create a sanitized, text-only QA snapshot with links to the original and repeat checks."""
from driver import *
import http.client
base=ROOT/'verification'
assert Path.cwd()==ROOT and not any(base.iterdir())
token=TOKEN.read_bytes().strip()
assert token
def put(name,value):
    path=base/name
    assert path.resolve().is_relative_to(base) and not path.exists()
    buf=value if isinstance(value,bytes) else (json.dumps(value,ensure_ascii=False,indent=2,allow_nan=False)+'\n').encode()
    assert token not in buf and b'\0' not in buf and not re.search(rb"data:image/[^;]{1,20};base64,[A-Za-z0-9+/]{80}",buf)
    buf.decode()
    path.parent.mkdir(parents=True,exist_ok=True)
    path.write_bytes(buf)
    return sha(buf)
def read(name):return json.loads(Path(name).read_text())
def raw(name):return put(name,Path(name).read_bytes())
old=read('r282-suite/manifest.json')
prior=read('r282-suite/advanced.json')
assert old['passed']==old['total']==25
assert old['base']==prior['base']==BASE and old['image_id_as_supplied']==os.environ["QA_IMAGE"]
assert len(prior['workflows'])==17
def snapshot(file):
    q=read(file)
    assert q['base']==BASE and q["status"]=="passed",(file,q['status'])
    return dict(path=file,sha256=raw(file),status=q["status"],steps=list(q['steps']))
original={}
for key,value in old['evidence'].items():
    snap=snapshot(value['source'])
    assert snap['sha256']==value['sha256']
    original[key]=snap
advanced={}
for key,v in prior['workflows'].items():
    ff="r282-"+key+("02" if key in ("geo","geodownload") else "01")+"/checks.json"
    current=snapshot(ff)
    current["test_script"]=v["test_script"]
    advanced[key]=current
for name in ["default","defaultsphone","solvershot","solvers","solversphone","fresh","solvervalues"]:
    advanced[name]=snapshot("r282-"+name+"01/checks.json")
new={name:snapshot("r282-"+name+"01/checks.json") for name in ("area","workflow","candidate","buffer","extra")}
history=[]
for f in sorted([*ROOT.glob("r281-*/checks.json"),*ROOT.glob("r282-*/checks.json")]):
    d=read(f)
    if d["status"]=="failed":
        name=str(f.relative_to(ROOT))
        history.append(dict(path=name,sha256=raw(name),case=d["issues"][0]["case"],initial_status=d['status']))
proof={}
server=http.client.HTTPConnection(HOST,PORT,timeout=20)
for f in sorted(Path("/work/v028/rc2/web").glob("*")):
    if not f.is_file():continue
    server.request("GET","/" if f.name=="index.html" else "/"+f.name)
    r=server.getresponse()
    b=r.read()
    assert r.status==200 and sha(b)==sha(f.read_bytes())
    proof[f.name]=sha(b)
scripts={}
for f in sorted(Path("scripts").glob("*.py")):
    if f.stem in ("collect27","suite26rc2","suite26rc3","suite26","suite","keysdiag","trace_ui","audit_maxnet7","feature_runs.rc1","new_ui26.initial","geo_ui","solvers27.initial","defaults27.initial"):continue
    content=f.read_bytes();compile(content,str(f),"exec")
    scripts[f.name]=raw(str(f))
for name in ['input.csv','new.csv','case.json']:raw("choice026/boundary/"+name)
raw("fixtures7/manifest.json")
put('manifest.json',old)
put('advanced.json',dict(cases=advanced,new_cases=new,notes=["solvershot is repeat evidence only, not an additional group."]))
put('raw-advanced.json',Path('r282-suite/advanced.json').read_bytes())
summary=dict(candidate=TAG,base=BASE,image_as_provided=os.environ["QA_IMAGE"],version=read('r282-api01/checks.json')['steps']['authorization']['version'],
                old_groups=48,new_groups=5,passed_groups=53,previous=original,advanced=advanced,added=new,source=proof,scripts=scripts,
                retained_failures=history,
                findings=[
                  "RC1 referenced an undefined p in web/spatial.js areaEntry. RC2 fixes the blocked data page. Cold-start, navigation, example, upload, draft, edit, save, restore and touch paths were rerun against RC2.",
                  "RC2 adds a save/discard prompt on Escape after editing a polygon. The two first attempts stopped on this prompt. Explicitly keeping the edits resolved the harness mismatch. The original numerical and output checks passed after the update.",
                  "The first 25 and following 17+6 distinct regressions retain the previous numerical checks. Cold/hot repetitions are counted as one solver case. The extra five cases cover stage archives, area drafts, shortlist, buffer folds and touch navigation.",
                  "Real headless Chromium with desktop and touch emulation. Not physical hardware or the production service. No screenshots or binary assets included."
                ])
digest=put("index.json",summary)
lines=[sha(f.read_bytes())+"  "+str(f.relative_to(base)) for f in sorted(base.rglob('*')) if f.is_file()]
check=put("SHA256SUMS.txt",("\n".join(lines)+"\n").encode())
print(len(lines)+1,len(history),len(proof),digest,check)
