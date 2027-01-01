"""Replay the public 6x3x14 benchmark in a separate QA directory on loopback only.
Use a new --tag for each image. --resume continues an unchanged instance only.
A STOP file in the replay directory blocks submission of the next training job.
"""
import argparse, os, sys, json, time, hashlib, re
from pathlib import Path

BASE = Path(__file__).resolve().parent
assert BASE == Path('/work/spec/029/service')
os.chdir(BASE)
sys.dont_write_bytecode=True
sys.path.insert(0, str(BASE))
import client

def options():
    parser=argparse.ArgumentParser(allow_abbrev=False)
    parser.add_argument('--port',type=int,required=True)
    parser.add_argument('--token-file',type=Path,required=True)
    parser.add_argument('--tag',required=True)
    parser.add_argument('--resume',action='store_true')
    parser.add_argument('--max-new',type=int,default=18)
    args=parser.parse_args()
    if not re.fullmatch(r'[A-Za-z0-9][A-Za-z0-9_-]{0,55}',args.tag):parser.error('Invalid QA tag')
    if not 1024<=args.port<=65535 or not 1<=args.max_new<=18:parser.error('Invalid port or job budget')
    path=args.token_file.resolve(strict=True)
    if path.parent!=Path('/work') or not path.name.endswith('.token') or not path.is_file():parser.error('Expected an isolated QA credential file in /work')
    return args,path

def prepare(args,path):
    frozen=json.loads((BASE/'input.json').read_text())
    for n,info in frozen.items():
        if client.digest(Path(info['source']).read_bytes())!=info['sha256']:raise ValueError('Reference input changed: '+n)
    target=BASE/'replays'/args.tag
    if target.exists() and not args.resume:raise FileExistsError("New tag required; use --resume for the same intact instance")
    if not target.exists() and args.resume:raise FileNotFoundError("Unknown prior QA tag")
    target.mkdir(parents=True,exist_ok=args.resume)
    if target.resolve()!=target:raise ValueError('Links are not supported in the destination')
    os.chdir(target)
    os.environ['TMPDIR']=str(target)
    # Pass only the path on the command line and read the credential on demand in memory.
    client.key=lambda:path.read_text().strip()
    if not client.key():raise RuntimeError('Empty QA credential')
    client.PORT=args.port
    client.ROOT=target
    if args.resume:
        old=json.loads((target/'defaults.json').read_text())
        if old['endpoint']!=f'loopback:{args.port}':raise ValueError('Use a new tag for another instance')
    current=client.setup()
    if not args.resume:
        meta=json.loads((target/'defaults.json').read_text())
        meta['endpoint']=f'loopback:{args.port}'
        client.save('defaults.json',meta)
    assert set(current)==set(frozen) and all(v['sha256']==frozen[k]['sha256'] for k,v in current.items())
    candidate=json.loads((target/'defaults.json').read_text())['defaults']
    before=json.loads((BASE/'defaults.json').read_text())['defaults']
    before['parameters'].update(maxnet_iterations=5000,maxnet_restart=True)
    for k in ['tree','parameters','reference_options','bigboss_options','dnn_recipe','scale_models','tune']:
        if candidate.get(k)!=before.get(k):raise ValueError('Server default differs from reference for '+k)
    return target

def main():
    args,path=options()
    root=prepare(args,path)
    # Import after configuring the client because these modules bind ROOT on import.
    import runner, verify, aggregate, check_final
    assert len(client.MODELS)==(11 if client.PROFILE=='r' else 14)
    count=0
    cases=[(s,k) for k in client.SEEDS for s in client.NAMES]
    for species,seed in cases:
        folder=root/f'{species}-{seed}-default'
        if (root/'STOP').exists():
            print('Stopped before next job',flush=True);return 3
        if (folder/'verified.json').is_file():continue
        if folder.exists():
            state=json.loads((folder/'state.json').read_text())
            if state['status'] in ('failed','interrupted','cancelled','submit_failed','aborted','canceled'):
                print('Retaining failed case',folder.name,flush=True);continue
            if not state.get('id'):raise RuntimeError('Unconfirmed previous submission; review manually')
        else:
            if count>=args.max_new:break
            count+=1
        runner.run(species,seed)
        if (folder/'snapshot.json').exists():
            verify.trial(folder,True)
    if not any(root.glob('*/verified.json')):return 2
    summary=aggregate.summarize()
    if summary['missing']:
        print('Incomplete',summary['verified'],'of the predeclared cases. Resume the same tag using --resume.',flush=True)
        return 2
    check_final.audit()
    print("Complete",root,flush=True)
    return 0

if __name__=='__main__':
    try:status=main()
    except Exception as e:
        if client.ROOT!=BASE:
            try:print('Audit aborted:',type(e).__name__,client.redact(e),flush=True)
            except Exception:print('Audit aborted; see local retained state',flush=True)
        else:print('Invalid replay setup',type(e).__name__,flush=True)
        status=1
    sys.exit(status)
