"""Compare released Markdown, extracted pages and raw per-case checks. No screenshots are used."""
from pathlib import Path
import csv,re,json,subprocess,unicodedata,hashlib
data=Path('/candidate/v026/报告')
pdf,=data.glob('*.pdf')
md,=data.glob('*.md')
assert pdf.stem==md.stem and len(list(data.iterdir()))==2
out=Path('/work/spec/archive026')
doc=subprocess.check_output(['pdftotext','-layout',pdf,'-']).decode()
(out/'report-text.txt').write_text(doc)
font=subprocess.check_output(['pdffonts',pdf]).decode().splitlines()[2:]
assert font and all(line.split()[-5]=='yes' for line in font)
parts=[i for i in doc.split('\f')if i.strip()]
source=md.read_text().split('\n## ')[1:]
assert len(parts)==len(source)==11
def norm(s):
 s=unicodedata.normalize('NFKC',s).replace('\u00ad','')
 return re.sub(r'[\s|·/—‐-]|(?<=\d),','',s)
issues=[]
for i,(page,ref) in enumerate(zip(parts,source),1):
 flat=norm(page)
 for line in ref.splitlines():
  if not line or re.fullmatch(r'\|[\s|:\-]+\|', line):continue
  line=re.sub(r'\[([^\]]+)\]\([^)]+\)',r'\1',line).replace('**','').replace('### ','')
  if norm(line) not in flat:issues.append((i,line[:57]))
print('pages',len(parts),'font subsets',len(font),'unmatched',len(issues),issues[:6])
where=Path('/work/spec/next/rc3full/explanation')
with (where/'failures18.csv').open(encoding='utf-8-sig')as f:cases=list(csv.DictReader(f))
for row in cases:
 count=0
 for line in parts[2].splitlines():
  words=line.split()
  if words and words[0]==row['id']:
   count+=1
   assert words[-5:-2]==[row['n'],row['failed_pixels'],row['flips_at_common_0_5']],(row['id'],words)
   assert abs(float(words[-2])-float(row['formal_error']))<5.01e-8
   assert abs(float(words[-1])-float(row['diagnostic_error']))<5.01e-11
 assert count==1
assert not issues
digest=lambda x:hashlib.sha256(x.read_bytes()).hexdigest()
meta={'pages':len(parts),'cases':len(cases),'font_count':len(font),'mismatched_lines':len(issues),'pdf_sha256':digest(pdf),'md_sha256':digest(md),'table_sha256':digest(where/'failures18.csv')}
(out/'report-check.json').write_text(json.dumps(meta,indent=2))
print('report data and text verified')