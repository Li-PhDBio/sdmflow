"""Run the original 42 cases, then the six default/solver cases, serially."""
from driver import *
import subprocess,sys
prefix=sys.argv[1]
assert re.fullmatch("[a-z0-9]{3,14}",prefix)
assert Path.cwd()==ROOT
PY="/usr/bin/python3"
UI="/work/browser-env/bin/python"
env=os.environ.copy()
admin=Path(prefix+"-control")
admin.mkdir(exist_ok=False)
secret=TOKEN.read_text().strip()
def check(label,test,args,exe=UI,touch=False):
    code=subprocess.run([exe,"-B","scripts/"+test+".py",*args],capture_output=True,text=True,
        timeout=950,env=env|{"TOUCH_QA":"1" if touch else "0"})
    output=(code.stdout+"\n"+code.stderr).replace(secret,"<hidden>")
    (admin/(label+".log")).write_text(output)
    print(label,code.returncode,output[-140:] if code.returncode else "",flush=True)
    return code.returncode
out=check("original42","run_advanced",["--prefix",prefix,"--lpd"],PY)
for label,module,touch in [('default','defaults27',False),('defaultsphone','defaults27',True),
             ('fresh','fresh27',False),('solvers','solvers27',False),('solvershot','solvers27',False),
             ('solversphone','solvers27',True)]:
    out+=check(label,module,["--id",prefix+"-"+label+"01"],UI,touch)
out+=check("solvervalues","solver_audit27",[prefix+"-solvers01",prefix+"-solvershot01","--id",prefix+"-solvervalues01"],PY)
print("nonzero",out)
sys.exit(int(bool(out)))
