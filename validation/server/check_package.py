"""Read-only validation of the ship artifacts from the independent QA container."""
from pathlib import Path
import json,sys,hashlib,tarfile,subprocess,io,os
root=Path('/candidate/releases')
def digest(fp):
 h=hashlib.sha256()
 for b in iter(lambda:fp.read(1024*1024),b''):h.update(b)
 return 'sha256:'+h.hexdigest()
stats={}
for edition in ['full','native']:
 base=root/('Sdmflow-0.25.0-linux-amd64-'+edition)
 assert base.is_dir()
 assert (base/'edition').read_text().strip()==edition
 subprocess.run(['sh','-n','deploy.sh'],check=True,cwd=base)
 subprocess.run(['sha256sum','-c','checksums.sha256'],cwd=base,check=True,stdout=subprocess.DEVNULL)
 image=(base/'image-id').read_text().strip()
 with tarfile.open(Path(str(base)+'.tar')) as package:
  assert len(package.getmembers())==7
  for member in package:
   assert member.isfile() and Path(member.name).parent.as_posix()==base.name
   with (base/Path(member.name).name).open('rb')as f:assert digest(f)==digest(package.extractfile(member))
 with tarfile.open(base/'image.tar.gz') as tar:
  names={n.name for n in tar if n.isfile()}
  assert 'index.json' in names and 'manifest.json' in names
  for n in names:
   if n.startswith('blobs/'):assert digest(tar.extractfile(n)).endswith(n.split('/')[-1])
  def jsonblob(sha):return json.load(tar.extractfile('blobs/sha256/'+sha.removeprefix('sha256:')))
  rec=jsonblob(image)
  cfg=jsonblob(rec['config']['digest'])
  assert rec['config']['digest']==(base/'config-id').read_text().strip()
  assert cfg['config']['Entrypoint']==['/opt/sdmflow/sdmflow-server']
  assert cfg['config']['User']=='65532:65532'
  assert len(rec['layers'])==(1 if edition=='native' else 4) or (edition=='full' and len(rec['layers'])>1)
  last=rec['layers'][-1]['digest'].removeprefix('sha256:')
  with tarfile.open(fileobj=tar.extractfile('blobs/sha256/'+last)) as f:
   files=[n.name.lstrip('./') for n in f if n.isfile()]
   assert all(n.startswith('opt/sdmflow/')for n in files)
   assert not any('access-token' in n for n in files)
   assert 'opt/sdmflow/licenses/dependencies.tsv' in files
   apphash=digest(f.extractfile('opt/sdmflow/sdmflow-server'))
   assert apphash=='sha256:c30f827855cd18d5bab13fd36a1ae8cc4d2bf4bc9d0023711ea90f1ab610f615'
  stats[edition]=dict(image=image,exe=apphash,layers=len(rec['layers']),bytes=(base/'image.tar.gz').stat().st_size)
 print(edition,'verified',stats[edition],flush=True)
Path('/work/logs/package-checks.json').write_text(json.dumps(stats,indent=2))