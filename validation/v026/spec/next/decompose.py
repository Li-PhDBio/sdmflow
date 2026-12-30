"""Audit all 190 checks and isolate all formal-versus-reference failures without changing the gates."""
import csv,gzip,json,hashlib,sys
from pathlib import Path
from collections import defaultdict
import numpy as np
import rasterio
root=Path(__file__).resolve().parent
case=(root/sys.argv[1]).resolve()
assert case.parent==root
runs=case/'runs'
out=case/'explanation'
out.mkdir()
ref=Path('/work/public-reference/folds_baseline')
def sha(f):return hashlib.sha256(f.read_bytes()).hexdigest()
def rows(f):
 with f.open(encoding='utf-8-sig',newline='') as h:return list(csv.DictReader(h))
def dump(name,data):
 assert data
 with (out/name).open('x',encoding='utf-8-sig',newline='') as f:
  writer=csv.DictWriter(f,fieldnames=list(data[0]))
  writer.writeheader()
  writer.writerows(data)
def read(p):return json.loads(p.read_text())
def vals(p):
 with rasterio.open(p) as d:return d.read(1,masked=True).astype('float64').filled(np.nan).ravel()
def short(p):return str(p.relative_to(case))
formal=rows(runs/'comparison.csv')
diag={r['case']:r for r in rows(runs/'reference-comparison.csv')}
assert len(formal)==len(diag)==190
all_rows=[]
for idx,r in enumerate(formal,1):
 d=diag[r['case']]
 assert r["tolerance"]==d["tolerance"]
 assert int(r["mask"])==int(d["mask"])==0 and int(r["n"])==int(d["n"])
 for rec in (r,d):assert (float(rec["error"])<=float(rec["tolerance"]))==(rec["passed"]=="TRUE")
 all_rows.append(dict(id=idx,case=r["case"],n=r["n"],mask=r["mask"],tolerance=r["tolerance"],
   formal_max=r["error"],formal_pass=r["passed"],diagnostic_max=d["error"],diagnostic_pass=d["passed"]))
dump("all190.csv",all_rows)
inputs={}
for period in ("current","future"):
 for group in ("all","PA+run","algo"):
  path=ref/f"{period}-{group}.csv"
  columns=rows(path)
  for name in columns[0]:
   if "_EMcaByAUCroc" not in name and "_EMwmeanByAUCroc" not in name:continue
   inputs[f"{period}/{group}/{name}"]=(path,np.array([float(r[name]) if r[name]!="NA" else np.nan for r in columns]))
assert len(inputs)==30
with rasterio.open('/work/public-reference/biomod2/current/bio3.tif') as origin:
 width=origin.width
 height=origin.height
 crs=str(origin.crs)
 transform=origin.transform
metrics={r["full.name"].replace("GuloGulo_allData_","PA1_"):r for r in rows(ref/"eval.csv") if r["metric.eval"]=="AUCroc"}
union=defaultdict(set)
summary=[]
controls=[]
members=[]
manifest={}
fail=0
for q in all_rows:
 key=q["case"]
 if key not in inputs:
  assert q["formal_pass"]=="TRUE" and q["diagnostic_pass"]=="TRUE"
  continue
 ref_file,expected=inputs[key]
 period,by,name=key.split("/")
 shape=name.split("_")
 group={"all":"all","algo":shape[4],"PA+run":"PA1_"+shape[3]}[by]
 group_dir=runs/by/"ensembles"/group
 m=read(group_dir/"members.json")
 model=read(group_dir/"models.json")
 names=m["members"]
 assert names==model["names"] and m["metric"]=="AUCroc"
 assert m["reference_comparison"]==model["comparison"]
 assert names==[r['name'] for r in m['selection'] if r['included']]
 assert all(item["dataset"]=="validation" for item in m["selection"] if item["included"])
 weighted="_EMwmeanByAUCroc" in name
 method="EMwmean" if weighted else "EMca"
 artifact="weighted" if weighted else "committee"
 folder=group_dir/period
 p=folder/(artifact+".tif")
 aux=folder/("reference_"+artifact+".tif")
 native,reference=vals(p),vals(aux)
 matrix=np.column_stack([vals(folder/(n+".tif")) for n in names])
 assert matrix.shape[0]==width*height==len(expected)
 valid=np.isfinite(expected)
 assert np.array_equal(np.isfinite(native),valid) and np.array_equal(np.isfinite(reference),valid)
 assert np.all(np.isfinite(matrix[valid]))
 assert int(valid.sum())==int(q["n"])
 tolerance=float(q["tolerance"])
 assert tolerance==1e-6
 delta=native-expected
 dref=reference-expected
 bad=valid&(np.abs(delta)>tolerance)
 nbad=int(bad.sum())
 assert (nbad==0)==(q["formal_pass"]=="TRUE")
 assert abs(np.nanmax(np.abs(delta))-float(q["formal_max"]))<1e-12
 assert np.nanmax(np.abs(dref))<=tolerance and q["diagnostic_pass"]=="TRUE"
 cuts=np.asarray(m["vote_cutoffs"])
 refcuts=np.asarray(model["comparison"]["cuts"])
 assert np.array_equal(cuts,model["cutoffs"])
 assert np.allclose(refcuts,[float(metrics[n]["cutoff"])/1000 for n in names],rtol=0,atol=1e-14)
 scores=np.array([float(metrics[n]["validation"]) for n in names])
 assert np.allclose(scores,[s["score"] for s in m["selection"] if s["included"]],rtol=0,atol=1e-14)
 use=np.array([not n.endswith("_SRE") for n in names])
 weights=np.asarray(m['weights'])
 refweights=np.asarray(model["comparison"]["rounded"])
 if weighted:
  assert np.any(use)
  calc=np.where(use,scores,0.)/scores[use].sum()
  assert np.allclose(weights,calc,rtol=0,atol=1e-14)
  assert np.array_equal(refweights,np.rint(calc*1000)/1000)
  formal_recon=matrix@weights
  reference_recon=matrix@refweights
  coeff,coeff_ref=weights,refweights
  cause="AUC 权重归一化后，诊断层逐项舍入三位小数；正式层用全精度"
 else:
  assert np.all(cuts==0.5)
  formal_recon=(matrix>=cuts).mean(axis=1)
  reference_recon=(matrix>=refcuts).mean(axis=1)
  coeff,coeff_ref=cuts,refcuts
  cause="正式投票统一阈值 0.5；诊断按各折 AUCroc 训练截断值"
 residual=float(np.max(np.abs(native[valid]-formal_recon[valid])))
 residual_ref=float(np.max(np.abs(reference[valid]-reference_recon[valid])))
 assert max(residual,residual_ref)<1.5e-7,(key,residual,residual_ref)
 info=dict(case_id=q["id"],key=key,period=period,by=by,group=group,method=method,n=int(valid.sum()),mask=0,
           formal_error=float(q["formal_max"]),diagnostic_error=float(q["diagnostic_max"]),tolerance=tolerance,
           failed_pixels=nbad,higher=int((bad&(delta>0)).sum()),lower=int((bad&(delta<0)).sum()),
           mean_delta_valid=float(np.nanmean(delta)),mean_abs_valid=float(np.nanmean(np.abs(delta))),
           formal_reconstruction_error=residual,reference_reconstruction_error=residual_ref,
           passed=q["formal_pass"]=="TRUE")
 controls.append(info)
 if not nbad:continue
 fail+=1
 alias=f'F{fail:02}'
 unique={int(i) for i in np.flatnonzero(bad)}
 union[period,method]|=unique
 union[period,"any"]|=unique
 maximum=int(np.nanargmax(np.abs(delta)))
 row,col=divmod(maximum,width)
 lon,lat=transform*(col+.5,row+.5)
 witness=matrix[maximum]
 direction=("正式偏低" if info["higher"]==0 else "正式偏高" if info["lower"]==0 else "双向")
 at50=(native>=.5)!=(expected>=.5)
 ratio=float(nbad/info["n"])
 file=out/f"{alias}-pixels.csv.gz"
 with gzip.open(file,"wt",encoding="utf8",newline="") as fp:
  w=csv.writer(fp)
  w.writerow(['r_cell1','row1','col1','x','y','formal','biomod2','diagnostic','formal_minus_biomod2','diagnostic_minus_biomod2','passes','flip_at_0.5','formal_recomputed','diagnostic_recomputed',*names])
  for j in np.flatnonzero(valid):
   y,x=divmod(int(j),width)
   xcenter,ycenter=transform*(x+.5,y+.5)
   w.writerow([j+1,y+1,x+1,xcenter,ycenter,native[j],expected[j],reference[j],delta[j],dref[j],int(not bad[j]),int(at50[j]),formal_recon[j],reference_recon[j],*matrix[j]])
 for i,n in enumerate(names):
  members.append(dict(id=alias,member=n,validation_auc=scores[i],training_cutoff=refcuts[i],actual_cutoff=cuts[i],
     weight_native=weights[i] if len(weights) else None,weight_diagnostic=refweights[i] if len(refweights) else None,
     participates=bool(use[i]) if weighted else True,at_max=witness[i],formal_contribution=witness[i]*weights[i] if weighted else int(witness[i]>=cuts[i])/len(names),
     diagnostic_contribution=witness[i]*refweights[i] if weighted else int(witness[i]>=refcuts[i])/len(names),
     changed_votes=int((valid&((matrix[:,i]>=cuts[i])!=(matrix[:,i]>=refcuts[i]))).sum()) if not weighted else None))
 summary.append(dict(id=alias,**info,ratio=ratio,direction=direction,flips_at_common_0_5=int((at50&valid).sum()),
  maximum_r_cell1=maximum+1,maximum_row1=row+1,maximum_col1=col+1,x=lon,y=lat,formal_at_max=native[maximum],
  biomod2_at_max=expected[maximum],diagnostic_at_max=reference[maximum],signed_delta_at_max=delta[maximum],
  formal_basis="|".join(format(v,'.16g') for v in coeff),diagnostic_basis="|".join(format(v,'.16g') for v in coeff_ref),
  mechanism=cause,conclusion="正式层未通过，诊断层通过；阈值或权重回代可解释",
  original_csv=str(ref_file),column=name,formal_file=short(p),diagnostic_file=short(aux),members_file=short(group_dir/"members.json"),
  baseline_member_file=short(group_dir/"models.json"),full_pixel_file=file.name))
 for asset in (file,ref_file,p,aux,group_dir/"members.json",group_dir/"models.json",*[folder/(n+".tif") for n in names]):
  manifest[str(asset)]=sha(asset)
assert fail==18 and len(controls)==30
assert sum(r['method']=='EMca' for r in summary)==14
assert sum(r['method']=='EMwmean' for r in summary)==4
dump("failures18.csv",summary)
dump("members.csv",members)
dump("both_methods30.csv",controls)
totals=[]
for (period,method),u in sorted(union.items()):
 group=[s for s in summary if s['period']==period and (s['method']==method or method=="any")]
 totals.append(dict(period=period,method=method,failed_cases=len(group),valid_per_layer=group[0]['n'],unique_failed_cells=len(u),
    cumulative_failed=sum(s['failed_pixels'] for s in group),higher=sum(s['higher'] for s in group),lower=sum(s['lower'] for s in group),
    max_abs=max(s['formal_error'] for s in group),max_diagnostic=max(s['diagnostic_error'] for s in group)))
dump('totals.csv',totals)
for p in out.glob('*.csv'):manifest[str(p)]=sha(p)
(out/'verification.json').write_text(json.dumps(dict(width=width,height=height,crs=crs,affine=list(transform),
  definition="Higher/lower and failed counts use |formal - frozen R| > the original tolerance. Pixel IDs and row/col here use R one-based indexing. Flips at 0.5 are a sensitivity check for these layers only; they are not final project map transitions.",
  guidance="Official and diagnostic layers are separate. Computations from published Float32 component layers check the mechanism, not additional equivalence tests.",
  totals=totals,manifest=manifest),ensure_ascii=False,indent=2))
print('rows',len(all_rows),len(controls),len(summary),len(members))
print(totals)
