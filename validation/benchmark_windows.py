"""Compare fresh child processes, direct process counters, identical data and folds."""
import ctypes as c
import csv
import json
import os
from pathlib import Path
import statistics
import subprocess
import sys
import time
from ctypes import wintypes as w

class Memory(c.Structure):
    _fields_=[('cb',w.DWORD),('faults',w.DWORD)]+[(k,c.c_size_t) for k in
      ('peak','working','peak_paged','paged','peak_nonpaged','nonpaged','pagefile','peak_pagefile')]
class IO(c.Structure):
    _fields_=[(k,c.c_ulonglong) for k in ('r','w','other','read_bytes','write_bytes','other_bytes')]
ps=c.WinDLL("psapi",use_last_error=True)
kernel=c.WinDLL("kernel32",use_last_error=True)
ps.GetProcessMemoryInfo.argtypes=[w.HANDLE,c.POINTER(Memory),w.DWORD]
kernel.GetProcessIoCounters.argtypes=[w.HANDLE,c.POINTER(IO)]
exe,rscript,base,out=[Path(arg).resolve(strict=True) for arg in sys.argv[1:]]
script=Path(__file__).resolve().with_name("reference_run.R")
assert not any(out.iterdir())
config=json.loads((base/"comparison.json").read_bytes())
assert config["ridge"]==0 and config["weights"]=="uniform"
data=[]
for i in range(4):
    order=['Rust','R'] if i%2==0 else ['R','Rust']
    for key in order:
        wd=out/f"{key}{i}"
        wd.mkdir()
        env={**os.environ,"OMP_NUM_THREADS":"1","OPENBLAS_NUM_THREADS":"1","MKL_NUM_THREADS":"1"}
        temp=wd/"scratch"
        temp.mkdir()
        env.update(TEMP=str(temp),TMP=str(temp),TMPDIR=str(temp))
        if key=='R':
            cmd=[str(rscript),'--vanilla',str(script),str(base),str(wd)]
        else:
            cmd=[str(exe),'--project',str(base/"comparison.json"),str(wd/"result")]
            env.update({"PATH":"","R_HOME":"","PYTHONPATH":"","JAVA_HOME":""})
        with (out/f"{key}{i}.log").open("wb") as log:
            t=time.perf_counter()
            p=subprocess.Popen(cmd,cwd=wd,env=env,stdout=log,stderr=subprocess.STDOUT)
            mem=Memory()
            mem.cb=c.sizeof(mem)
            io=IO()
            peak=0
            scratch_peak=0
            sampled=t-.025
            while True:
                handle=w.HANDLE(int(p._handle))
                if ps.GetProcessMemoryInfo(handle,c.byref(mem),c.sizeof(mem)):peak=max(peak,mem.peak)
                if not kernel.GetProcessIoCounters(handle,c.byref(io)):raise c.WinError(c.get_last_error())
                if time.perf_counter()-sampled>=.025:
                    sampled=time.perf_counter()
                    used=0
                    for file in temp.rglob("*"):
                        try:
                            if file.is_file():
                                used+=file.stat().st_size
                        except FileNotFoundError:
                            continue
                    scratch_peak=max(scratch_peak,used)
                if p.poll() is not None:break
                if time.perf_counter()-t>1200:
                    p.kill()
                    p.wait()
                    raise TimeoutError(key)
                time.sleep(.005)
            elapsed=time.perf_counter()-t
        assert p.returncode==0 and peak>0,(key,i,p.returncode,peak)
        target=wd/"future-pred.csv" if key=="R" else wd/"result/future/probability.tif"
        assert target.is_file() and target.stat().st_size>0
        size=sum(file.stat().st_size for file in wd.rglob("*") if file.is_file())
        row=dict(run=i,engine=key,elapsed_s=elapsed,peak_working_set=peak,read_bytes=io.read_bytes,write_bytes=io.write_bytes,disk_at_exit=size,sampled_temp_peak=scratch_peak)
        print(row,flush=True)
        data.append(row)
        with (out/"observations.csv").open("w",newline="") as f:
            writer=csv.DictWriter(f,fieldnames=list(row))
            writer.writeheader()
            writer.writerows(data)
for key in ['R','Rust']:
    print(key,'median after first pass',{m:statistics.median(x[m] for x in data if x["engine"]==key and x["run"]>0) for m in list(data[0])[2:]})
