"""Retain identifiers and verified byte positions; do not redistribute upstream source excerpts."""
from pathlib import Path
import csv,hashlib,json
root=Path('/work/v026')
rea=root/'rea'
out=root/'audit'/'methods'
out.mkdir(parents=True,exist_ok=True)
tasks=json.loads((rea/'index.json').read_text())+json.loads((rea/'extra.json').read_text())+json.loads((rea/'jar.json').read_text())
def sha(b):return hashlib.sha256(b).hexdigest()
index={}
records=[]
for t in tasks:
 d=(rea/(t['key']+'.json')).read_bytes()
 assert t['exit']==0 and sha(d)==t['sha256']
 item=json.loads(d)
 index[t['key']]=(t,item)
 sid=item.get("evidence_id") or item.get('manifest',{}).get('manifest_id')
 assert sid
 records.append([t['key'],t['operation'],sid,sha(d)])
def write(name,head,rows):
 with (out/name).open('w',encoding='utf-8-sig',newline='') as fh:
  w=csv.writer(fh);w.writerow(head);w.writerows(rows)
write('operations.csv',['key','rea_operation','identifier','result_sha256'],records)
methods=[
('M01','biomod2-git-BIOMOD_EnsembleModeling',507,'cutoff','逐成员检索评价指标对应的训练截断值','project/blends.rs','记录统一值与逐成员值'),
('M02','biomod2-git-biomod2_classes_5',607,'rowMeans','成员二值化后，取等权投票均值','project.rs','诊断投票按训练截断值重放'),
('M03','biomod2-git-BIOMOD_EnsembleModeling',565,'digits = 3','归一化权重保留三位小数','selection.rs','保留精确权重与三位权重两套值'),
('M04','biomod2-git-BIOMOD_EnsembleForecasting',465,'cutoff','按投影模型顺序查找阈值','project/projection/contrast.rs','逐场景区分概率误差与分类改变'),
('M05','maxnet-maxnet.formula',11,'lqh','样本量影响默认特征组合','entropy.rs','按候选特征集建模并保留设置'),
('M06','maxnet-maxnet',17,'regmult','特征惩罚受正则化倍数调整','entropy.rs','显式调节正则化'),
('M07','maxnet-predict.maxnet',22,'logistic','输出变换依赖训练熵与线性项','entropy.rs','归档并重放预测参数'),
('M08','ENMeval-utilities',256,'AICc','似然与参数个数进入小样本修正','model_choice.rs','显式训练背景域，分母不足时缺失'),
('M09','ENMeval-tune.enm',122,'or.mtp','验证预测严格低于训练最小值的比例','model_choice.rs','不把阈值相等计作遗漏'),
('M10','ENMeval-tune.enm',125,'or.10p','验证预测严格低于训练十分位值的比例','model_choice.rs','按内折审核遗漏率'),
('M11','SDMtune-varSel',190,'stats::cor','变量相关矩阵是筛选依据之一','screen.rs','实现训练集 Pearson 和迭代 VIF，不复刻逐变量重训'),
('M12','SDMtune-varSel',217,'varImp','参考工具亦使用置换重要性','project/screening.rs','本版只保留保护列和统计筛选，不按重要性删列'),
('M13','SDMtune-aicc',91,'raw_sum','出现记录似然使用归一化强度','model_choice.rs','训练背景不等同全栅格'),
('M14','blockCV-cv_spatial_autocor',210,'median','汇总多变量变程的中位数','geometry_variogram.rs','里程单位和拟合口径独立列明'),
('M15','blockCV-cv_spatial',203,'user_blocks','可输入自定义空间块','project/spatial_cv.rs','按公里网格或显式分组划分'),
('M16','blockCV-cv_buffer',117,'st_distance','点距决定缓冲排除','project/spatial_cv.rs','校验折间缓冲距离'),
('M17','flexsdm-calib_area',188,'terra::buffer','从发生点向外构建缓冲区','geography/area.rs','球面距离加有效像元约束'),
('M18','flexsdm-calib_area',192,'bmcp','凸包及带缓冲凸包','geometry.rs','局部连续经度平面及边界约束'),
('M19','flexsdm-occfilt_env',215,'nbins','逐环境维度构造分箱','project/environment.rs','使用预设原点和物理宽度，保留组合首条记录'),
('M20','flexsdm-sample_background',442,'rbias','以调查强度栅格抽取背景','project/background/bias.rs','加权无放回，禁止混入预测量'),
('M21','CAST-trainDI',235,'quantile','由训练不相似度上四分位与四分位距确定界限','aoa.rs','训练折隔离，抽样只近似点对均距'),
('M22','CAST-aoa',525,'knnDI <','严格小于距离阈值的邻点计数','project/applicability.rs','本版含边界，差异写入 aoa.json'),
('M23','wallace-lfx-draw-bindings',184,'polygon','绘图回调按几何类型区分交互','web/sketch.js','浏览器草稿、撤销及掩膜确认'),
]
verified=[]
for key,k,num,token,idea,dest,note in methods:
 t,ev=index[k]
 f=Path(t['path'][0]);raw=f.read_bytes()
 hits=[x for x in ev['normalized_result']['strings'] if token in x['value'] and raw[:x['offset']].count(b'\n')+1==num]
 if not hits: print('NO MATCH',key,num,k,raw.splitlines()[num-1][:60]);continue
 x=hits[0];i=x['offset'];n=x['byte_length'];assert raw[i:i+n].decode('utf-8')==x['value']
 code=next((p for p in [Path('/work/src')/dest,Path('/work/src/crates/sdmflow-desktop/src')/dest,Path('/work/src/crates/sdmflow-engine/src')/dest] if p.exists()),None)
 if not code:print('CHECK DEST',dest);continue
 verified.append([key,str(f.relative_to(root/'upstream')),num,i,n,sha(raw[i:i+n]),sha(raw),ev['evidence_id'],idea,str(code.relative_to('/work/src')),note])
write('method-evidence.csv',['id','upstream','line_1based','offset_0based','byte_length','span_sha256','source_sha256','evidence_id','observed','implementation','boundary'],verified)
print(len(records),'REA records',len(verified),'verified anchors')
assert len(verified)==len(methods)

symbols=[]
for part,symbol in [('Project','doClamp'),('Project','lambdaFile'),('Project','entropy'),('FeaturedSpace','features'),('Runner','addSamplesToFeatures'),('Sequential','convergenceTestFrequency')]:
 key='Maxent344-'+part
 t,ev=index[key]
 raw=Path(t['path'][0]).read_bytes()
 x=next(i for i in ev['normalized_result']['strings'] if i['value'].strip()==symbol)
 pos=x['offset'];length=x['byte_length']
 assert raw[pos:pos+length].decode('utf-8')==x['value']
 symbols.append(['density/'+part+'.class',sha(raw),symbol,pos,length,ev['evidence_id'],'class identifiers only, no control-flow inference'])
write('maxent-symbols.csv',['entry','class_sha256','identifier','offset_0based','byte_length','evidence_id','scope'],symbols)
references=json.loads((root/'reference/fetched.json').read_text())
for r in references:
 file=root/'reference'/r['source'].split('/')[-1];assert sha(file.read_bytes())==r['sha256']
references.append(dict(name='biomod2-git',version='4.3-4-9',source='https://codeload.github.com/biomodhub/biomod2/tar.gz/47ce9f2d88b6c392a34381ed2dbed3cec79f86a6',sha256=sha((root/'reference/biomod-47ce9f2.tar.gz').read_bytes())))
references.append(dict(name='Maxent',version='3.4.4',source='https://biodiversityinformatics.amnh.org/open_source/maxent/',sha256=sha(Path('/opt/sdmflow-development/java/maxent.jar').read_bytes())))
(out/'reference-sources.json').write_text(json.dumps(references,indent=2))
print(len(symbols),'Maxent symbols,',len(references),'sources')
