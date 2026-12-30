"""Compare actual held-out and full predictions, including nonsmooth stationarity residuals."""
from trial import *
import numpy as np
def stats(folder):
    r=read(folder/'proof.json')
    assert sha(cli)==r['program_sha']
    assert all(sha(Path(path))==d for path,d in r['input_hashes'].items())
    sheet=rows(folder/'out/samples.csv')
    y=np.array([float(i['response']) for i in sheet])
    folds=np.array([int(i['fold']) for i in sheet])
    inputs=np.array([[float(item['var_'+f.stem]) for f in layers]for item in sheet])
    full=np.array([float(i['full_MAXNET']) for i in sheet])
    valid=np.array([float(i['oof_MAXNET'])for i in sheet])
    gaps=[]
    for f in r['fits']:
        k=f['fold']
        target=folder/'out'/(f'folds/RUN{k}/MAXNET'if k else '')/'models.json'
        doc=read(target)
        assert doc['variables']==[x.stem for x in layers]
        model=doc['fits'][0]
        assert model['iterations']==f['iterations'] and model['converged']==f['converged']
        assert model.get('iteration_limit',600)==f['limit']
        train=folds!=k
        limits=np.array(model['limits'])
        X=np.clip((inputs-limits[:,0])/(limits[:,1]-limits[:,0]),0.,1.)
        columns=[];reg=[]
        for t in model['terms']:
            kind,feature=next(iter(t.items()))
            if kind=='Linear':col=X[:,feature]
            elif kind=='Square':col=X[:,feature]**2
            elif kind=='Product':col=X[:,feature[0]]*X[:,feature[1]]
            elif kind=='Hinge':
                j,cut,pos=feature
                col=np.maximum(X[:,j]-cut,0.)/(1.-cut)if pos else np.maximum(cut-X[:,j],0.)/cut
            else: raise AssertionError(t)
            columns.append(col)
            reg.append({'Hinge':.5,'Product':.3}.get(kind,.2))
        basis=np.column_stack(columns)
        b=np.asarray(model['beta'])
        eta=basis @ b
        pred=1/(1+np.exp(-eta-model['offset']))
        gap=float(np.max(abs(pred[~train]-valid[~train]))) if k else float(np.max(abs(pred-full)))
        assert gap<1e-10,gap
        gaps.append(gap)
        # Independent stationarity diagnostic, not part of the product stopping criterion.
        pos=basis[train & (y==1)]
        regularizer=np.maximum(.001,np.asarray(reg)*pos.std(axis=0)/math.sqrt(max(len(pos)-1,1)))
        center=eta[train].max()
        relative=np.exp(eta[train]-center)
        probability=relative/relative.sum()
        gradient=basis[train].T@probability-pos.mean(axis=0)
        residual=np.where(b==0,np.maximum(0,abs(gradient)-regularizer),abs(gradient+np.sign(b)*regularizer))
        f['kkt_residual']=float(residual.max())
        f['objective']=float(center+math.log(relative.sum())-eta[train&(y==1)].mean()+regularizer @ abs(b))
    r['worst_score_replay']=max(gaps)
    r['worst_kkt']=max(t['kkt_residual'] for t in r['fits'])
    r['full_kkt']=r['fits'][-1]['kkt_residual']
    r['full_iterations']=r['fits'][-1]['iterations']
    r['max_iterations']=max(t['iterations'] for t in r['fits'])
    r['n_present']=int(y.sum())
    return r,valid,full,folds
def save():
    results=[]
    fit_rows=[]
    for d in sorted(home.iterdir()):
        if not (d/'plain600/proof.json').exists():continue
        base=stats(d/'plain600')
        for folder in sorted(d.glob('*/proof.json')):
            r,valid,full,folds=stats(folder.parent) if folder.parent.name!='plain600' else base
            assert np.array_equal(folds,base[3])
            for name,values,target in [('oof',valid,base[1]),('full',full,base[2])]:
                diff=abs(target-values)
                r[name+'_mae']=float(diff.mean())
                r[name+'_max_abs']=float(diff.max())
                r[name+'_changed_at_half']=int(((target>=.5)!=(values>=.5)).sum())
            for name in ['oof_auc','oof_tss']:r[name+'_delta']=r[name]-base[0][name]
            r['cpu_ratio']=r['cpu']/base[0]['cpu']
            for f in r['fits']:
                q=f.copy();q.update(name=r['name'],policy=r['label'],objective_minus_default=f['objective']-next(v['objective'] for v in base[0]['fits']if v['fold']==f['fold']))
                fit_rows.append(q)
            results.append({k:v for k,v in r.items()if k not in ('fits','input_hashes','program_sha')})
    for file,items in [('by_species.csv',results),('by_fit.csv',fit_rows)]:
        with (home/file).open('w',newline='') as fp:
            writer=csv.DictWriter(fp,fieldnames=list(items[0]))
            writer.writeheader();writer.writerows(items)
    for v in results:
        print(v['name'],v['label'],f"{v['elapsed']:.2f}s",v['converged'],v['max_iterations'],'max_step',f"{v['max_change']:.3g}",'KKT',f"{v['worst_kkt']:.3g}",'dAUC',f"{v['oof_auc_delta']:.3g}",'MAE',f"{v['oof_mae']:.4g}",'MAX',f"{v['oof_max_abs']:.4g}",'flips',v['oof_changed_at_half'])
    assert all(r['fit_count']==6 for r in results)
    return results
if __name__=='__main__':save()
