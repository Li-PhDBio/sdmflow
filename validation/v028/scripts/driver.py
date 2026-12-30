"""Independent loopback checks. Keep bearer values and service output out of stdout."""
import argparse
import csv
import hashlib
import http.client
import io
import json
import os
import re
import time
from pathlib import Path
from urllib.parse import urlencode

ROOT = Path("/work/spec/028/ui")
PORT=int(os.environ.get("QA_PORT","8380"))
assert 8412 <= PORT <= 8439 and os.environ.get("QA_TAG","").startswith("028-")
TAG=os.environ.get("QA_TAG","qa")
assert re.fullmatch(r"[A-Za-z0-9_-]{1,20}",TAG)
CANDIDATE=TAG if re.fullmatch(r"(?:025|026|027|028)-(?:beta[0-9]*|rc[1-9][0-9]*)",TAG) else f"025-rc{PORT-8379}"
TOKEN=Path("/work/qa-data/access-token") if PORT==8380 else Path("/work/qa-"+CANDIDATE+".token")
HOST = "127.0.0.1"
BASE = f"http://{HOST}:{PORT}"
DEAD = {"completed", "cancelled", "failed"}
STATES = DEAD | {"running", "queued", "cancelling"}
METRICS = "TSS KAPPA AUCroc AUCprg BOYCE POD SR POFD FAR ACCURACY BIAS CSI ETS OR ORSS MPA".split()
MISSING = b"species,response,fold,x\nsp,0,1,0\nsp,0,1,1\nsp,1,2,2\nsp,1,2,3\n"
if not __debug__:
    raise RuntimeError("Enable assertions")


def new_case(kind):
    p = argparse.ArgumentParser()
    p.add_argument("--id", default=TAG + "-" + kind + "-" + time.strftime("%Y%m%d-%H%M%S", time.gmtime()))
    p.add_argument("--smoke", action="store_true")
    p.add_argument("--timeout", default=180, type=int)
    cfg = p.parse_args()
    assert re.fullmatch(r"[A-Za-z0-9_-]{1,63}", cfg.id)
    path = ROOT / cfg.id
    path.mkdir(mode=0o700)
    assert path.resolve().parent == ROOT and not path.is_symlink()
    os.chdir(path)
    for key in ("TMPDIR","HOME","XDG_CONFIG_HOME","XDG_CACHE_HOME","XDG_DATA_HOME","XDG_RUNTIME_DIR"):
        sub = path / key
        sub.mkdir(mode=0o700)
        os.environ[key] = str(sub)
    os.environ["PLAYWRIGHT_BROWSERS_PATH"] = "/work/browsers"
    token = TOKEN.read_text().strip()
    assert len(token) > 0
    return cfg, Audit(cfg.id,token,cfg.timeout)


def read_csv(content):
    return list(csv.DictReader(io.StringIO(content.decode("utf-8-sig"))))


def sha(data):
    return hashlib.sha256(data).hexdigest()


def project_upload(path):
    return dict(observations=path,response="binary",cv="user",models=["GLM"],table_columns=["x"])


class Audit:
    def __init__(self,case,token,timeout):
        self.case, self.token, self.timeout = case,token,timeout
        self.data = dict(case=case, base=BASE, status="running", utc=time.strftime("%Y-%m-%dT%H:%M:%SZ",time.gmtime()), steps={}, calls=[], issues=[])
        self.save()

    def redact(self,data):
        return str(data).replace(self.token,"<hidden>")

    def save(self):
        text = json.dumps(self.data,ensure_ascii=False,indent=2,allow_nan=False)
        clean = self.redact(text)
        Path("pending.json").write_text(clean+"\n",encoding="utf-8")
        Path("pending.json").replace("checks.json")

    def step(self,key,v):
        self.data["steps"][key] = v
        self.save()
        print(key,"PASS",flush=True)

    def test(self,key,fn):
        try:
            result = fn()
            self.step(key,result)
            return result
        except Exception as e:
            import traceback
            frames = traceback.extract_tb(e.__traceback__)
            self.data["issues"].append(dict(case=key,error=type(e).__name__,reason=self.redact(e)[:440],
                where=[f"{Path(f.filename).name}:{f.lineno}" for f in frames[-5:]]))
            self.save()
            print(key,"FAIL",self.redact(e)[:140],flush=True)
            return None

    def finish(self):
        self.data["status"] = "failed" if self.data["issues"] else "passed"
        self.save()
        print(self.case,self.data["status"],len(self.data["issues"]),flush=True)
        return int(bool(self.data["issues"]))

    def request(self,method,path,payload=None,*,error=False,auth=True,raw=False,**query):
        assert path.startswith("/api/") and "?" not in path
        if "path_arg" in query:
            query["path"]=query.pop("path_arg")
        target = path + ("?"+urlencode(query) if query else "")
        headers={}
        if auth:
            headers["Authorization"]="Bearer "+self.token
        if payload is not None:
            if isinstance(payload,bytes):
                headers["Content-Type"]="application/octet-stream"
            else:
                headers["Content-Type"]="application/json"
                payload=json.dumps(payload,ensure_ascii=False).encode()
        client=http.client.HTTPConnection(HOST,PORT,timeout=45)
        try:
            client.request(method,target,body=payload,headers=headers)
            r=client.getresponse()
            data=r.read(100*1024*1024+1)
            assert len(data)<=100*1024*1024
            assert self.token.encode() not in data,"service reflected credential"
            status=r.status
            item=dict(method=method,path=path,status=status,size=len(data))
            self.data["calls"].append(item)
        finally:
            client.close()
        ok=200<=status<300
        if error:
            assert 400<=status<500,(method,path,status)
            obj=json.loads(data)
            assert obj.get("code") and obj.get("message"),"bad diagnostic payload"
            item["code"]=obj["code"]
            obj["http_status"]=status
            return obj
        if not ok:
            raise AssertionError((method,path,status,data.decode("utf-8","replace")[:240]))
        if raw:
            return data
        return json.loads(data)

    def get(self,path,**kw):
        return self.request("GET",path,**kw)

    def submit(self,kind,project,*,source=None,label=None,invalid=False):
        req={"name":self.case+"-"+(label or kind),"kind":kind,"project":project}
        if source is not None:
            req["source"]=source
        row=self.request("POST","/api/runs",req)
        return self.wait(row["id"],kind,invalid)

    def wait(self,rid,kind,invalid=False):
        assert re.fullmatch(r"[A-Za-z0-9_-]+",rid)
        deadline=time.monotonic()+self.timeout
        states=[]
        while time.monotonic()<deadline:
            row=self.get("/api/runs/"+rid)
            assert row["id"]==rid and row["kind"]==kind
            state=row["status"]
            assert state in STATES
            if not states or states[-1]!=state:
                states.append(state)
                self.data.setdefault("tasks",{})[rid]=dict(kind=kind,states=states)
                self.save()
            if state in DEAD:
                assert state==("failed" if invalid else "completed"),(state,row.get("message","")[:220])
                return row
            time.sleep(.4)
        raise TimeoutError((kind,rid))

    def summary(self,rid):
        return self.get("/api/runs/"+rid+"/summary")

    def file(self,rid,name):
        return self.get("/api/runs/"+rid+"/file",raw=True,**{"path_arg":name})
