"""Deterministic, test-only copies of public data. All writes stay beneath /work/spec."""
import os, csv, io, hashlib, json
from pathlib import Path
root=Path('/work/spec/027/ui')
dest=root/"fixtures7"
assert root.resolve()==root
dest.mkdir(exist_ok=False)
os.chdir(dest)
for var in ('TMPDIR','HOME','XDG_CACHE_HOME','XDG_CONFIG_HOME','XDG_DATA_HOME'):
    os.environ[var]=str(dest)
import numpy as np
import rasterio
from affine import Affine
example=Path('/work/v027/rc1/examples/abies-alba')
headers=['species','longitude','latitude']
with (example/'observations.csv').open(encoding='utf8') as fd:
    sample=list(csv.DictReader(fd))
assert len(sample)==234
for i in range(1,18):
    name=f"QA-{i:02}"
    with Path(name+'.csv').open('x',encoding='utf8',newline='') as fd:
        w=csv.writer(fd);w.writerow(headers)
        for row in sample:
            w.writerow([f"Testus species{i:02}",row["longitude"],row["latitude"]])
with rasterio.open(example/'climate/bio01.tif') as src:
    assert src.shape==(120,150) and src.crs.to_epsg()==4326
    assert src.scales==(1.,) and src.offsets==(0.,)
    profile=src.profile
    bio=src.read(1,masked=True)
    with rasterio.open("bio01.tif","w",**profile) as out:
        out.write((bio+1).filled(profile["nodata"]),1)
    y,x=np.indices(src.shape)
    zones=(1+x%3).astype(np.int16)
    zones[(3*y+x)%19==0]=-9999
    for name,shift in (("zones",0),("shifted",1)):
        profile=dict(driver='GTiff',height=120,width=150,count=1,dtype='int16',crs='EPSG:4326',nodata=-9999,
            transform=src.transform*Affine.translation(shift,0))
        with rasterio.open(name+".tif","w",**profile) as f:
            f.write(zones,1)
    ok=(~bio.mask)&(zones>0)
    expected={str(i):int(np.sum(ok&(zones==i))) for i in range(1,4)}
    assert all(int(n)>1000 for n in expected.values())
manifest={"source":"bundled training example /work/v027/rc1/examples/abies-alba, synthetic species names and added 1 degree for software tests only",
    "bio_cells":int(bio.count()),"inside_zones":int(ok.sum()),"zone_histogram":expected,"files":{x.name:hashlib.sha256(x.read_bytes()).hexdigest() for x in Path('.').glob('*') if x.is_file()}}
Path("manifest.json").write_text(json.dumps(manifest,indent=2,ensure_ascii=False))
print(len(manifest['files']),manifest['bio_cells'],manifest['inside_zones'],expected)
