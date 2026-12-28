"""从公开数据重建欧洲冷杉教学工程。只在准备示例时使用 Python，应用不运行本脚本。"""
import argparse
import csv
import hashlib
import json
import math
import shutil
from pathlib import Path
import zipfile

import numpy as np
import rasterio
from rasterio.features import rasterize
from rasterio.transform import from_origin
from rasterio.windows import Window
import shapefile


ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "examples/abies-alba/sources/gbif.csv"
QUERY = "https://api.gbif.org/v1/occurrence/search?datasetKey=857bce66-f762-11e1-a439-00145eb45e9a&taxonKey=2685484&country=AT&hasCoordinate=true&hasGeospatialIssue=false&occurrenceStatus=PRESENT&license=CC0_1_0&basisOfRecord=HUMAN_OBSERVATION&year=1998,2000&limit=300"
CC0 = "https://creativecommons.org/publicdomain/zero/1.0/"
CHELSA = "https://os.zhdk.cloud.switch.ch/chelsav2/GLOBAL/climatologies/1981-2010/bio/CHELSA_bio{}_1981-2010_V.2.1.tif"
NE = "https://naturalearth.s3.amazonaws.com/10m_cultural/ne_10m_admin_1_states_provinces.zip"
WC = "https://geodata.ucdavis.edu/climate/worldclim/2_1/base/wc2.1_2.5m_bio.zip"
LAYERS = {1: ("年平均气温", "°C"), 7: ("气温年较差", "°C"), 12: ("年降水量", "mm")}
NODATA = -9999


def digest(path):
    with path.open("rb") as handle:
        return hashlib.file_digest(handle, "sha256").hexdigest()


def build(data, target, worldclim=False, template=None):
    # 固定快照，不追踪 GBIF 后续修订。查询链接和记录号供逐条核查。
    if digest(SOURCE) != "d3b3bccf555cfb138ce1d774c3baefefc6ea430bc22a8ccdb81e280bac5d9f61":
        raise ValueError("GBIF 快照内容或行尾已改变")
    if template and not worldclim:
        raise ValueError("模板仅适用于 WorldClim")
    if worldclim and target.resolve().is_relative_to(ROOT):
        raise ValueError("WorldClim 仅供本地使用，请选择仓库外的独立目录")
    with SOURCE.open(encoding="utf-8", newline="") as f:
        raw = list(csv.DictReader(f))
    if len(raw) != 1466 or len({row["gbifID"] for row in raw}) != len(raw):
        raise ValueError("快照记录数不符")
    nefile = data / "ne_10m_admin_1_states_provinces.zip"
    with shapefile.Reader(str(nefile)) as reader:
        region, = [s.shape.__geo_interface__ for s in reader.iterShapeRecords()
                   if s.record["iso_3166_2"] == "AT-4"]
    with zipfile.ZipFile(nefile) as archive:
        version = archive.read("ne_10m_admin_1_states_provinces.VERSION.txt").decode().strip()
    step = 24 if worldclim else 60
    width, height = 5 * step // 2, 2 * step
    grid = from_origin(12.5, 49, 1 / step, 1 / step)
    mask = rasterize([region], out_shape=(height, width), transform=grid,
                     all_touched=False, dtype="uint8").astype(bool)
    boundary_mask = mask.copy()
    climate = "WorldClim 2.1" if worldclim else "CHELSA 2.1"
    period = "1970–2000" if worldclim else "1981–2010"
    resolution = "2.5 角分" if worldclim else "1 角分"
    source_info, values = {}, {}
    if worldclim:
        wc = data / "wc2.1_2.5m_bio.zip"
        wc_digest = digest(wc)
    for number, (label, unit) in LAYERS.items():
        if worldclim:
            url = WC
            src = f"zip://{wc.as_posix()}!wc2.1_2.5m_bio_{number}.tif"
            factor, sha = 1, wc_digest
        else:
            url = CHELSA.format(number)
            src = data / f"CHELSA_bio{number}.tif"
            factor, sha = 2, digest(src)
        with rasterio.open(src) as layer:
            cell = 1 / (step * factor)
            if (layer.crs.to_epsg() != 4326 or layer.count != 1 or
                    not np.allclose(tuple(layer.transform)[:2], [cell, 0]) or
                    not np.allclose(tuple(layer.transform)[3:5], [0, -cell])):
                raise ValueError(f"图层格式或分辨率错误 {src}")
            x, y = (~layer.transform) * (12.5, 49)
            # 最近的源网格边界，按目标格内源像元中心分组。
            if max(abs(x-round(x)), abs(y-round(y))) > .05:
                raise ValueError("源网格未对齐")
            window = Window(round(x), round(y), width*factor, height*factor)
            cells = layer.read(1, window=window, masked=True).astype("float64")
            if not worldclim:
                cells = np.ma.masked_where((cells == 0) | (cells == 65535), cells)
            cells = cells.filled(np.nan) * layer.scales[0] + layer.offsets[0]
            arr = cells.reshape(height, factor, width, factor).mean(axis=(1, 3))
            mask &= np.isfinite(arr)
            name = f"bio{number:02}.tif"
            values[name] = arr
            source_info[name] = dict(variable=label, unit=unit, url=url, sha256=sha,
                                     scale=layer.scales[0], offset=layer.offsets[0],
                                     source_window=[round(x), round(y), width*factor, height*factor])
    records = {}
    bad_precision = outside = 0
    for r in raw:
        precision = float(r["coordinateUncertaintyInMeters"])
        if not 0 < precision <= 1000:
            bad_precision += 1
            continue
        col = math.floor((float(r["longitude"])-12.5)*step)
        row = math.floor((49-float(r["latitude"]))*step)
        if not (0 <= col < width and 0 <= row < height and mask[row, col]):
            outside += 1
            continue
        key = (row, col)
        candidate = (precision, int(r["gbifID"]))
        if key not in records or candidate < records[key][0]:
            records[key] = (candidate, r)
    counts = dict(total=len(raw), excluded_precision=bad_precision, excluded_extent=outside,
                  duplicate_cells=len(raw)-bad_precision-outside-len(records),
                  retained=len(records), available_cells=int(mask.sum()))
    if not 50 <= len(records) < mask.sum()//2:
        raise ValueError(counts)
    target.mkdir(parents=True, exist_ok=False)
    (target/"sources").mkdir()
    (target/"climate").mkdir()
    shutil.copyfile(SOURCE, target/"sources/gbif.csv")
    for name, arr in values.items():
        with rasterio.open(target/"climate"/name, "w", driver="GTiff", width=width, height=height,
                           count=1, dtype="float32", crs="EPSG:4326", transform=grid,
                           nodata=NODATA, compress="deflate", predictor=1) as out:
            out.write(np.where(mask, arr, NODATA).astype("float32"), 1)
        source_info[name]["min"] = float(arr[mask].min())
        source_info[name]["max"] = float(arr[mask].max())
    with (target/"observations.csv").open("x", encoding="utf-8", newline="") as f:
        w = csv.writer(f, lineterminator="\n")
        w.writerow(["species", "longitude", "latitude", "gbifID", "year", "coordinateUncertaintyInMeters"])
        for key in sorted(records):
            r = records[key][1]
            w.writerow(["Abies alba", r["longitude"], r["latitude"], r["gbifID"], r["year"],
                        r["coordinateUncertaintyInMeters"]])
    citation = ("Fick & Hijmans (2017), https://doi.org/10.1002/joc.5086" if worldclim
                else "Brun et al. (2022), https://doi.org/10.16904/envidat.332")
    boundary = f"Natural Earth v{version} · Admin 1, 1:10m · Oberösterreich (AT-4)"
    background = 400 if worldclim else 1000
    project = dict(observations="observations.csv", layers=["climate/"+key for key in values],
                   models=["GLM", "SRE"], response="presence", weights="balanced",
                   pseudo_absence="random", background=background, cv="kfold", folds=5,
                   seed=42, workers=1, importance_reps=3, ensemble="EMmean",
                   odmap={1: f"欧洲冷杉 Abies alba · 上奥地利州 · {climate} 教学示例",
                          5: "学习出现点与背景建模、交叉验证和当前环境投影。仅供演示，不用于生态决策。",
                          8: "奥地利，上奥地利州", 9: "12.5–15°E，47–49°N，按州界像元中心裁剪",
                          10: resolution, 11: "1998–2000", 13: boundary,
                          25: "GBIF 数据集 DOI 10.15468/ynjblx，原始记录号见 observations.csv 中的 gbifID",
                          27: "GBIF speciesKey 2685484", 29: "Biologiezentrum Linz Oberoesterreich, ZOBODAT (2024), GBIF, CC0 1.0, https://doi.org/10.15468/ynjblx",
                          30: "排除定位不确定性大于 1000 m 的记录，州内每格保留不确定性最小的一条，同值取最小 gbifID。",
                          37: "观测区域集中，背景点不表示调查确认的缺失。", 42: climate+" · "+citation,
                          46: period, 47: "多年气候平均", 59: "BIO1 年平均气温、BIO7 气温年较差、BIO12 年降水量。",
                          69: "随机分折用于演示，空间自相关可能使折外表现偏高。"})
    sources = dict(retrieved="2026-12-28", species="Abies alba Mill.", speciesKey=2685484,
                   dataset="ZOBODAT", dataset_doi="10.15468/ynjblx",
                   occurrence_query=QUERY, offsets=list(range(0,1466,300)), occurrence_license=CC0,
                   counts=counts, region=boundary, boundary_url=NE, boundary_sha256=digest(nefile),
                   climate=climate, period=period, climate_citation=citation,
                   climate_license="https://worldclim.org/about.html" if worldclim else CC0,
                   layers=source_info, width=width, height=height, epsg=4326, resolution=resolution,
                   transform=list(grid)[:6], nodata=NODATA)
    for path, body in [("project.json", project), ("sources/provenance.json", sources)]:
        (target/path).write_text(json.dumps(body, ensure_ascii=False, indent=2)+"\n", encoding="utf8", newline="\n")
    guide = f"""# 欧洲冷杉 · 上奥地利州

这是一份可以重新计算的入门工程。它使用真实的物种记录和历史气候数据。打开 project.json，保持文件夹结构不变。此工程不包含预先写好的模型和成绩。

## 先跑一次

1. 在“工程数据”点击“预览记录”，检查物种、经纬度和 gbifID。输入为 {len(records)} 个出现点，未提供实测缺失。
2. 打开“采样核查”，点击“仅核查并导出分折”。预期得到 {len(records)} 个出现点、{background} 个随机背景点和 5 折。背景点是用来描述可用环境的位置。
3. 打开“模型设置”，保留 GLM、SRE 和手动参数。随机种子 42，类别平衡权重，重要性置换 3 次。点击“开始建模 / 续跑”。
4. 在“结果与报告”里打开“查看地图”。切换 GLM、SRE 和 probability 图层，滚轮放大，悬停读取像元值。灰色为无数据。当前输入仅含一个历史气候时期，没有未来变化图。
5. 查看离线报告和分组统计。先比较验证折的 AUCroc 和 TSS，再查看变量重要性。全数据拟合分数只能描述拟合情况。

## 练习

另存工程，固定种子与分折，仅改变算法，再运行一次。对照两次输出目录下的 samples.csv、metrics.json 和 current/probability.tif。使用当前目录的原始副本可随时恢复初始设置。

## 数据与限制

- 观测来自 GBIF 收录的 ZOBODAT，Abies alba Mill.，speciesKey 2685484，奥地利，1998–2000 年。仅取 CC0 人工观测和有效坐标。共 {counts['total']} 条，剔除 {bad_precision} 条定位不确定性超过 1000 m 的记录、{outside} 条落在无效格网内的记录，再去除 {counts['duplicate_cells']} 条同格重复。每格保留定位不确定性最小的记录，同值取较小的 gbifID。原始点位未移动。
- sources/gbif.csv 是查询结果的五列快照。逐条记录可在 https://www.gbif.org/occurrence/ 后接 gbifID 查询。来源为 Biologiezentrum Linz Oberoesterreich (2024), ZOBODAT, https://doi.org/10.15468/ynjblx 。这是数据集 DOI。快照由公开检索接口分页获取，未单独申请下载 DOI。
- {boundary}，按像元中心裁剪。网格为 WGS84，{resolution}，{width} × {height}，有效像元 {int(mask.sum())} 个。边界来源为 Natural Earth 公共领域数据。
- {climate}，{period}，BIO1 年平均气温、BIO7 气温年较差、BIO12 年降水量。温度单位为摄氏度，降水量单位为毫米。{citation}。
- {"WorldClim 副本仅供本地非商业学习，未经许可请勿再分发。https://worldclim.org/about.html" if worldclim else "CHELSA 采用 CC0 1.0。按文件元数据还原数值，取每个 2 × 2 原始像元块的平均值。https://www.chelsa-climate.org/datasets/chelsa_bioclim"}
- sources/provenance.json 记录检索条件、日期、来源校验值与转换信息。SHA256SUMS 供核对初始输入使用。
- 采样空间不均匀，相邻记录可能分到不同折。随机交叉验证成绩可能偏高。图层值仅表示这组输入下模型的相对适生性，不表示真实出现概率。不可据此判断实际分布范围或未来变化。
"""
    (target/"README.md").write_text(guide, encoding="utf8", newline="\n")
    paths = sorted(p for p in target.rglob("*") if p.is_file())
    manifest = "".join(f"{digest(p)}  {p.relative_to(target).as_posix()}\n" for p in paths)
    (target/"SHA256SUMS").write_text(manifest, encoding="utf8", newline="\n")
    if template:
        # 仅打包 CC0 点位、公共领域州界及输入校验信息，禁止复制 WorldClim 栅格。
        if not np.array_equal(boundary_mask, mask):
            raise ValueError("州界内存在无效值")
        template.mkdir(parents=True, exist_ok=False)
        for name in ("README.md", "observations.csv", "project.json"):
            shutil.copyfile(target/name, template/name)
        with zipfile.ZipFile(wc) as archive:
            for number in LAYERS:
                item = sources["layers"][f"bio{number:02}.tif"]
                item.pop("min")
                item.pop("max")
                with archive.open(f"wc2.1_2.5m_bio_{number}.tif") as raw_tiff:
                    item["file_sha256"] = hashlib.file_digest(raw_tiff, "sha256").hexdigest()
        (template/"provenance.json").write_text(json.dumps(sources, ensure_ascii=False, indent=2)+"\n",
                                               encoding="utf8", newline="\n")
        with (template/"boundary.txt").open("w", encoding="ascii", newline="\n") as f:
            np.savetxt(f, boundary_mask, fmt="%d", delimiter="")
    print(climate, counts)
    return project, sources


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("inputs", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--worldclim", action="store_true", help="只生成本地自用的 WorldClim 副本")
    parser.add_argument("--template", type=Path, help="另存无气候栅格的导入模板")
    args = parser.parse_args()
    build(args.inputs.resolve(), args.output.resolve(), args.worldclim, args.template)
