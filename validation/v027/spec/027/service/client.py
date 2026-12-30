"""Access only the dedicated local QA instance. No secrets in any artifacts."""
import csv,hashlib,http.client,io,json,os,re,time
from pathlib import Path
from urllib.parse import urlencode
from datetime import datetime,timezone
ROOT=Path("/work/spec/027/service")
assert Path.cwd()==ROOT
SOURCE=Path("/work/spec/next/public6_r2")
GRID=Path("/work/public-reference/biomod2/current")
NAMES="GuloGulo ConnochaetesGnou PantheraOnca PteropusGiganteus TenrecEcaudatus VulpesVulpes".split()
MODELS="GLM SRE CTA RF RFd GBM XGBOOST GAM MARS FDA ANN DNN MAXNET MAXENT".split()
LAYERS="bio3 bio4 bio7 bio11 bio12".split()
SEEDS=(42,314,2718)
PROFILE=os.environ.get("BENCH_PROFILE","native")
assert PROFILE in ("native","r")
if PROFILE=="r":
    MODELS=[x for x in MODELS if x not in ("GLM","RF","SRE")]
PORT=8415
SETTINGS=dict(response="binary",cv="user",folds=5,weights="uniform",ridge=0.,formula="simple",interactions=0,sre_quantile=.025,importance_reps=0,workers=2)
def stamp():return datetime.now(timezone.utc).isoformat(timespec="seconds")
def digest(data):return hashlib.sha256(data).hexdigest()
def key():raise RuntimeError("Use the QA replay entry point")
def redact(v):return str(v).replace(key(),"[redacted]")[:500]
def save(file,data):
    path=Path(file)
    buf=json.dumps(data,ensure_ascii=False,allow_nan=False,indent=2)+"\n"
    if key() in buf:raise RuntimeError("Unsafe metadata")
    temp=path.with_suffix('.tmp')
    temp.write_text(buf,encoding='utf8')
    temp.replace(path)
def api(method,endpoint,payload=None,raw=False,**params):
    assert endpoint.startswith("/api/") and "?" not in endpoint
    headers={"Authorization":"Bearer "+key()}
    if payload is not None:
        if isinstance(payload,bytes):headers["Content-Type"]="application/octet-stream"
        else:
            headers["Content-Type"]="application/json"
            payload=json.dumps(payload,allow_nan=False).encode("utf8")
    c=http.client.HTTPConnection("127.0.0.1",PORT,timeout=60)
    try:
        c.request(method,endpoint+("?"+urlencode(params) if params else ""),body=payload,headers=headers)
        q=c.getresponse()
        data=q.read(64*1024*1024+1)
        if not 200<=q.status<300:
            raise RuntimeError(f"{method} {endpoint} HTTP{q.status} "+redact(data.decode("utf8","replace")))
        if len(data)>64*1024*1024 or key().encode() in data:raise RuntimeError("Unsafe readback")
        return data if raw else json.loads(data)
    finally:c.close()
def setup():
    assert api("GET","/api/health")["version"]=="0.27.0"
    if Path("input.json").exists():return json.loads(Path("input.json").read_text())
    meta=api("GET","/api/bootstrap")
    save("defaults.json",dict(version=meta["version"],defaults=meta["defaults"],endpoint=f"loopback:{PORT}"))
    tag='six14-'+str(time.time_ns())
    inventory={}
    for n in LAYERS+NAMES:
        path=GRID/(n+".tif") if n in LAYERS else SOURCE/n/"observations.csv"
        data=path.read_bytes()
        res=api("PUT","/api/upload",data,batch=tag if n in LAYERS else tag+'-'+n,name=path.name)
        inventory[n]=dict(path=res["path"],source=str(path),bytes=len(data),sha256=digest(data))
        save("upload-"+tag+".json",inventory)
    save("input.json",inventory)
    return inventory
def start(species,seed,models=MODELS,settings=None,label='default'):
    manifest=setup()
    cfg=SETTINGS|dict(models=models,seed=seed,observations=manifest[species]['path'],layers=[manifest[v]['path']for v in LAYERS])|(settings or {})
    assert cfg['workers']==2 and cfg['cv']=='user'
    options=json.loads((ROOT/"defaults.json").read_text())["defaults"]["parameters"]
    assert options["maxnet_iterations"]==5000 and options["maxnet_restart"] is True
    cfg["parameters"]=options.copy()
    if PROFILE=="r":
        cfg["reference_options"]=True
        cfg["dnn_recipe"]="cito_matched"
        cfg["parameters"].update(ann_optimizer="nnet",ann_units=6,epochs=300,decay=0.05,maxnet_solver="glmnet")
    folder=ROOT/f"{species}-{seed}-{label}"
    folder.mkdir()
    state=dict(name=species,seed=seed,models=models,label=label,started=stamp(),project=cfg,status="submitted")
    save(folder/'state.json',state)
    try:
        job=api("POST","/api/runs",dict(kind="train",name=f"all14-{species}-{seed}-{label}",project=cfg))
        rid=job['id'];assert re.fullmatch(r"[a-zA-Z0-9_-]+",rid)
        state.update(id=rid,history=[])
        save(folder/'state.json',state)
        print('Submitted',species,seed,label,rid,flush=True)
        return folder
    except Exception as e:
        state.update(status="submit_failed",error=redact(e),ended=stamp());save(folder/'state.json',state)
        raise
def poll(folder,wait=True):
    state=json.loads((folder/'state.json').read_text())
    if 'id' not in state:return state
    deadline=time.monotonic()+1800
    while time.monotonic()<deadline:
        try:row=api("GET","/api/runs/"+state["id"])
        except Exception as e:
            state.setdefault('read_errors',[]).append(dict(time=stamp(),message=redact(e)))
            save(folder/'state.json',state)
            if len(state['read_errors'])>=5:raise
            time.sleep(2);continue
        assert row["id"]==state["id"] and row["kind"]=="train"
        status=row['status']
        if not state['history'] or status!=state['history'][-1]['status']:
            state['history'].append(dict(status=status,time=stamp()))
        state.update(status=status,message=redact(row.get('message','')))
        final=status in ('completed','cancelled','failed','canceled','aborted','interrupted')
        if final:state['ended']=stamp()
        save(folder/'state.json',state)
        if final or not wait:return state
        time.sleep(2.)
    raise TimeoutError("Training still running")
def artifact(state,name):
    return api("GET","/api/runs/"+state["id"]+"/file",raw=True,path=name)
def records(data):
    return list(csv.DictReader(io.StringIO(data.decode('utf-8-sig'))))
