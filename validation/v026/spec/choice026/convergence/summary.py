"""Aggregate completed paired experiments. CLI timings include overhead and outputs."""
from compare import *
def aggregate(experiments, label):
    group=[r for r in experiments if r['label']==label]
    basis=[r for r in experiments if r['label']=='plain600' and r['name'] in {x['name'] for x in group}]
    assert len({r['name'] for r in group})==len(group)==len(basis)
    def total(field,records=group):return sum(v[field] for v in records)
    def peak(field):return max(abs(v[field]) for v in group)
    result={"species":len(group),"fits":total('fit_count'),"converged":total('converged'),
        "warning_count":total('fit_count')-total('converged'),"wall_seconds":total('elapsed'),
        "cpu_seconds":total('cpu'),"wall_ratio":total('elapsed')/total('elapsed',basis),
        "cpu_ratio":total('cpu')/total('cpu',basis),"iterations":total('iterations'),
        "max_iterations":peak('max_iterations'),"max_step":peak('max_change'),
        "max_abs_auc_delta":peak('oof_auc_delta'),"max_abs_tss_delta":peak('oof_tss_delta'),
        "max_replay_error":peak('worst_score_replay'), "max_kkt":peak('worst_kkt')}
    for subset in ['oof','full']:
        result[subset+'_mae']=total(subset+'_mae')/len(group)
        result[subset+'_max_abs']=peak(subset+'_max_abs')
        result[subset+'_changed_at_half']=total(subset+'_changed_at_half')
        result[subset+'_n']=2488*len(group)
    return result
def verify_rows(experiments):
    for rec in experiments:
        name=rec['name']
        folder=home/name/rec['label']
        data=rows(folder/'out/samples.csv')
        reference=rows(home/name/'plain600/out/samples.csv')
        assert len(data)==len(reference)==2488
        for r,ref in zip(data,reference):
            assert all(r[k]==ref[k] for k in r if not k.startswith(('oof_','full_')))
        true=np.array([float(x['response'])==1 for x in data])
        pred=np.array([float(x['oof_MAXNET']) for x in data])
        delta=pred[true,None]-pred[~true]
        auc=(np.sum(delta>0)+.5*np.sum(delta==0))/delta.size
        tss=np.mean(pred[true]>=.5)-np.mean(pred[~true]>=.5)
        assert abs(auc-rec['oof_auc'])<1e-11
        assert abs(tss-rec['oof_tss'])<1e-11
def finish():
    rec=save()
    verify_rows(rec)
    result={label:aggregate(rec,label) for label in sorted({v['label'] for v in rec})}
    body={'setup':{'cli':str(cli),'sha256':sha(cli),'seed':42,'cv':'user','weights':'uniform','cutoff':.5,
                   'note':'Single-worker sequential process time for each complete invocation including IO. 5 held-out folds plus one all-data fit per species. Paired against plain600 on matching inputs. Coefficient step tolerance 1e-6. Predictions and classifications compared at 2488 samples per species, not over a raster. KKT residual only an auxiliary numerical diagnostic.'},
          'runs': result,
          'species':sorted(set(r['name'] for r in rec)),
          'same_six_species':all(result.get(k,{}).get('species')==6 for k in ['plain600','restart600','restart5000'])}
    (home/'summary.json').write_text(json.dumps(body,indent=2))
    return result
if __name__=='__main__':finish()
