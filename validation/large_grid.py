"""Time an offline forecast using an existing GLM/SRE model and upsampled inputs."""
import ctypes as c
from ctypes import wintypes as w
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import time

if not __debug__:
    raise RuntimeError("Validation requires assertions")
exe, model, work = (Path(p).resolve(strict=True) for p in sys.argv[1:])
inputs = sorted((work / "inputs").glob("*.tif"))
destination = work / "projection"
assert len(inputs) == 5 and not destination.exists()
files = [exe, model / "models.json", model / "project.json", *inputs]


def hashes():
    result = {}
    for item in files:
        with item.open("rb") as stream:
            result[item.name] = hashlib.file_digest(stream, "sha256").hexdigest()
    return result


class Memory(c.Structure):
    _fields_ = [("cb", w.DWORD), ("faults", w.DWORD)] + [
        (key, c.c_size_t) for key in
        ("peak", "current", "peakPaged", "paged", "peakNonpaged", "nonpaged", "pagefile", "peakPagefile")]


ps = c.WinDLL("psapi", use_last_error=True)
ps.GetProcessMemoryInfo.argtypes = [w.HANDLE, c.POINTER(Memory), w.DWORD]
state = hashes()
env = {k: os.environ[k] for k in ("WINDIR", "SystemRoot", "COMSPEC", "TEMP", "TMP") if k in os.environ}
env.update(PATH="", HOME=str(work), USERPROFILE=str(work), LOCALAPPDATA=str(work), APPDATA=str(work))
start = time.perf_counter()
peak = 0
with subprocess.Popen([exe, "--forecast", model, destination, *inputs], cwd=work, env=env) as app:
    data = Memory()
    data.cb = c.sizeof(data)
    while True:
        if ps.GetProcessMemoryInfo(w.HANDLE(int(app._handle)), c.byref(data), data.cb):
            peak = max(peak, data.peak)
        if app.poll() is not None:
            break
        time.sleep(.01)
    if app.returncode:
        raise RuntimeError(f"Forecast failed with exit code {app.returncode}")
elapsed = time.perf_counter() - start
assert peak > 0 and hashes() == state
stats = json.loads((destination / "current" / "layers.json").read_bytes())
report = dict(source_sha256=state, seconds=elapsed, peak_working_set=peak,
              valid_pixels=stats["valid_pixels"], output_layers=len(stats["outputs"]),
              bytes_written_to_output=sum(p.stat().st_size for p in destination.rglob("*") if p.is_file()))
(work / "measurement.json").write_text(json.dumps(report, indent=2), encoding="utf8")
print({k: v for k, v in report.items() if k != "source_sha256"})
