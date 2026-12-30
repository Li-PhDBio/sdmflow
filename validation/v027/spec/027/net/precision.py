"""Independent arithmetic sensitivity probe only. It never replaces direct R cito output."""
import math
from native import *
def draw(seed,n):
    # Uniform fan-in initialization and shuffle sequence specified in sampling.rs.
    stream=np.random.RandomState(seed)
    pairs=[]
    for inputs,outputs in [(5,16),(16,8),(8,1)]:
        lim=np.float32(1/math.sqrt(inputs))
        u=stream.randint(0,2**32,outputs*(inputs+1),dtype=np.uint32)
        p=(u&0xffffff).astype(np.float32)/np.float32(16777216)
        vals=np.float32(2)*lim*p-lim
        pairs.append((vals[:inputs*outputs].reshape(outputs,inputs),vals[inputs*outputs:]))
    order=[]
    for epoch in range(80):
        data=list(range(n))
        bits=stream.randint(0,2**32,n-1,dtype=np.uint32)
        for j,word in enumerate(bits):
            k=j+int(word)%(n-j)
            data[j],data[k]=data[k],data[j]
        order.append(data)
    return pairs,np.array(order)
def run(dtype,features,labels,init,order,points):
    # NumPy control uses identical batch indices in both precision runs.
    x=features.astype(dtype)
    y=labels.astype(dtype)[:,None]
    weights=[np.hstack([b[:,None],m]).astype(dtype)for m,b in init]
    v=[np.zeros_like(w) for w in weights]
    sq=[np.zeros_like(w) for w in weights]
    t=0;checks={}
    def send(rows):
        states=[rows]
        for i,w in enumerate(weights):
            z=states[-1]@w[:,1:].T+w[:,0]
            states.append(1/(1+np.exp(-z)) if i==2 else np.tanh(z))
        return states
    for ep,ids in enumerate(order,1):
        for i in range(0,len(ids),32):
            rows=ids[i:i+32]
            z=send(x[rows])
            g=(z[-1]-y[rows])/dtype(len(rows))
            t+=1
            eta=dtype(.01*math.sqrt(1.-.999**t)/(1.-.9**t))
            epsilon=dtype(1e-8*math.sqrt(1.-.999**t))
            for j in range(2,-1,-1):
                grad=np.column_stack((g.sum(axis=0),g.T@z[j]))
                if j:g=(g@weights[j][:,1:])*(1-z[j]*z[j])
                v[j]=dtype(.9)*v[j]+dtype(.1)*grad
                sq[j]=dtype(.999)*sq[j]+dtype(.001)*grad*grad
                weights[j]-=eta*v[j]/(np.sqrt(sq[j])+epsilon)
        if ep in (1,2,5,10,20,40,60,80):checks[ep]=send(x[points])[-1].ravel()
    return checks
def prep(sp,seed,fold):
    ref=read(home/'outputs/DNN/matched'/sp/f'{seed}-{fold}.csv')
    rust=home/'native/cli-ann1/matched'/sp/str(seed)/'out'
    native={r['source_row']:r for r in read(rust/'samples.csv')}
    sheet=[native[str(i)] for i in range(2,2490)]
    train=[i for i,d in enumerate(sheet) if int(d['fold'])!=fold]
    pos=[int(r['source_row'])-2 for r in ref]
    assert all(int(sheet[j]['fold'])==fold for j in pos)
    actual=np.asarray([float(r['r_prediction'])for r in ref])
    baseline=np.asarray([float(native[r['source_row']]['oof_DNN'])for r in ref])
    model=json.loads((rust/f'folds/RUN{fold}/DNN/models.json').read_text())['fits'][0]
    variables=['bio3','bio4','bio7','bio11','bio12']
    raw=np.asarray([[float(r['var_'+k]) for k in variables] for r in sheet])
    scaled=(raw-np.array(model['scale']['mean']))/np.array(model['scale']['sd'])
    error=np.max(np.abs(scaled[train].std(axis=0,ddof=1)-1))
    assert error<1e-12
    y=np.array([int(i['response']) for i in sheet])
    return train,pos,actual,baseline,scaled,y
def analyze(sp='TenrecEcaudatus',seed=314,fold=5):
    train,pos,actual,baseline,scaled,y=prep(sp,seed,fold)
    initial,order=draw(seed+fold,len(train))
    src=np.asarray(train)[order]
    t1=run(np.float32,scaled,y,initial,src,pos)
    t2=run(np.float64,scaled,y,initial,src,pos)
    out=home/'checks'/f'{sp}_{seed}_{fold}'
    out.mkdir(exist_ok=True)
    diff=lambda x,z:float(np.abs(x-z).max())
    report=dict(species=sp,seed=seed,fold=fold,n_train=len(train),positive_train=int(y[train].sum()),
      n_test=len(pos),positive_test=int(y[pos].sum()),effective_seed=seed+fold,
      note='NumPy precision sensitivity probes are auxiliary only. Both the official R cito and Rust CLI results are computed separately. The two probes differ in numeric dtype; BLAS may also differ by dtype.',
      official_R_vs_Rust=diff(actual,baseline),probe_f64_vs_Rust=diff(t2[80],baseline),probe_f32_vs_R=diff(t1[80],actual),
      max_gap_by_epoch={k:diff(t1[k],t2[k]) for k in t1})
    rows=[dict(source_row=j+2,r_cito=actual[i],rust=baseline[i],numpy_f32=t1[80][i],numpy_f64=t2[80][i]) for i,j in enumerate(pos)]
    write(str(out/'precision.csv'),rows)
    tab=[dict(layer=i+1,position=j+1,weight=v)for i,(w,b)in enumerate(initial)for j,v in enumerate(np.r_[w.ravel(),b])]
    write(str(out/'native_stream.csv'),tab)
    np.savetxt(out/'permutations.csv',order+1,delimiter=',',fmt='%d')
    if (out/'r_stream.csv').exists():
        rv=read(out/'r_stream.csv')
        assert len(rv)==len(tab)
        report['max_initialization_difference']=max(abs(float(k['weight'])-float(r['weight']))for k,r in zip(rv,tab))
        rm=np.loadtxt(out/'r_permutations.csv',delimiter=',',dtype=int)
        assert rm.shape==order.shape
        report['permutation_mismatches']=int((rm!=order+1).sum())
        report['permutation_indices']=int(rm.size)
        records=read(out/'r_rng_replay.csv')
        report['actual_epoch_end_states_checked']=len(records)
        report['actual_epoch_end_states_equal']=sum(r['same_rng']=='TRUE'for r in records)
        actual_init=[]
        for j,(m,b)in enumerate(initial,1):
            values=np.array([float(v["weight"])for v in rv if int(v["layer"])==j],dtype=np.float32)
            actual_init.append((values[:m.size].reshape(m.shape),values[m.size:]))
        aligned_init=run(np.float64,scaled,y,actual_init,src,pos)
        report["max_vs_f64_if_switch_to_actual_torch_initial_weights"]={ep:diff(t2[ep],aligned_init[ep]) for ep in t2}
        report["actual_weights_f64_vs_R_80"]=diff(aligned_init[80],actual)
        report["R_trajectory_checks"]={}
        for ep in t1:
            file=out/("r_epoch_"+str(ep)+".csv")
            if file.exists():
                rows=read(file)
                assert [int(r["source_row"])for r in rows]==[j+2 for j in pos]
                values=np.array([float(r["prediction"])for r in rows])
                report["R_trajectory_checks"][ep]=dict(probe_f32=diff(values,t1[ep]),probe_f64=diff(values,t2[ep]),probe_f64_shared_start=diff(values,aligned_init[ep]))
    report['rng_note']='torch_randperm vectors come from a cloned initial Torch RNG state before the training iterator. Check equality of all 80 generated permutations, assuming no extra random draws in this zero-dropout network; this alone is not a trace of each batch.'
    (out/'precision.json').write_text(json.dumps(report,indent=2))
    print(report)
if __name__=='__main__':analyze()
