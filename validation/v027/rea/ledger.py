"""Use exact source offsets from REA. Validate the original UTF-8 spans and export no source text."""
from pathlib import Path
import json,hashlib,csv,sys,collections
base=Path('/work/v027')
rdir=base/'rea'
output=base/'methods';output.mkdir(exist_ok=True)
records=json.loads((rdir/'index.json').read_text())
digest=lambda b:hashlib.sha256(b).hexdigest()
assert len(records)==len(set(d['id'] for d in records)) and all(d['id']for d in records)
for d in records:assert digest((rdir/(d['key']+'.json')).read_bytes())==d['sha256']
def write(name,rows):
 with (output/(name+'.csv')).open('w',encoding='utf-8-sig',newline='') as f:
  keys=list(dict.fromkeys(k for row in rows for k in row))
  writer=csv.DictWriter(f,fieldnames=keys);writer.writeheader();writer.writerows(rows)
write('operations',records)
index={d['key']:d for d in records}
pins=[
 ('CTA','rpart/src/gini.c',171,'gini','分类树按节点类别分布评估分裂'),
 ('CTA','biomod2/R/bm_RunModelsLoop.R',267,'set.seed','建模入口显式设置随机种子'),
 ('RFd','randomForest/src/rf.c',266,'sampleDataRows','按类分层抽样并保留重复抽取'),
 ('RFd','randomForest/src/rf.c',269,'tclasspop','根节点按抽取顺序累加类别权重'),
 ('RFd','randomForest/src/rfsub.f',260,'critmax','并列切分与随机序列对末位差敏感'),
 ('GBM','gbm/src/gbm_engine.cpp',115,'dBagFraction','向下取整确定入袋数量'),
 ('GBM','gbm/src/gbm_engine.cpp',289,'unif_rand','随剩余容量逐行进行随机抽样'),
 ('XGBOOST','xgboost/src/src/tree/param.h',248,'CalcWeight','根据梯度和二阶导及惩罚求叶权重'),
 ('XGBOOST','xgboost/src/src/tree/param.h',262,'CalcGain','按分裂增益选择候选'),
 ('XGBOOST','xgboost/src/src/tree/hist/evaluate_splits.h',96,'CalcSplitGain','逐直方图桶评价分裂'),
 ('GAM','mgcv/R/smooth.r',1877,'smooth.construct.ps','P 样条构造参数与结点范围'),
 ('GAM','mgcv/R/mgcv.r',2044,'scale.penalty','区别平滑参数与缩放后的惩罚'),
 ('MARS','earth/src/earth.c',1033,'nKnots','每两个新增基函数计作一个结点'),
 ('MARS','earth/R/earth.prune.R',69,'eval.model.subsets','按模型规模选择子集'),
 ('MARS','earth/src/leaps.f',373,'BAKWRD','后退删项与前缀模型选择'),
 ('FDA','mda/src/dmarss.f',256,'penalty','GCV 对新增基函数使用半个结点代价'),
 ('FDA','mda/src/dmarss.f',428,'tempin','首次后退删项前对临时掩膜做 QR 分解'),
 ('FDA','mda/src/dmarss.f',431,'bestin','上次 QR 分解后才用已选项覆盖临时掩膜'),
 ('FDA','mda/src/dmarss.f',442,'beta','回退比较删除候选后的残差增量'),
 ('FDA','mda/R/predict.fda.R',63,'posterior','提取类别后验概率而非硬标签'),
 ('FDA','biomod2/R/bm_RunModelsLoop.R',779,'scale.models','参考包额外标定和原始后验分开解释'),
 ('ANN','nnet/src/nnet.c',436,'VR_dovm','训练入口接收单样本权重和初始值'),
 ('ANN','nnet/src/nnet.c',446,'vmmin','采用 BFGS 变量度量优化'),
 ('DNN','cito/R/dnn.R',228,'dnn','核对模型参数与训练入口'),
 ('DNN','cito/R/dnn.R',997,'predict.citodnn','响应尺度预测入口'),
 ('DNN','cito/R/model.R',65,'build_dnn','构造全连接网络'),
 ('DNN','cito/R/optimizer.R',145,'get_optimizer','优化器、学习率及参数组'),
 ('DNN','cito/R/training.R',101,'optimizer$step','按小批次更新参数'),
 ('DNN','torch/R/optim-adam.R',32,'optim_adam','核对 Adam 优化器口径'),
 ('MAXNET','maxnet/R/maxnet.R',8,'addsamplestobackground','将背景中缺失的发生样本附加到背景'),
 ('MAXNET','maxnet/R/hinge.R',3,'nknots','每变量默认 50 个等距结点'),
 ('MAXNET','maxnet/R/maxnet.R',18,'weights','发生与背景权重分别为 1 和 100'),
 ('MAXNET','maxnet/R/maxnet.R',20,'glmnet','200 级正则路径，特征列不除以标准差'),
 ('MAXNET','maxnet/R/maxnet.default.regularization.R',27,'sqrt','正则随发生数及特征类变化'),
 ('MAXNET','glmnet/src/glmnet5dpclean.f',1521,'dot_product','即使不按方差缩放也做加权中心化'),
 ('MAXNET','glmnet/src/glmnet5dpclean.f',1567,'lognet2n','稠密二项回归坐标下降路径'),
 ('MAXNET','glmnet/src/glmnet5dpclean.f',1698,'tlam','按上一层正则系数构建强规则筛选集'),
 ('MAXNET','glmnet/src/glmnet5dpclean.f',1824,'xmz','内外迭代分别核对加权最大变化'),
 ('MAXNET','maxnet/R/predict.maxnet.R',22,'logistic','熵偏移与 logistic 转换'),
 ('MAXENT','dismo/R/maxent.R',346,'mebridge','通过 rJava 调用 Java Maxent'),
 ('MAXENT','dismo/R/maxent.R',353,'fit','核对 SWD 输入、参数和输出位置'),
 ('MAXENT','dismo/R/maxent.predict.R',217,'predict','Java 对矩阵预测并返回结果')]
manifest=[]
for model,name,n,needle,meaning in pins:
 key=name.replace('/','__')
 source=Path('/work/v026/upstream/biomod2-git')/name[8:] if name.startswith('biomod2/') else base/'upstream'/name
 raw=source.read_bytes()
 item=index[key]
 assert item['source_sha256']==digest(raw)
 rec=json.loads((rdir/(key+'.json')).read_text())['normalized_result']
 matches=[x for x in rec['strings'] if needle in x['value']]
 with_lines=[(raw.count(b'\n',0,x['offset'])+1,x)for x in matches]
 line,span=min(with_lines,key=lambda x:abs(x[0]-n))
 assert abs(line-n)<10,(model,name,n,line,needle)
 a=span['offset'];b=a+span['byte_length']
 assert raw[a:b].decode()==span['value'],(key,line)
 manifest.append(dict(id='Q%02d'%(len(manifest)+1),algorithm=model,source=name,line=line,offset=a,length=b-a,source_sha256=item['source_sha256'],span_sha256=digest(raw[a:b]),evidence_id=item['id'],observed=meaning))
write('method-evidence',manifest)
deps=[json.loads(f.read_text())for f in sorted((base/'refs').glob('*.json'))]
for d in deps:
 f=base/'refs'/(d['package']+'_'+d['version']+'.tar.gz');assert digest(f.read_bytes())==d['sha256']
deps.append(dict(package='biomod2',version='4.3-4-9',source='https://github.com/biomodhub/biomod2/tree/47ce9f2d88b6c392a34381ed2dbed3cec79f86a6',sha256=digest(Path('/work/v026/reference/biomod-47ce9f2.tar.gz').read_bytes())))
write('packages',deps)
print(len(records),len(manifest),collections.Counter(row['algorithm']for row in manifest))
