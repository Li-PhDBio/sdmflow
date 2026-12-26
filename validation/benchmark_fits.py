"""Measure Windows fitting cost and assert identical serial, parallel and resumed outputs."""
import argparse
import csv
import ctypes
from ctypes import wintypes
import hashlib
import json
import os
from pathlib import Path
import subprocess
import time

if not __debug__:
    raise RuntimeError("Run without -O")


class Memory(ctypes.Structure):
    _fields_ = [("cb", wintypes.DWORD), ("faults", wintypes.DWORD)] + [
        (name, ctypes.c_size_t) for name in (
            "peak", "working", "peak_paged", "paged", "peak_nonpaged", "nonpaged", "pagefile", "peak_pagefile")]


class IO(ctypes.Structure):
    _fields_ = [(name, ctypes.c_ulonglong) for name in (
        "reads", "writes", "other", "read_bytes", "write_bytes", "other_bytes")]


ps = ctypes.WinDLL("psapi", use_last_error=True)
kernel = ctypes.WinDLL("kernel32", use_last_error=True)
ps.GetProcessMemoryInfo.argtypes = [wintypes.HANDLE, ctypes.POINTER(Memory), wintypes.DWORD]
kernel.GetProcessIoCounters.argtypes = [wintypes.HANDLE, ctypes.POINTER(IO)]


def digest(file):
    with file.open("rb") as inp:
        return hashlib.file_digest(inp, "sha256").hexdigest()


def measure(exe, cfg, dest, work):
    scratch = work / ("scratch-" + dest.name)
    scratch.mkdir()
    env = {k: os.environ[k] for k in ("SystemRoot", "WINDIR", "COMSPEC") if k in os.environ}
    env.update(PATH="", HOME=str(work), APPDATA=str(work), LOCALAPPDATA=str(work), USERPROFILE=str(work),
               TMP=str(scratch), TEMP=str(scratch), TMPDIR=str(scratch))
    counters = IO()
    mem = Memory()
    mem.cb = ctypes.sizeof(mem)
    peak = temp_peak = 0
    start = time.perf_counter()
    with (work / (dest.name + ".log")).open("wb") as log, subprocess.Popen(
            [exe, "--project", cfg, dest], env=env, cwd=work, stdout=log, stderr=subprocess.STDOUT) as child:
        while True:
            handle = wintypes.HANDLE(int(child._handle))
            if ps.GetProcessMemoryInfo(handle, ctypes.byref(mem), mem.cb):
                peak = max(peak, mem.peak)
            if not kernel.GetProcessIoCounters(handle, ctypes.byref(counters)):
                raise ctypes.WinError(ctypes.get_last_error())
            if child.poll() is not None:
                break
            if time.perf_counter()-start > 1800:
                child.kill()
                child.wait()
                raise TimeoutError(dest)
            try:
                temp_peak = max(temp_peak, sum(p.stat().st_size for p in scratch.rglob("*") if p.is_file()))
            except FileNotFoundError:
                pass
            time.sleep(.01)
        elapsed = time.perf_counter() - start
        if child.returncode or not peak:
            raise RuntimeError((child.returncode, dest))
    return dict(seconds=elapsed, peak_bytes=peak, read_bytes=counters.read_bytes,
                write_bytes=counters.write_bytes, temp_sample_bytes=temp_peak)


def main():
    parser = argparse.ArgumentParser()
    for name in ("exe", "base", "work"):
        parser.add_argument(name, type=lambda x: Path(x).resolve(strict=True))
    parser.add_argument("--workers", type=int, nargs="+", default=[1, 2, 4])
    parser.add_argument("--models", nargs="+", default=["GLM", "RF", "GBM", "DNN", "GLM+SRE+CTA+RF+GBM+DNN"])
    parser.add_argument("--repeats", type=int, default=3)
    parser.add_argument("--legacy", action="store_true")
    parser.add_argument("--sizes", type=int, nargs="+", default=[622, 2488])
    args = parser.parse_args()
    assert args.repeats > 0
    job = args.work / ("fits-" + str(time.time_ns()))
    job.mkdir()
    print(job, flush=True)
    obs = args.base / "observations.csv"
    layers = [args.base / "current" / (v + ".tif") for v in ("bio3", "bio4", "bio7", "bio11", "bio12")]
    original = {p: digest(p) for p in (args.exe, obs, *layers)}
    with obs.open(encoding="utf-8-sig", newline="") as f:
        data = list(csv.DictReader(f))
    assert len(data) == 2488
    writer = None
    with (job / "timings.csv").open("w", newline="", encoding="utf8") as stream:
        for size in args.sizes:
            assert len(data) % size == 0
            subset = data[::len(data)//size]
            source = job / f"sites-{size}.csv"
            with source.open("x", newline="", encoding="utf8") as f:
                w = csv.DictWriter(f, fieldnames=list(data[0]))
                w.writeheader()
                w.writerows(subset)
            for model in args.models:
                algos = model.split("+")
                baseline = None
                for rep in range(args.repeats):
                    workers = [1] if args.legacy else args.workers
                    for jobs in (workers if rep % 2 == 0 else reversed(workers)):
                        root = job / f"{model}-{size}-{rep}-{jobs}"
                        root.mkdir()
                        config = dict(observations=str(source), layers=list(map(str, layers)), response="binary",
                                      cv="user", models=algos, seed=42, weights="uniform", ridge=0, importance_reps=0)
                        if not args.legacy:
                            config["workers"] = jobs
                        path = root / "input.json"
                        path.write_text(json.dumps(config), encoding="utf8")
                        for phase in ("fresh", "cached"):
                            result = root / phase
                            sample = measure(args.exe, path, result, root)
                            audit = json.loads((result / "audit.json").read_bytes())
                            assert audit["n_observations"] == size and audit["status"] == "complete"
                            assert audit["reused_folds"] == (5*len(algos) if phase == "cached" else 0)
                            assert audit["reused_full"] == (len(algos) if phase == "cached" else 0)
                            signatures = {p.relative_to(result).as_posix(): digest(p) for p in result.rglob("*")
                                          if p.is_file() and (p.name in ("models.json", "samples.csv", "metrics.json",
                                              "predictions.csv", "evaluations.csv", "calibration.csv") or p.suffix == ".tif")}
                            assert "models.json" in signatures and "current/probability.tif" in signatures
                            if baseline is None:
                                baseline = signatures
                            assert baseline == signatures, (model, phase, rep, jobs)
                            row = dict(model=model, rows=size, repeat=rep, workers=jobs, phase=phase,
                                       checked=len(signatures), **sample)
                            if writer is None:
                                writer = csv.DictWriter(stream, fieldnames=list(row))
                                writer.writeheader()
                            writer.writerow(row)
                            stream.flush()
                            print(model, size, rep, jobs, phase, round(sample["seconds"], 3),
                                  round(sample["peak_bytes"]/1048576, 1), flush=True)
    assert all(digest(p) == h for p, h in original.items())
    print("PERFORMANCE AND REPLAY VERIFIED")


if __name__ == "__main__":
    main()
