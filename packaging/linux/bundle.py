"""Seal an image archive with both OCI manifest and legacy config IDs."""
import hashlib, json, sys, tarfile, shutil, os
from pathlib import Path
dest=Path(sys.argv[1])
def sha(path):
    h=hashlib.sha256()
    with path.open("rb") as f:
        for part in iter(lambda:f.read(1024*1024),b""): h.update(part)
    return h.hexdigest()
image=(dest/"image-id").read_text().strip()
with tarfile.open(dest/"image.tar.gz","r:gz") as stream:
    def payload(name):
        return stream.extractfile(name).read()
    descriptor=next(x for x in json.loads(payload("index.json"))["manifests"] if x["digest"]==image)
    def verified(d):
        raw=payload("blobs/"+d['digest'].replace(":", "/"))
        assert "sha256:"+hashlib.sha256(raw).hexdigest()==d["digest"] and len(raw)==d['size']
        return json.loads(raw)
    record=verified(descriptor)
    config=verified(record['config'])
    assert config['os']=='linux' and config['architecture']=='amd64'
    assert config['config']['User']=='65532:65532'
    assert config['config']['Entrypoint']==['/opt/sdmflow/sdmflow-server']
    (dest/'config-id').write_text(record['config']['digest']+'\n')
for name in ['README.md','deploy.sh']:
    shutil.copy2(Path('packaging/linux')/name,dest/name)
(dest/'deploy.sh').chmod(0o755)
files=['README.md','deploy.sh','image-id','config-id','edition','image.tar.gz']
(dest/'checksums.sha256').write_text(''.join(sha(dest/p)+'  '+p+'\n' for p in files))
out=dest.parent/(dest.name+'.tar')
temp=dest.parent/(dest.name+'.tar.partial')
with tarfile.open(temp,'w') as tf:
    for name in files+['checksums.sha256']:
        tf.add(dest/name,arcname=dest.name+'/'+name,recursive=False)
os.replace(temp,out)
print(out.name,out.stat().st_size,sha(out),record['config']['digest'])