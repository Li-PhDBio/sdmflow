"""Require the complete five-family reference matrix and report separate default failures."""
from collections import Counter
import json
from pathlib import Path
import sys

from check_stoc import FAMILIES, SEEDS, STOCHASTIC, rows

if not __debug__:
    raise RuntimeError("Run without -O")
controlled, default = (Path(p).resolve(strict=True) for p in sys.argv[1:3])
labels = dict(count="计数", abundance="丰度", relative="相对丰度",
              multiclass="多分类", ordinal="有序分类")
cases = {(k, m, str(seed), split) for k, models in FAMILIES.items()
         for m in models.split() for seed in (SEEDS if m in STOCHASTIC else SEEDS[:1])
         for split in ("validation", "calibration")}
assert len(cases) == 148
matrix = rows(controlled / "scores.csv")
assert len(matrix) == 156 and not json.loads((controlled / "failures.json").read_bytes())
native = rows(default / "scores.csv")
unavailable = [r for r in json.loads((default / "failures.json").read_bytes()) if r[-1] in {"reference unavailable",repr(ValueError("reference unavailable"))}]


def key(row):
    return row["family"], row["model"], row["seed"], row["subset"]


profiles = [r for r in matrix if r["mode"] == "profile"]
assert Counter(key(r) for r in profiles) == Counter(cases)
assert Counter(key(r) for r in matrix if r["mode"] == "linear") == Counter(k for k in cases if k[1] == "GLM")
assert all(r["mode"] == "default" for r in native)
missing = [(kind, algo, str(s), split) for kind, algo, _, s, _ in unavailable
           for split in ("validation", "calibration")]
assert Counter([key(r) for r in native] + missing) == Counter(cases)
for r in matrix:
    assert r["passed"] == "True"
    if r["model"] in {"CTA", "GLM"}:
        assert float(r["max_difference"]) <= (0 if r["family"] in ("multiclass", "ordinal") else 1e-6)
    else:
        assert float(r["correlation_or_agreement"]) >= .9
        bound = .05 if r["family"] in ("multiclass", "ordinal") else .10
        assert float(r["relative_rmse_or_accuracy_difference"]) <= bound
        if r["family"] in ("multiclass", "ordinal"):
            assert float(r["macro_f1_difference"]) <= .05

print("| 响应 | 算法 | 参考预设通过数 | 默认模式通过数 | 最低相关或一致率 | 最大误差差异 |")
print("|---|---|---:|---:|---:|---:|")
for kind, models in FAMILIES.items():
    for algo in models.split():
        def take(source):
            return [r for r in source if r["family"] == kind and r["model"] == algo]
        selected = take(profiles)
        defaults = take(native)
        low = min(float(r["correlation_or_agreement"]) for r in selected)
        high = max(float(r["relative_rmse_or_accuracy_difference"]) for r in selected)
        attempted = len(selected)
        missing = attempted - len(defaults)
        ok = sum(r["passed"] == "True" for r in defaults)
        value = f"{ok}/{len(defaults)}" if defaults else "无可比值"
        if missing and defaults:
            value += f"，另缺 {missing} 项"
        unit = " 个百分点" if kind in ("multiclass", "ordinal") else "%"
        print(f"| {labels[kind]} | {algo} | {attempted}/{attempted} | {value} | {low:.5f} | {high*100:.4f}{unit} |")
