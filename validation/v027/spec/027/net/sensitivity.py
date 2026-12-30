"""Additional paired, single-fold illustration only. Does not extend the 90-fold screen."""
from native import *
from concurrent.futures import ThreadPoolExecutor
sp='GuloGulo';seed=42;k=1
assert sp in species and seed in seeds
def rpath(profile):return home/'outputs'/'DNN'/profile/sp/'42-1.csv'
def run_r(profiles):
    os.environ['ORACLE_FOLDS']='1'
    for p in profiles:
        if rpath(p).is_file():continue
        with (home/'logs'/('illustration_'+p+'.log')).open('w') as fp:
            code=subprocess.run(['Rscript','--vanilla','oracle.R','DNN',p,sp,str(seed)],stdout=fp,stderr=subprocess.STDOUT).returncode
        print(p,'R status',code,flush=True)
def summarize():
    baseline=read(rpath('matched'))
    indices=[r['source_row']for r in baseline]
    y=np.array([int(r['observed'])for r in baseline],dtype=bool)
    ref=np.array([float(r['r_prediction'])for r in baseline])
    assert len(indices)==499 and len(set(indices))==499
    out={}
    for p in ['matched','population','raw','cito_default','cito_lower']:
        path=rpath(p)
        if not path.exists():
            out[p]={'status':'missing_or_failed','log':'logs/illustration_'+p+'.log'}
            continue
        rrows=read(path)
        assert [r['source_row']for r in rrows]==indices
        x=np.asarray([float(r['r_prediction'])for r in rrows])
        diff=score(y,x,ref)
        result={'status':'complete','input_scale':rrows[0]['scale'],'R_AUC':diff['r_auc'],
            'R_distinct':diff['r_distinct'],'abs_AUC_change_vs_R_matched':diff['auc_diff'],
            'MAE_vs_R_matched':diff['mae'],'max_abs_vs_R_matched':diff['max_abs'],'Pearson_vs_R_matched':diff['pearson']}
        if p!='raw':
            model=fit('cli-ann1',p,sp,seed)
            lookup={t['source_row']:float(t['rust_prediction']) for t in model if int(t['fold'])==k}
            assert set(lookup)==set(indices)
            pred=np.array([lookup[i]for i in indices])
            result['paired_native']=score(y,x,pred)
        out[p]=result
    body={'scope':'Supplementary sensitivity check on only GuloGulo, base seed 42, held-out fold 1, effective seed 43. Excluded from three-seed screening.',
       'n':len(indices),'n_positive':int(y.sum()),'design':'matched=sample SD, population=population SD, raw=no standardization. All three use tanh/Adam, 16/8, 80 epochs, batch=32, lr=.01. cito_default and cito_lower each use sample SD, 50/50 SELU, 100 epochs, automatic 10% batches and SGD with learning rate .01 and .001 respectively. Only the first three isolate scaling; only the last pair isolate learning rate.',
       'native_scope':'Native engine always standardizes. Raw sensitivity is R versus R only. Predictions compare the same original row IDs, with no test rows in scaling.', 'results':out}
    (home/'sensitivity.json').write_text(json.dumps(body,indent=2,allow_nan=False))
    print([(p,t.get("R_AUC"),t.get("MAE_vs_R_matched"),t.get("paired_native",{}).get("max_abs")) for p,t in out.items()])
if __name__=='__main__':
    if '--summarize'not in sys.argv:
        with ThreadPoolExecutor(3) as pool:
            list(pool.map(run_r,[['raw'],['population'],['cito_default','cito_lower']]))
    summarize()
