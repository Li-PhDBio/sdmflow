from native import *
check=home/'checks'
def setup():
    rows=[]
    for i in range(60):
        rows.append(dict(species="Synthetic",longitude=20+i,latitude=25,presence=int(i%7==4 or (i*13)%19>13),fold=i%5+1,x1=i%7-3,x2=(i*13)%19-9))
    write("checks/small_data.csv",rows)
def execute(kind,mode,epochs):
    out=check/'small'/kind/mode/str(epochs)
    params=plan('matched' if kind=='DNN' else 'ann')[1]['parameters']
    if kind=='ANN':
        params['ann_units']=3
    else:
        params['dnn_sample_sd']=mode=='sample'
    params['epochs']=epochs
    cfg=dict(observations=str(check/'small_data.csv'),table_columns=['x1','x2'],models=[kind],
      response='binary',cv='user',weights='uniform',importance_reps=0,seed=43,workers=1,parameters=params)
    if not (out/'case.json').exists():
        out.mkdir(parents=True)
        (out/'case.json').write_text(json.dumps(cfg,indent=2))
        with (out/'run.log').open('w')as f:
            p=subprocess.run([str(root/'cli-ann1'),'--project','case.json','out'],cwd=out,stdout=f,stderr=subprocess.STDOUT)
        assert p.returncode==0,(out/'run.log').read_text()[-250:]
    assert json.loads((out/'case.json').read_text())==cfg
    truth={r['source_row']:r for r in read(out/'out/samples.csv')}
    assert len(truth)==60
    return [dict(algorithm=kind,sd_type=mode,epochs=epochs,row=i+1,rust_prediction=truth[str(i+2)]['full_'+kind]) for i in range(60)]
def run():
    setup()
    items=[]
    for mode in ['sample','population']:
        for epoch in (1,10):
            items.extend(execute('DNN',mode,epoch))
    for epoch in (1,2,20,300):
        items.extend(execute('ANN','population',epoch))
    write('checks/small_native.csv',items)
    print('computed',len(items))
def compare():
    src={}
    for a in ['ANN','DNN']:
        for r in read(check/('small_'+a.lower()+'.csv')):
            if r.get('weighted')=='TRUE':continue
            key=(a,r.get('sd_type','population'),r['epochs'],r['row'])
            src[key]=float(r['actual'])
    results=[]
    for row in read(check/'small_native.csv'):
        key=(row['algorithm'],row['sd_type'],row['epochs'],row['row'])
        v=src[key]
        results.append(dict(**row,r_prediction=v,absolute_difference=abs(v-float(row['rust_prediction']))))
    assert len(src)==len(results)==480
    write('checks/small_verified.csv',results)
    for a in ['ANN','DNN']:
        vals=[row['absolute_difference'] for row in results if row['algorithm']==a]
        print(a,max(vals),statistics.mean(vals))
if __name__=='__main__':
    run()
    if '--check' in sys.argv: compare()
