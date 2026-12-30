from native import *
def run_case(mode,seed,cfg):
    artifact='cli-ann1'
    entry='GuloGulo'
    src=home/'native'/artifact/'ann'/entry/str(seed)/'case.json'
    doc=json.loads(src.read_text())
    doc['parameters']=dict(ann_optimizer='nnet',**cfg)
    folder=home/'checks'/mode/str(seed)
    case=folder/'case.json'
    if not case.exists():
        folder.mkdir(parents=True)
        case.write_text(json.dumps(doc,indent=2))
        with (folder/'log.txt').open('w')as output:
            subprocess.run([str(root/artifact),'--project',case.name,'out'],cwd=folder,check=True,stdout=output,stderr=subprocess.STDOUT)
    assert json.loads(case.read_text())==doc
    out=folder/'out'
    metrics=json.loads((out/'metrics.json').read_text())['ANN']
    audit=json.loads((out/'audit.json').read_text())
    assert audit['reused_folds']==audit['reused_full']==0
    m=metrics['effective_settings']['parameters']
    assert m['ann_optimizer']=='nnet'
    fits=[]
    for k in range(6):
        model=json.loads((out/(f'folds/RUN{k}/ANN' if k else '')/'models.json').read_text())['fits'][0]
        fits.append(model)
    return m,fits
if __name__=='__main__':
    check=[]
    for s in seeds:
        base,omitted=run_case("implicit",s,{})
        opts,explicit=run_case("explicit",s,dict(decay=.0005,epochs=100))
        assert base['decay']==.0005 and base['epochs']==100 and all(m['nnet']['limit']==100 for m in omitted)
        assert omitted==explicit
        check.append(dict(seed=s,actual_decay=base['decay'],reported_epochs=base['epochs'],effective_limit=100,equal_to_explicit=True,
           fits=len(omitted),converged=sum(p['nnet']['converged'] for p in omitted)))
        run_case("first_step",s,dict(decay=.05,epochs=1))
    (home/'checks'/'defaults.json').write_text(json.dumps(check,indent=2))
    print(check)
