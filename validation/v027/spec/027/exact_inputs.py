"""Use each original GeoTIFF cell as float64 with round-trip decimal text, preserving the public row keys."""
from pathlib import Path
import numpy as np,rasterio,json,csv,hashlib
base=Path('/work/spec/027')
p=Path('/work/public-reference/biomod2/current')
dest=base/'matrix_raw';dest.mkdir(exist_ok=True)
cols=['bio3','bio4','bio7','bio11','bio12']
vars={}
for c in cols:
 with rasterio.open(p/(c+'.tif'))as src:
  vars[c]=src.read(1,masked=True).astype('float64').filled(np.nan).ravel()*src.scales[0]+src.offsets[0]
manifest={}
for fn in sorted((base/'matrix').glob('*.csv')):
 best=0.
 with fn.open()as h,(dest/fn.name).open('w') as w:
  rd=csv.DictReader(h);out=csv.DictWriter(w,fieldnames=rd.fieldnames);out.writeheader()
  for row in rd:
   for c in cols:
    x=float(vars[c][int(row['pixel_id'])]); assert np.isfinite(x)
    best=max(best,abs(x-float(row[c])))
    row[c]=repr(x)
   out.writerow(row)
 assert best<1e-8
 manifest[fn.stem]=dict(max_difference=best,sha256=hashlib.sha256((dest/fn.name).read_bytes()).hexdigest())
(dest/'source.json').write_text(json.dumps(manifest,indent=2))
print(len(manifest),max(d['max_difference']for d in manifest.values()))
