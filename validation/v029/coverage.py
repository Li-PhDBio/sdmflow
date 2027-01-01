"""Index upstream exported names separately from numerical evidence."""
from pathlib import Path as P
import csv,re,collections,hashlib
base=P('/work/v026/upstream')
dest=P('/work/src/validation/v029')
dest.mkdir(parents=True,exist_ok=True)
def public(folder):
  text=(base/folder/'NAMESPACE').read_text()
  out=collections.defaultdict(set)
  for typ,name in re.findall(r'^(export(?:Methods|Classes)?)\((.+)\)\s*$',text,re.M):
    out[name.strip('"')].add(typ)
  return out
roots={'ENMeval':'2.0.6','biomod2-git':'4.3-4-9'}
deprecated=set(re.findall(r'\\alias\{([^}]+)\}',(base/'biomod2-git/man/biomod2-deprecated.Rd').read_text()))
rows=[]
def index(pkg,entries):
  upstream=public(pkg);seen={}
  for test,status,feature,output,scope in entries:
    names=[k for k in upstream if k not in seen and (test(k) if callable(test) else k in test.split())]
    for name in names:
      assert name not in seen
      seen[name]=(status,feature,output,scope)
  assert set(seen)==set(upstream),(pkg,sorted(set(upstream)-set(seen)))
  for k in sorted(seen):
    rows.append([pkg.replace('-git',''),roots[pkg],k,'+'.join(sorted(upstream[k])),*seen[k]])
  print(pkg,len(upstream),collections.Counter(x[0] for x in seen.values()))
index('biomod2-git',[
(lambda k:k in deprecated,'弃用别名','按新接口查阅','biomod2-deprecated.Rd','不重复统计为独立算法或工作流'),
(lambda k:'exportClasses' in public('biomod2-git')[k],'R 对象类','原生模型、配置或产物','project.json / models.json / catalog.json','使用 Rust 类型及版本化归档，不注册 R S4 类'),
('BIOMOD_FormatingData get_species_data get_formal_data get_eval_data','对应入口','输入核查、发生记录与独立评估','samples.csv / evaluation.csv / excluded_environment.csv','CSV 和支持的 GeoTIFF，不含任意 R 空间类'),
(lambda k:k.startswith('bm_PseudoAbsences') or k=='bm_SampleFactorLevels','对应入口','伪缺失组、水平覆盖与候选优先级','background.csv / pa_table.csv','按点或网格检查采样，掩膜与响应类型按工作流约束'),
(lambda k:k.startswith('bm_CrossValidation') or k=='get_calib_lines','对应入口','分折、三态训练掩码与按折排除','calibration.csv / cv_roles.csv','标准分折、一次留出和仅验证的样本角色分开'),
('bm_SampleBinaryVector','对应入口','二元分层抽样','biomod.sample / calibration.csv','保证两类均可留出，导出逐行布尔角色'),
('bm_BinaryTransformation','对应入口','阈值二值化与过滤','biomod.statistics / transformed.csv 或栅格','匹配阈值和缺失，分载体核验'),
('bm_FindOptimStat bm_CalculateStatAbun bm_CalculateStatBin get_optim_value get_evaluations','对应入口','独立阈值、统计和训练评分','statistics.csv / evaluations.csv / metric_guide.csv','未定义值保留，原包未实现的 AIC 评分不伪造'),
('bm_MakeFormula bm_ModelingOptions get_options bm_Tuning','部分对应','参数预设、GLM 公式与逐步选择、内折搜索','metrics.json / glm_selection / candidates.csv','不解释任意 R 公式或 caret 控制对象，BIC 的两种定义分开'),
('BIOMOD_Modeling bm_RunModel bm_RunModelsLoop','对应入口','单模型与重复拟合','train / validate / catalog.json','按响应类型限制算法，Java Maxent 仅完整版'),
('bm_SRE','对应入口','包络极值、表格和情景投影','sre_limits.csv / current/predictions.csv','独立包络以表格估计分位数，常规训练也可取栅格值'),
('BIOMOD_EnsembleModeling BIOMOD_EnsembleForecasting get_kept_models','部分对应','分组、成员取分、集合、重组与预测栈','ensembles/index.json / members.json / ensemble_outputs.csv','置信限等部分方法为伴随输出，不接受任意权重函数'),
('BIOMOD_Projection get_predictions get_projected_models predict','对应入口','已拟合模型重放与情景批量投影','project / predictions.csv / layers.json','支持表格和 GeoTIFF，不支持所有外部驱动或 R 序列化模型'),
('BIOMOD_RangeSize bm_RangeSize bm_PlotRangeSize','部分对应','当前与未来的二元、有序、连续变化','range.json / range_summary.csv / change.tif','不自动为无序类别建立等级，不从适生区变化推断真实扩散'),
('BIOMOD_LoadModels load_stored_object get_built_models get_formal_model get_scaling_model','对应入口','按模型名或组别查询、下载、重投影','GET /api/runs/{id}/models','原生归档可复用，不加载任意 RData'),
('bm_ModelAnalysis bm_PlotEvalMean bm_PlotEvalBoxplot bm_PlotVarImpBoxplot bm_PlotResponseCurves bm_VariablesImportance get_variables_importance plot','部分对应','按模型分组的图表、曲线与置换诊断','model_analysis.csv / statistics.html / permutation.csv / curves.csv','保留绘图数据，图层组合与 ggplot2 对象接口不同'),
('BIOMOD_Report .transform_model.as.col print show summary','部分对应','工作台、报告与复现信息','report.html / report.md / ODMAP.csv / project.json','不执行 R Markdown，不复刻全部配色和自定义模板'),
('set_new_dirname free','R 对象操作','迁移与内存释放','portable / 容器运行时','归档使用相对路径与哈希，内存由 Rust 管理'),
('zzz_bm','R 内部接口','包初始化','无','不启动 R 包环境')
])
index('ENMeval',[
('ENMevaluation_convert','不支持','旧 R 对象转换','无','不直接读取或转换历史 S4 或 RDS 对象'),
('ENMevaluate','对应入口','独立候选拟合与验证','kind=enmeval / enmeval.json','不接收可执行 R 回调'),
('ENMnulls','对应入口','经验留出组不变的零模型重拟合','null_iterations.csv / null_partitions.csv / nulls.json','保留原包与均值分母两种检验，不支持自定义统计回调'),
('ENMevaluation ENMnull ENMdetails','R 对象类','原生运行对象和模型适配器','project.json / models/ENMxxx.json','不注册 R S4 类'),
(lambda k:k.startswith('get.'),'对应入口','空间、棋盘、随机和留一分区','groups.csv','栅格行列从西北角开始，背景编号 0 表示共享'),
('enm.bioclim enm.maxent.jar enm.maxnet','对应入口','内置模型实现','models/ / coefficients.csv / importance.csv','保留模型家族与输出尺度，Java 需完整版'),
('aic.maxent corrected.var calc.niche.overlap clamp.vars maxnet.predictRaster','对应入口','信息准则、方差、重叠、限幅及投影','results.csv / overlap.csv / current/','按共同掩膜计算重叠，分区限幅保留所有背景'),
('buildRMM eval.rmm','部分对应','模型元数据','rmm.json','使用原包字段含义，不是完整 rangeModelMetadata 对象'),
('parse_lambdas','对应入口','权重文本查看','POST /api/enmeval/lambdas / models/*.features.json','只解析文本，不运行其中的表达式'),
('saveENMevaluation loadENMevaluation','对应入口','原生保存、完整性核验、迁移与重放','artifacts.json / models/ / portable','归档格式不与 RDS 互换'),
(lambda k:k.startswith('evalplot.'),'部分对应','候选比较、分区、环境诊断、响应曲线和零模型','env_similarity.csv / environment_density.csv / curves.csv / MESS*.tif','图表以浏览器与可下载数值呈现，密度核与排版可能不同'),
(lambda k:k.startswith('enm.'),'R 对象操作','参数、适配器和函数槽','Options / Fit / 预测接口','支持内置适配器，不直接调用用户 R 对象槽'),
(lambda k:k.startswith(('eval.','emp.','null.')),'归档读取','参数、样本、模型、分区与得分','project.json / groups.csv / environment.csv / results*.csv / null*.csv','从原生配置和归档读取，不要求载入 R 会话')
])
with (dest/'interfaces.csv').open('w',encoding='utf-8-sig',newline='')as f:
 w=csv.writer(f);w.writerow(['package','version','name','namespace','映射类别','Sdmflow 对应功能','查阅位置','适用边界']);w.writerows(rows)
