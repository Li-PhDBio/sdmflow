"""Record the packaged Linux dependency closure and verify the source archives."""
import hashlib, json, os, re, shutil, subprocess, sys
from pathlib import Path

dest = Path(sys.argv[1])
dest.mkdir(exist_ok=True,parents=True)
target = "x86_64-unknown-linux-musl"
meta = json.loads(subprocess.check_output(["cargo","metadata","--manifest-path","Cargo.toml",
                   "--offline","--locked","--format-version","1","--filter-platform",target]))
pkgs={v['id']:v for v in meta['packages']}
graph={v['id']:v for v in meta['resolve']['nodes']}
pending=[k for k,v in pkgs.items() if v["name"]=="sdmflow-server"]
tree=set()
while pending:
    key=pending.pop()
    if key in tree:
        continue
    tree.add(key)
    pending.extend(d["pkg"] for d in graph[key]["deps"] if any(t["kind"]!="dev" for t in d["dep_kinds"]))

def sha(f):
    return hashlib.sha256(f.read_bytes()).hexdigest()

rust=Path(subprocess.check_output(['rustc','--print','sysroot'],text=True).strip())/'share/doc/rust'
shutil.copyfile(rust/'COPYRIGHT-library.html',dest/'COPYRIGHT-library.html')
shutil.copytree(rust/'licenses',dest/'Rust',dirs_exist_ok=True)
lock=Path("Cargo.lock").read_text()
manifest={(k,v):digest for k,v,digest in re.findall(
    r'name = "(.*)"\nversion = "(.*)"\nsource = "registry\+.*"\nchecksum = "(\w+)"',lock)}
review=["crate\tversion\tlicense\tsha256\trepository"]
notices=[]
for key in sorted(tree):
    pkg=pkgs[key]
    k,v=pkg["name"],pkg["version"]
    if k.startswith("sdmflow-"):
        continue
    src=Path(pkg["manifest_path"]).parent
    crate=src.parents[2]/"cache"/src.parent.name/(src.name+".crate")
    digest=sha(crate)
    if digest!=manifest[(k,v)]:
        raise SystemExit("Checksum mismatch: "+k)
    texts=[p for p in src.iterdir() if p.is_file() and
           re.match(r'^(COPYING|LICEN[CS]E|NOTICE|COPYRIGHT|UNLICENSE)',p.name,re.I)]
    if k=="rstar":
        texts.append(Path("packaging/third-party/rstar-0.14.0-LICENSE-MIT"))
    if k.startswith("proj4rs"):
        texts.append(rust/'licenses'/'Apache-2.0.txt')
        notices.append(f"{k} {v} — {pkg['authors']} — Apache-2.0")
        for module in sorted((src/'src').rglob('*.rs')):
            lines=module.read_text().splitlines()
            if not any('copyright' in line.lower() for line in lines):
                continue
            header=[]
            for line in lines:
                if line.strip() and not line.startswith('//'):
                    break
                header.append(line.lstrip('/! '))
            notices.append(module.name+"\n"+'\n'.join(header))
    if not texts:
        raise SystemExit("Missing notice: "+k)
    review.append('\t'.join([k,v,pkg['license'],digest,pkg.get('repository') or '']))
    notices.append(f"\n{k} {v}   {pkg['license']}   {pkg.get('repository') or ''}")
    notices.extend(t.name+'\n'+t.read_text(errors='replace') for t in sorted(texts))
(dest/'dependencies.tsv').write_text('\n'.join(review)+'\n')
(dest/'NOTICES.txt').write_text('\n\n'.join(notices)+'\n')
shutil.copyfile('examples/abies-alba/README.md',dest/'Abies-alba.md')
shutil.copyfile('examples/abies-alba/sources/provenance.json',dest/'Abies-alba-sources.json')
print(len(review)-1,'dependency archives verified and notices preserved')