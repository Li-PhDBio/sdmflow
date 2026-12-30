"""Check the paired release tables with only Python's standard library. No network, R, or service needed."""
import argparse, csv, gzip, itertools, math
from pathlib import Path

def check(condition, where):
    if not condition:
        raise ValueError(where)

def auc(values, flags):
    # Midranks of the positives in ascending probability order, including ties.
    total = 0.0
    left = 0
    for _, tied in itertools.groupby(sorted(zip(values, flags)), key=lambda t: t[0]):
        group = list(tied)
        right = left + len(group)
        total += sum(y for _, y in group) * (left + 1 + right) / 2.
        left = right
    pos = sum(flags)
    return (total - pos * (pos + 1) / 2.) / (pos * (len(flags) - pos))

def stats(a, b, y):
    n = len(a)
    ma, mb = math.fsum(a) / n, math.fsum(b) / n
    ca, cb = [x - ma for x in a], [z - mb for z in b]
    den = math.sqrt(math.fsum(x*x for x in ca)*math.fsum(z*z for z in cb))
    error = [abs(x - z) for x, z in zip(a, b)]
    return dict(auc_diff=abs(auc(a, y)-auc(b, y)),
                pearson=math.fsum(x*z for x,z in zip(ca,cb))/den,
                mae=math.fsum(error)/n, max_abs=max(error),
                flips_0_5=sum((x>=.5)!=(z>=.5) for x,z in zip(a,b)),
                rust_brier=math.fsum((x-k)**2 for x,k in zip(a,y))/n,
                r_brier=math.fsum((x-k)**2 for x,k in zip(b,y))/n)

def run(root):
    profiles = [('026','rust_026','r_native_target'), ('027_native','rust_027_native','r_native_target'),
                ('027_reference','rust_027_reference','r_reference_target')]
    def key(r):return r['algorithm'], r['species'], int(r['seed'])
    with (root/'by_case.csv').open(encoding='utf-8-sig',newline='') as stream:
        cases = {(r['version'], *key(r)):r for r in csv.DictReader(stream)}
    check(len(cases)==594, 'unexpected number of cases')
    groups = {}
    seen = set()
    with gzip.open(root/'paired_predictions.csv.gz','rt',encoding='utf-8',newline='') as stream:
        for ident, rows in itertools.groupby(csv.DictReader(stream),key=key):
            check(ident not in seen, ('duplicate',ident))
            seen.add(ident)
            data = list(rows)
            check(len(data)==2488 and [int(r['source_row']) for r in data]==list(range(2,2490)),ident)
            check({int(r['fold']) for r in data}==set(range(1,6)),ident)
            y = [int(r['observed']) for r in data]
            check(set(y)=={0,1},ident)
            for version, native, ref in profiles:
                a = [float(r[native]) for r in data]
                b = [float(r[ref]) for r in data]
                check(all(0<=x<=1 for x in a+b),ident)
                results=stats(a,b,y)
                given=cases[(version,*ident)]
                for field,value in results.items():
                    check(abs(value-float(given[field]))<1e-11,(version,ident,field))
                groups.setdefault((version,*ident[:2]),[]).append(results)
    check(len(seen)==198 and len(groups)==198,'wrong coverage')
    counts={k:0 for k,_,_ in profiles}
    with (root/'by_species.csv').open(encoding='utf-8-sig',newline='') as stream:
        for row in csv.DictReader(stream):
            group=row['version'],row['algorithm'],row['species']
            summary=groups.pop(group)
            check(len(summary)==3,group)
            passed=sum(i['auc_diff'] for i in summary)/3<=.03 and min(i['pearson'] for i in summary)>=.90
            if group[1]=='MAXENT':
                passed=passed and max(i['max_abs'] for i in summary)<=2e-5
            check(passed==(row['passed']=='True'),group)
            counts[group[0]]+=passed
    check(not groups,'missing groups')
    print('Validated 492624 paired rows, 594 comparisons and 198 species-level decisions.')
    print(counts)
if __name__=='__main__':
    cli=argparse.ArgumentParser()
    cli.add_argument('directory',nargs='?',type=Path,default=Path(__file__).resolve().parent)
    run(cli.parse_args().directory)
