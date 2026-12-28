"""按固定版本上游 Rd/NAMESPACE 核对 0.22 审计的参数清单，缺项或重复即报错。"""
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[1]
# 按工作流用途归类。单一参数横跨多个功能时采用覆盖较低的等级。
ROWS = {
    "BIOMOD_FormatingData": (
        "resp.name data.type PA.nb.rep PA.nb.absences PA.dist.min PA.dist.max PA.sre.quant seed.val filter.raster",
        "resp.var resp.xy expl.var dir.name eval.resp.var eval.resp.xy eval.expl.var PA.strategy PA.fact.aggr PA.user.table",
        "na.rm", "", "project.rs / background.rs。表格与栅格，外部集须同变量，缺失策略不能逐项目切换。"),
    "BIOMOD_Modeling": (
        "models.pa CV.nb.rep CV.perc CV.k CV.balance CV.strat var.import weights seed.val",
        "bm.format models CV.strategy CV.env.var CV.user.table OPT.strategy OPT.user.val OPT.user.base prevalence scale.models nb.cpu do.progress",
        "modeling.id CV.do.full.models metric.eval", "OPT.user",
        "training.rs / splits.rs。固定追加全数据拟合，指标按响应固定。无自选指标子集。"),
    "BIOMOD_Projection": (
        "proj.name","bm.mod new.env metric.binary metric.filter build.clamping.mask",
        "new.env.xy models.chosen nb.cpu seed.val","...",
        "project.rs / table.rs。主投影一次输出整套成员，不能从已拟合单模型中独立点选任意子集或多阈值。"),
    "BIOMOD_EnsembleModeling": (
        "em.by EMci.alpha","bm.mod models.chosen em.algo metric.select metric.select.thresh metric.select.table metric.select.dataset EMwmean.decay do.progress",
        "metric.eval var.import nb.cpu seed.val","",
        "blends.rs。显式分组仅单规则，基础折外分数不能代替筛选后的组评分。无分组置换重要性。"),
    "BIOMOD_EnsembleForecasting": (
        "","bm.em proj.name new.env models.chosen metric.binary metric.filter",
        "bm.proj new.env.xy na.rm nb.cpu","...",
        "forecast / reassemble。使用模型和新环境重算，尚无从既存单模型投影栈直接聚合的入口。"),
    "BIOMOD_RangeSize": (
        "","proj.current proj.future","models.chosen metric.binary","",
        "project.rs / evaluation.rs。同网格二元及有序情景。尚无按多阈值对既有投影独立批量配对。"),
    "BIOMOD_Report": (
        "","bm.out params.ODMAP","strategy params.color","",
        "diagnostics.rs / figures.rs。提供原生报告及研究字段，模板策略和自定义色板未开放。"),
    "bm_Tuning": (
        "","model bm.options bm.format calib.lines metric.eval weights params.train",
        "do.formula do.stepAIC metric.AIC","tuning.fun ctrl.train",
        "training.rs。每种算法一次搜索一维，不能联合搜索或在内部折中筛公式。"),
    "bm_ModelAnalysis": (
        "","bm.mod do.plot","models.chosen color.by","",
        "diagnostics.rs / statistics.rs。逐行残差与固定图，不支持按任意单模型和颜色重新生成。"),
    "bm_ModelingOptions": (
        "data.type","models strategy user.val user.base bm.format calib.lines","","",
        "project.rs / settings.rs。可查看逐折最终参数，不支持完整的逐 PA、逐折覆盖体系。"),
    "bm_PlotResponseCurves": (
        "do.bivariate","bm.out fixed.var do.plot do.progress","models.chosen new.env show.variables","...",
        "figures.rs。固定训练数据和网格，不支持交互选择一组模型、变量和新环境。"),
    "bm_PlotEvalMean": (
        "","bm.out metric.eval dataset group.by do.plot","","...","statistics.rs。七种分组，部分有独立数值对照。"),
    "bm_PlotEvalBoxplot": (
        "","bm.out dataset group.by do.plot","","...","statistics.rs。图表组合固定，源数值可导出。"),
    "bm_PlotVarImpBoxplot": (
        "","bm.out group.by do.plot","","...","statistics.rs。单模型分组，缺筛选后集成的重要性。"),
    "bm_PlotRangeSize": (
        "","bm.range do.count do.perc do.maps do.plot","do.mean","","范围统计和固定图。尚无跨投影集合自选均值图。"),
    "bm_VariablesImportance": (
        "nb.rep seed.val","bm.model expl.var do.progress","variables method","temp.workdir",
        "statistics.rs。按列置换，未提供自选变量子集、任意替代数据或方法。"),
    "bm_CrossValidation": (
        "nb.rep perc k balance strat seed.val","bm.format strategy env.var user.table","do.full.models","...",
        "splits.rs / partitions.rs。训练掩码、空间和环境分折各有边界。"),
    "bm_PseudoAbsences": (
        "nb.rep nb.absences sre.quant dist.min dist.max seed.val","resp.var expl.var strategy fact.aggr user.table","","...",
        "background.rs。支持随机、距离、包络及用户指定，表格和栅格限制不同。"),
    "BIOMOD_LoadModels": (
        "","bm.out full.name PA run algo merged.by.PA merged.by.run merged.by.algo filtered.by","","",
        "archive.rs / blends.rs。可按结果目录重载或按编号重组，缺统一查询单模型及集成的接口。"),
    "bm_BinaryTransformation": (
        "threshold","data do.filtering","","","evaluation.rs。阈值及过滤集成于投影，缺独立变换入口。"),
    "bm_FindOptimStat": (
        "","metric.eval obs fit threshold","nb.thresh boyce.bg.env mpa.perc k","misc",
        "evaluation.rs。优化扫描有固定步数，若干指标参数不能独立传入。"),
    "bm_RangeSize": (
        "","proj.current proj.future ordinal","","","evaluation.rs。仅嵌入场景对比，未覆盖任意矩阵与组合。"),
    "bm_MakeFormula": (
        "interaction.level","resp.name expl.var type","k","","design.rs。支持主公式和交互深度，不解析 R 公式。"),
    "bm_SampleBinaryVector": (
        "ratio seedval","obs","","as.logical","sampling.rs。结果写出分折掩码。"),
    "bm_SampleFactorLevels": (
        "","expl.var mask.out mask.in","","","background.rs。覆盖稀有水平和多层优先顺序，掩膜组合未穷举。"),
    "bm_SRE": (
        "quant","resp.var expl.var new.env","do.extrem","","models.rs。支持训练与预测，不提供独立极值返回开关。"),
}
def render(ref):
    names = re.findall(r"^export(?:Methods|Classes)?\((.*?)\)", (ref/"NAMESPACE").read_text(), re.M)
    doc = (ROOT/"docs/biomod2-interfaces.md").read_text()
    missing = set(names) - set(re.findall(r"\x60([^\x60\n]+)\x60", doc))
    if missing or len(set(names)) != 114:
        raise ValueError((missing, len(set(names))))
    totals = [0]*4
    lines = []
    for name, row in ROWS.items():
        rd = (ref/f"man/{name}.Rd").read_text().split("\\arguments{")[-1].split("\n}")[0]
        args = [x.replace("\\ldots","...") for x in re.findall(r"^\\item\{(.*?)\}", rd, re.M)]
        keys = [k for field in row[:4] for k in field.split()]
        if not args or sorted(keys) != sorted(args):
            raise ValueError((name, set(args)^set(keys), len(args), len(keys)))
        fields = []
        for i, value in enumerate(row[:4]):
            totals[i] += len(value.split())
            fields.append("、".join(f"\x60{x}\x60" for x in value.split()) or "—")
        link = "https://github.com/biomodhub/biomod2/blob/47ce9f2d88b6c392a34381ed2dbed3cec79f86a6/man/"
        lines.append("| ["+name+"]("+link+name+".Rd) | "+" | ".join(fields+[row[4]])+" |")
    text = f"""# Sdmflow 0.22.0 参数覆盖审计

冻结于 v0.22.0。以 [biomod2 4.3-4-9](https://github.com/biomodhub/biomod2/tree/47ce9f2d88b6c392a34381ed2dbed3cec79f86a6) 的 Rd 参数表核对 {len(ROWS)} 个工作流入口，合计 {sum(totals)} 个参数位置。相同参数出现在不同入口分别计数。另核对 [114 个导出名称](biomod2-interfaces.md)，包括方法、类和弃用项。附表由 [audit_interfaces.py](../validation/audit_interfaces.py) 校验名称与参数是否漏列或重复。分类依据是人工源码审计，脚本不验证语义。

- **有对应能力** {totals[0]} 项。用户能表达主要意图，不承诺默认值、数值或所有组合相同。
- **部分对应** {totals[1]} 项。存在限制、固定策略或覆盖证据不足。
- **缺入口** {totals[2]} 项。该入口缺少相应控制或计算，其他流程可能有相似能力。
- **宿主差异** {totals[3]} 项。包括 R 对象、任意外部调参器和扩展参数容器。其背后的有用控制仍须逐项评估，不能全部算作已完成。

统计不代表功能完成率。独立软件的目标、失败案例和验收计划见 [审计结论](audit-0.22.md)。

| 参考入口 | 有对应能力 | 部分对应 | 缺入口 | 宿主差异 | 代码与边界 |
|---|---|---|---|---|---|
"""
    return text + "\n".join(lines) + "\n"

if __name__=="__main__":
    doc=ROOT/"docs/biomod2-parameters-0.22.md"
    expected=render(Path(sys.argv[1]))
    if "--write" in sys.argv[2:]:
        doc.write_text(expected, encoding="utf8")
    elif doc.read_text()!=expected:
        raise SystemExit("参数审计文件与上游清单不一致")
    print(expected.splitlines()[2])
