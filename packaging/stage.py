from pathlib import Path
import hashlib,re,shutil,zipfile,tomllib
import os, sys, subprocess
if not __debug__:
    raise RuntimeError("Packaging requires assertions")
app=Path(__file__).resolve().parents[1]
out=Path(sys.argv[1]).resolve()
out.mkdir(exist_ok=False,parents=True)
target=Path(os.environ["CARGO_TARGET_DIR"])/"release/sdmflow-desktop.exe"
def sha(p):return hashlib.sha256(p.read_bytes()).hexdigest()
pkgs={(i['name'],i['version']):i for i in tomllib.loads((app/'Cargo.lock').read_text())['package']}
cache=Path(os.environ["CARGO_HOME"])/"registry"
tree=subprocess.check_output(["cargo","tree","--offline","--locked","-p","sdmflow-desktop","--prefix","none","--edges","normal,build","--format","{p} {l}"],cwd=app,encoding="utf8")
deps=set(re.findall('^([^ ]+) v([^ ]+) ',tree,re.M))
license_text=[]
review=[]
for k,v in sorted(deps):
 if k.startswith('sdmflow-'):continue
 src=next((cache/'src').glob(f'*/{k}-{v}'))
 archive=next((cache/'cache').glob(f'*/{k}-{v}.crate'))
 assert sha(archive)==pkgs[(k,v)]['checksum']
 manifest=tomllib.loads((src/'Cargo.toml').read_text())
 pkg=manifest['package']
 files=[p for p in src.iterdir() if p.is_file() and re.match(r'^(COPYING|LICENSE|NOTICE|COPYRIGHT|UNLICENSE)',p.name,re.I)]
 # The rstar crate tarball omits the workspace-level license notice.
 if (k,v)==("rstar","0.14.0"):
  notice=app/"packaging"/"third-party"/"rstar-0.14.0-LICENSE-MIT"
  data=notice.read_bytes().replace(b"\r\n",b"\n")
  assert hashlib.sha256(data).hexdigest()=="9b3a76c27bac8f3e0ff2d1f64f65941c50310ae3ff69318cea230bd4a36822c5"
  files.append(notice)
 if (k,v) in {("proj4rs","0.3.1"),("proj4rs-geodesic","0.2.0")}:
  # These two archives declare dual licensing but omit the workspace license files.
  # Use the standard Apache license and preserve original source notices as well.
  assert pkg['license']=="MIT OR Apache-2.0"
  texts=next((cache/'src').glob('*/thiserror-2.0.21'))
  files.append(texts/"LICENSE-APACHE")
  license_text.append(f"{k} {v}, {pkg.get('authors', [])}, Apache-2.0")
  for module in sorted((src/'src').rglob("*.rs")):
   lines=module.read_text(encoding="utf8").splitlines()
   if not any("copyright" in row.lower() for row in lines):continue
   header=[]
   for row in lines:
    if row.strip() and not row.startswith("//"):break
    header.append(row.lstrip("/! "))
   notice="\n".join(header)
   assert "copyright" in notice.lower(),module
   license_text.append(f"{k} / {module.name}\n"+notice)
  if k=="proj4rs-geodesic":
   files.append(texts/"LICENSE-MIT")
 assert files,k
 review.append([k,v,pkg.get('repository',''),pkg.get('license',''),pkgs[(k,v)]['checksum'],str((src/'build.rs').exists())])
 license_text.append('\n\n'.join([f"{k} {v}   {pkg.get('license','')}   {pkg.get('repository','')}"]+[p.name+'\n'+p.read_text(encoding='utf8',errors='replace') for p in sorted(files)]))
assert len(review)>0 and any(row[0]=='tiff' for row in review)
(out/'dependencies.tsv').write_text('name\tversion\trepository\tlicense\tsha256\tbuild.rs\n'+'\n'.join('\t'.join(row) for row in review),encoding='utf8')
shutil.copyfile(target,out/'Sdmflow.exe')
shutil.copyfile(app/'docs/desktop.md',out/'使用说明.md')
lic=out/'ThirdParty'
lic.mkdir(exist_ok=True)
shutil.copyfile(app/'schemas/reporting/README.md',lic/'ODMAP.md')
(lic/'Notices.txt').write_text(('\n\n'+'='*60+'\n\n').join(license_text),encoding='utf8')
rust=Path(subprocess.check_output(["rustc","--print","sysroot"],encoding="utf8").strip())/"share/doc/rust"
shutil.copyfile(rust/'COPYRIGHT-library.html',lic/'COPYRIGHT-library.html')
shutil.copytree(rust/'licenses',lic/'licenses',dirs_exist_ok=True)
if len(sys.argv)>2:
    subprocess.run([sys.executable,'-B',str(app/'packaging'/'maxent.py'),sys.argv[2],str(out)],check=True)
package=out.with_suffix(".zip") if not out.suffix else out.parent/(out.name+".zip")
if package.exists(): raise FileExistsError(package)
with zipfile.ZipFile(package,'w',zipfile.ZIP_DEFLATED,compresslevel=9) as z:
 for p in sorted(out.rglob('*')):
  if p.is_file():
   z.write(p,p.relative_to(out).as_posix())
with zipfile.ZipFile(package) as z:
 assert z.testzip() is None
 assert z.read('Sdmflow.exe')==target.read_bytes()
 print(len(review),'locked packages checked;',len(z.namelist()),'files')
print(sha(package),package.name)
print(sha(target),'Sdmflow.exe')
