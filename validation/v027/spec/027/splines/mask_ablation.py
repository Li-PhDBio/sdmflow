"""Attribution test, not the primary R baseline. Install two isolated, disposable package copies."""
from pathlib import Path
import subprocess,hashlib,tarfile,json,os,sys
root=Path.cwd()
tar=root/'mda_0.5-2.tar.gz'
package=json.loads((root/'mda.json').read_text())
digest=lambda p:hashlib.sha256(p.read_bytes()).hexdigest()
assert package['sha256']==digest(tar)=='344f2053215ddf535d1554b4539e9b09067dac878887cc3eb995cef421fc00c3'
work=root/'mda-mask-probe'
work.mkdir()
meta={}
for label in ['original','same_mask']:
 parent=work/label
 parent.mkdir()
 lib=parent/'lib';lib.mkdir()
 with tarfile.open(tar)as archive:
  for entry in archive:
   if entry.isdir():continue
   path=(parent/entry.name).resolve()
   assert entry.isfile() and path.is_relative_to(parent/'mda')
   path.parent.mkdir(parents=True,exist_ok=True)
   path.write_bytes(archive.extractfile(entry).read())
 src=parent/'mda/src/dmarss.f'
 before=digest(src)
 lines=src.read_text().splitlines(keepends=True)
 eligible=[i for i,s in enumerate(lines) if s.startswith('      call qrreg')and ',tempin,'in s]
 assert len(eligible)==2 and eligible==[427,464],eligible
 i=eligible[0]
 if label=='same_mask':
  lines[i]=lines[i].replace(',tempin,',',bestin,')
  src.write_text(''.join(lines))
 meta[label]=dict(archive=package['sha256'],original_source=before,test_source=digest(src),qr_call_line=i+1,mask='bestin'if label=='same_mask' else 'tempin')
 with (parent/'install.log').open('w')as log:
  subprocess.run(['R','CMD','INSTALL','--no-byte-compile','--no-help','--no-demo','--no-docs','--library='+str(lib),str(parent/'mda')],cwd=parent,stdout=log,stderr=subprocess.STDOUT,check=True,timeout=200,env={**os.environ,'MAKEFLAGS':'-j1'})
 with (parent/'oracle.log').open('w')as log:
  subprocess.run(['Rscript','--vanilla','mask_probe.R',label],stdout=log,stderr=subprocess.STDOUT,check=True,timeout=150)
 print(label,'done',flush=True)
(work/'provenance.json').write_text(json.dumps(meta,indent=2))
