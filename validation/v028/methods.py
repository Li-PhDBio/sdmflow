"""Check exact printed bytes at method anchors. Keep identifiers, not third-party source text."""
from pathlib import Path as P
import json,subprocess,csv,hashlib
base=P('/work/v026/upstream')
target=P('/work/v028/rea');target.mkdir(exist_ok=True)
rea='/opt/sdmflow-development/rea/package/scripts/rea.mjs'
pins=[
('ENMeval','R/utilities.R',256,'AICc <-','按样本量与参数数目调整信息准则'),
('ENMeval','R/tune.enm.R',122,'or.mtp','按训练最小值计算留出遗漏率'),
('ENMeval','R/tune.enm.R',125,'or.10p','按训练十分位数计算留出遗漏率'),
('blockCV','R/cv_buffer.R',117,'st_distance','点间距离'),
('blockCV','R/cv_buffer.R',141,'> size','保留严格超过缓冲半径的训练点'),
('blockCV','R/cv_spatial_autocor.R',210,'median','按可用变程的中位数建议分块'),
('SDMtune','R/varSel.R',134,'spearman','秩相关系数'),
('SDMtune','R/varSel.R',190,'stats::cor','按所选方法计算相关矩阵'),
('SDMtune','R/optimizeModel.R',230,'rank_index','候选评价与排序'),
('flexsdm','R/calib_area.R',188,'terra::buffer','可达区缓冲'),
('flexsdm','R/occfilt_env.R',215,'nbins','逐轴环境分箱'),
('flexsdm','R/sample_background.R',442,'rbias','按调查强度抽样'),
('wallace','R/utils_leaflet_draw.R',57,'drawShapeOptions','地图绘制选项'),
('wallace','R/poccs_selectOccs.R',66,'poccs_selectOccs','多边形内记录选择'),
('wallace','R/penvs_drawBgExtent.R',74,'penvs_drawBgExtent','手绘背景范围')]
out=[];known={}
for pkg,path,line,query,method in pins:
 f=base/pkg/path;raw=f.read_bytes()
 if f not in known:
  log=target/(pkg+'-'+f.stem+'.json')
  with log.open('w')as h:subprocess.run(['node',rea,'inspect-file-strings',str(f),'--encodings','utf-8','--detail','complete','--json','--no-retain'],stdout=h,check=True,timeout=60)
  known[f]=json.loads(log.read_bytes())
 d=known[f]
 found=[x for x in d['normalized_result']['strings'] if query in x['value'] and raw.count(b'\n',0,x['offset'])+1==line]
 assert len(found)==1,(pkg,f,line)
 x=found[0];i=x['offset'];n=x['byte_length'];span=raw[i:i+n]
 assert span.decode('utf-8')==x['value']
 out.append(dict(package=pkg,file=path,line=line,byte_offset=i,length=n,source_sha256=hashlib.sha256(raw).hexdigest(),chunk_sha256=hashlib.sha256(span).hexdigest(),evidence=d['evidence_id'],meaning=method))
with (target/'methods.csv').open('w',encoding='utf-8-sig',newline='') as stream:
 w=csv.DictWriter(stream,fieldnames=list(out[0]));w.writeheader();w.writerows(out)
refs=[r for r in json.loads(P('/work/v026/reference/fetched.json').read_text()) if r['name'] in {x['package']for x in out}]
assert len(refs)==5
(target/'references.json').write_text(json.dumps(refs,indent=2))
print(len(known),'files',len(out),'verified anchors')
