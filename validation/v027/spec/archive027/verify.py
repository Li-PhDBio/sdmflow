"""Verify archives by content before any Docker import. No host socket is mounted."""
import tarfile,hashlib,json,io,sys,os,subprocess,gzip
from pathlib import Path
home=Path('/work/spec/archive027')
base=Path('/candidate/v027')
expected=json.load((home/'expected.json').open())
sha=lambda s:hashlib.sha256(s).hexdigest()
results={}
for edition in ('native','full'):
 name='Sdmflow-0.27.0-linux-amd64-'+edition
 archive=base/(name+'.tar')
 with tarfile.open(archive)as tf:
  assert all(m.isfile() and Path(m.name).parent==Path(name)for m in tf)
  parts={Path(e.name).name:tf.extractfile(e).read() for e in tf}
  assert set(parts)==set('checksums.sha256 README.md deploy.sh image-id config-id edition image.tar.gz'.split())
  assert len(tf.getmembers())==len(parts)
  for row in parts['checksums.sha256'].decode().splitlines():
   h,f=row.split('  ');assert h==sha(parts[f])==sha((base/name/f).read_bytes())
  subprocess.run(['sh','-n'],input=parts['deploy.sh'],check=True)
  assert tf.getmember(name+'/deploy.sh').mode&0o100
  assert parts['edition'].decode().strip()==edition
  image=parts['image-id'].decode().strip()
  assert expected[edition]==image
 with tarfile.open(fileobj=io.BytesIO(parts['image.tar.gz']),mode='r:gz')as tf:
  def read(p):return tf.extractfile(p).read()
  def get(d):
   b=read('blobs/'+d['digest'].replace(':','/'))
   assert len(b)==d['size'] and 'sha256:'+sha(b)==d['digest']
   return b
  desc=next(i for i in json.loads(read('index.json'))['manifests'] if i['digest']==image)
  manifest=json.loads(get(desc))
  config=json.loads(get(manifest['config']))
  assert manifest['config']['digest']==parts['config-id'].decode().strip()
  assert config['architecture']=='amd64' and config['os']=='linux'
  cfg=config['config']
  assert cfg['User']=='65532:65532' and cfg['WorkingDir']=='/opt/sdmflow'
  assert cfg['Labels']['org.opencontainers.image.version']=='0.27.0'
  assert cfg['Entrypoint']==['/opt/sdmflow/sdmflow-server']
  assert '8080/tcp' in cfg['ExposedPorts']
  assert len(manifest['layers'])==len(config['rootfs']['diff_ids'])
  binary=jar=None
  for l,unpacked in zip(manifest['layers'],config['rootfs']['diff_ids']):
   data=get(l)
   if data[:2]==b'\x1f\x8b':data=gzip.decompress(data)
   assert 'sha256:'+sha(data)==unpacked
   with tarfile.open(fileobj=io.BytesIO(data),mode='r:')as fs:
    for i in fs:
     if not i.isfile():continue
     path=i.name.lstrip('./')
     if path=='opt/sdmflow/sdmflow-server':
      binary=sha(fs.extractfile(i).read());assert i.mode & 0o111
     if path.lower().endswith('/maxent.jar'):jar=sha(fs.extractfile(i).read())
     assert not path.startswith(('storage/workspace/','work/src/','data/','root/.ssh/','opt/sdmflow-development/','opt/sdmflow-testing/'))
     assert not path.endswith(('/access-token','.token','id_rsa','id_ed25519'))
 assert binary==expected['server'] and bool(jar)==(edition=='full')
 results[edition]=dict(image=image,binary=binary,jar=jar,layers=len(manifest['layers']),tar_sha256=sha(archive.read_bytes()),size=archive.stat().st_size)
 print(edition,binary,len(manifest['layers']),'layers verified',flush=True)
(home/'archive.json').write_text(json.dumps(results,indent=2))