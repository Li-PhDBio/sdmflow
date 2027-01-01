from pathlib import Path as P
import json,hashlib,csv,subprocess,re,tarfile
dev=P('/work/v026')
base=dev/'upstream'
target=P('/work/v029/rea')
target.mkdir(exist_ok=True)
rea='/opt/sdmflow-development/rea/package/scripts/rea.mjs'
refs=json.loads((dev/'reference/fetched.json').read_bytes())
commit="47ce9f2d88b6c392a34381ed2dbed3cec79f86a6"
refs=[r for r in refs if r["name"] in ["biomod2","ENMeval","blockCV","CAST","wallace","maxnet","flexsdm","SDMtune"]]
refs.append(dict(name='biomod2-git',version='4.3-4-9',source='https://github.com/biomodhub/biomod2/tree/'+commit,sha256='370d166e50bc3e857657899c919c438cefb41f6501e71880cb4d0bbb3b67820c'))
picks={
'biomod2-git':{
'BIOMOD_FormatingData':[350,367,368],
'biomod2_classes_1':[392,393],
'biomod2_classes_5':[640,652],
'bm_BinaryTransformation':[87,151,156],
'bm_SampleBinaryVector':[63,65,66],
'bm_SRE':[137,153,212,313],
'bm_PseudoAbsences':[217],
'bm_CrossValidation':[230,516,593,916],
'bm_ModelingOptions':[277],
'bm_MakeFormula':[69],
'bm_Tuning':[200,572,633,811,812],
'BIOMOD_Modeling':[380,533],
'BIOMOD_EnsembleModeling':[357,588,639,684,730,747,863,932,946,996,1225],
'BIOMOD_EnsembleForecasting':[235,356,747],
'bm_VariablesImportance':[98,158,210],
'bm_FindOptimStat':[180,319,371,451,498,541,632,847],
'bm_RangeSize':[213,253,254,259,262,266],
'bm_ModelAnalysis':[127],
'BIOMOD_LoadModels':[133],
'BIOMOD_Projection':[216,273,769],
'bm_PlotResponseCurves':[178],
'BIOMOD_Report':[185,383,401,420]},
'ENMeval':{
'ENMevaluate':[296,638,699,766,814,820],
'ENMnulls':[157,278,285,313,392,395,405],
'tune.enm':[33,60,122,125,148,206,284],
'partitions':[156,238,377,385,394,409],
'plotting':[103,242,273,388,442,533,650,797,864,1056,1308],
'utilities':[16,73,234,248,255,256,290,298,348,476,492],
'enm.maxnet':[33,67],
'enm.maxent.jar':['maxent.jar.args <-','maxent.jar.predict <-'],
'enm.bioclim':['bioclim.predict <-','bioclim.ncoefs <-'],
'rmaxnet_parse_lambdas':[49,65,66,67],
'rmm':['buildRMM <-']}}
# Additional packages are scope checks, not claims of identical implementations.
for pkg,f,line in [('blockCV','cv_buffer',141),('blockCV','cv_spatial_autocor',210),('SDMtune','varSel',190),('SDMtune','optimizeModel',230),('flexsdm','calib_area',188),('flexsdm','occfilt_env',215),('flexsdm','sample_background',442),('wallace','utils_leaflet_draw',57),('wallace','poccs_selectOccs',66),('CAST','aoa',158),('maxnet','maxnet',12)]:
 picks.setdefault(pkg,{})[f]=[line]
out=[]
for record in refs:
 pkg=record['name']
 src=dev/'reference'/('biomod-47ce9f2.tar.gz' if pkg=='biomod2-git' else record['source'].split('/')[-1])
 assert hashlib.sha256(src.read_bytes()).hexdigest()==record['sha256'],pkg
 with tarfile.open(src)as tf:
  for name,points in picks.get(pkg,{}).items():
   f=next(z for z in (base/pkg/'R').iterdir() if z.name.lower()==name.lower()+'.r')
   raw=f.read_bytes()
   key=f.relative_to(base/pkg).as_posix()
   assert tf.extractfile(next(m for m in tf if m.name.endswith('/'+key))).read()==raw, (pkg,key)
   lines=raw.decode().splitlines()
   log=target/(pkg+'-'+name+'.json')
   if not log.exists() or not log.stat().st_size:
    with log.open('w')as h:subprocess.run(['node',rea,'inspect-file-strings',str(f),'--encodings','utf-8','--detail','complete','--json','--no-retain'],stdout=h,check=True,timeout=80)
   d=json.loads(log.read_bytes())
   chunks={raw.count(b'\n',0,x['offset'])+1:x for x in d['normalized_result']['strings']}
   for q in points:
    ln=next((i+1 for i,l in enumerate(lines)if q in l and not l.lstrip().startswith('#')),None) if isinstance(q,str) else q
    if ln not in chunks: raise RuntimeError((pkg,name,q,ln))
    x=chunks[ln];i=x['offset'];n=x['byte_length'];span=raw[i:i+n]
    assert span.decode('utf-8')==x['value']
    out.append(dict(package=pkg,version=record['version'],file=key,line=ln,byte_offset=i,length=n,source_sha256=hashlib.sha256(raw).hexdigest(),chunk_sha256=hashlib.sha256(span).hexdigest(),evidence=d['evidence_id']))
 print(pkg,len(out),flush=True)
with (target/'methods.csv').open('w',encoding='utf-8-sig',newline='')as f:
 w=csv.DictWriter(f,fieldnames=list(out[0]));w.writeheader();w.writerows(out)
(target/'references.json').write_text(json.dumps(refs,indent=2))
print(len(set((r['package'],r['file'])for r in out)),'files',len(out),'verified anchors')
