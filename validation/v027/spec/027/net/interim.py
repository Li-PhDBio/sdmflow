from native import *
import gzip
def load_native(k):
    p=Path(f'native_cli-ann1_{k}_oof.csv')
    return {(r['species'],int(r['seed']),r['source_row']):r for r in read(p)}
def calculate():
    gt=home/'outputs/DNN/matched'
    native=load_native('matched')
    records=[]
    for f in sorted(gt.glob('*/*.csv')):
        sample=read(f)
        if not sample:continue
        sp=sample[0]['species'];seed=int(sample[0]['seed']);k=int(sample[0]['fold'])
        ref=[native[(sp,seed,row['source_row'])] for row in sample]
        assert all(int(z['fold'])==k and int(z['observed'])==int(row['observed']) for row,z in zip(sample,ref))
        y=np.array([int(z['observed']) for z in sample],dtype=bool)
        p=np.array([float(z['r_prediction'])for z in sample])
        q=np.array([float(z['rust_prediction'])for z in ref])
        records.append(dict(algorithm='DNN',species=sp,seed=seed,fold=k,n=len(p),**score(y,p,q)))
    if records:
        write('interim_dnn_by_fold.csv',records)
        print('folds',len(records),'minimum Pearson', min(r['pearson']for r in records),'maximum AUC difference',max(r['auc_diff']for r in records),'maximum absolute error',max(r['max_abs']for r in records))
    return records
if __name__=='__main__':calculate()
