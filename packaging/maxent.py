"""Stage the pinned optional Maxent distribution; never use a machine-wide Java path."""
from pathlib import Path
from hashlib import sha256
import shutil, sys, zipfile

src=Path(sys.argv[1]).resolve(strict=True)
dest=Path(sys.argv[2]).resolve(strict=True)/'Maxent'
pinned={
    'jre21.zip':'e15ee1e54a5a3b38027a09cedfa87bc3348d7dd3ce50866dd3d9671d7fffc6c1',
    'maxent.jar':'4c856e55412f70c5597b03cf9aaaf27e0782e0921f937262273b68bdcb8fee5e',
    'LocalPreferences.class':'e8967a0002bff472114539c2ba31daf7a471ba61d6a3e33cf1cfc6a9983f504b',
    'LocalPreferences$Node.class':'8516d386f18f3a4cbc88800ec5687ccae4f4bb540e896d6dfe3224ab3753f54a'
}
for name,digest in pinned.items():
    if sha256((src/name).read_bytes()).hexdigest()!=digest:
        raise RuntimeError('Invalid checksum for '+name)
dest.mkdir(exist_ok=False)
for name in ['maxent.jar','LocalPreferences.class','LocalPreferences$Node.class','LICENSE.md','license-summary.txt','license-3rd-party.txt']:
    shutil.copyfile(src/name,dest/name)
shutil.copyfile(Path(__file__).resolve().parents[1]/'adapters/maxent/LocalPreferences.java',dest/'LocalPreferences.java')
with zipfile.ZipFile(src/'jre21.zip') as z:
    if z.testzip():raise ValueError('incomplete runtime')
    for member in z.namelist():
        path=Path(member)
        if not path.parts or path.parts[0]!='jdk-21.0.13.1+2-jre' or '..' in path.parts or path.is_absolute():
            raise ValueError(member)
    z.extractall(dest)
(dest/'jdk-21.0.13.1+2-jre').rename(dest/'runtime')
(dest/'Sources.txt').write_text("""Maxent 3.4.4 and third-party license notices
https://github.com/mrmaxent/Maxent/tree/963d0114e05a39f92f832dfbe800c22442d9d8a6
Eclipse Temurin Windows x64 JRE 21.0.13.1+2
https://github.com/adoptium/temurin21-binaries/releases/tag/jdk-21.0.13.1%2B2
See runtime/legal, runtime/NOTICE and runtime/release for licensing and revision information.
""",encoding="utf8")
print("Maxent component hashes verified")
