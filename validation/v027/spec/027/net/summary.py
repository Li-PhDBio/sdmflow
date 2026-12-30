"""Aggregate only complete, identity-matched five-fold comparisons."""
from native import *
from score import evaluate,ref
import contextlib,re,statistics
from datetime import datetime,timezone
def fileinfo(file):
    return dict(path=str(file),bytes=file.stat().st_size,sha256=sha(file))
def collect(prefix,a,profile='matched'):
    detail=home/(prefix+'_by_seed.csv')
    report=home/(prefix+'_by_species.csv')
    if not detail.exists():return dict(completed_fits=0)
    group=[r for r in read(detail) if r['algorithm']==a and r['profile']==profile]
    per_sp=[r for r in read(report) if r['algorithm']==a and r['profile']==profile]
    if not group:return dict(completed_fits=0)
    assert len(set((r['species'],r['seed'])for r in group))==len(group)
    result=[]
    for rec in per_sp:
        items=[r for r in group if r['species']==rec['species']]
        assert int(rec['seeds'])==len(items)
        result.append(dict(species=rec['species'],seeds=[int(r['seed'])for r in items],
            mean_abs_auc_difference=float(rec['mean_abs_auc']),
            min_pearson=float(rec['min_pearson']) if rec['min_pearson'] else None,
            mean_absolute_error=float(rec.get('mean_mae',rec.get('mae'))),
            max_abs_error=float(rec['max_abs']),passed=(rec['passed']=='True')if len(items)==3 else None))
    return dict(completed_fits=len(group)*5,n_predictions=2488*len(group),
      species_passed=sum(i['passed']is True for i in result),species_evaluable=sum(i['passed']is not None for i in result),
      max_species_mean_abs_auc_diff=max(i['mean_abs_auc_difference'] for i in result),
      min_pearson=min(i['min_pearson']for i in result)if all(i['min_pearson']is not None for i in result)else None,
      mean_abs_error=statistics.mean(float(r['mae'])for r in group),
      max_abs_error=max(float(r['max_abs'])for r in group),
      mean_R_AUC=statistics.mean(float(r['r_auc'])for r in group),mean_Rust_AUC=statistics.mean(float(r['rust_auc'])for r in group),
      per_species=result,by_seed=detail.name,by_species=report.name)
def seed_info():
    desc={'base_seeds':[42,314,2718],'rule':'Base seed + k for held-out fold k=1..5, base seed for the optional full fit. Each R nnet fit calls set.seed(seed+k), each cito fit also calls torch_manual_seed(seed+k).','source':'oracle.R and project/training.rs::task'}
    p=home/'checks/seed_check.csv'
    if p.exists():
        items=read(p)
        desc.update(first_step_GuloGulo={'models':len(items),'coefficients':sum(int(r['coefficient_count'])for r in items),
            'max_abs_after_one':max(float(r['max_abs_after_one'])for r in items),'evidence':str(p)})
    return desc
def conv():
    fits=[p for f in Path('native/cli-ann1/ann').glob('*/*/fits.json') for p in json.loads(f.read_text())]
    rfits=[line.split() for p in Path('logs').glob('ANN_matched_*.log') for line in p.read_text().splitlines() if line.startswith("OK ANN matched ")]
    assert len(fits)==108 and len(rfits)==90
    return dict(native_includes_full=True,native_total=len(fits),native_converged=sum(i['converged']for i in fits),
        max_accepted_steps=max(i['steps'] for i in fits),r_folds=len(rfits),r_nnet_return_code_zero=sum(i[8]=='0'for i in rfits))
def make():
    profile='matched'
    old=json.loads(Path('/work/spec/all14/replays/final026/defaults.json').read_text())['defaults']['parameters']
    artifact='cli-ann1'
    runs={}
    with Path("logs/refresh.log").open("w")as stream,contextlib.redirect_stdout(stream):
        evaluate(ref,'baseline026')
        for a,kind in [('ANN','ann'),('DNN','matched')]:
            path=home/f'native_{artifact}_{kind}_oof.csv'
            items=read(path)
            for v in items:v['seed']=int(v['seed'])
            reduce(artifact,kind,items)
            old_profile={k:old[k]for k in old if k.startswith(a.lower()) or k in ('epochs','decay','learning_rate','batch','torch_cpu')}
            old_profile.update(actual_epochs=80,sd='training population',actual_activation='tanh',actual_optimizer='Adam')
            prefix=f'native_{artifact}_{kind}'
            runs[a]={'default026_parameters':old_profile,
             'default026_vs_R':collect('baseline026',a),
             'paired_parameters':plan(kind)[1]['parameters'],
             'paired_vs_R':collect(prefix,a),
             'rust_oof':path.name}
    runs['ANN'].update(reference_model='R nnet::nnet 7.3-17, numeric binary response, single sigmoid hidden layer of 6 units, sigmoid output, entropy=FALSE, decay=.05 on all weights and biases, sum of squared errors, maxit=300, no secondary calibration.',
      input='Within-fold population SD as in validation/networks.R. Raw and sample-SD fits use the same optimizer, parameters and seeds.',
      backend='nnet uses C routines and R vmmin. Rust implements a separate dense inverse-BFGS solver with/without case weights, nnet-style sigmoid clipping, uniform initialization on [-.7,.7] and 1000 coefficients maximum. nnet maxit counts the initial evaluation. Raw ANN prior to 0.27 used a tanh hidden layer, Adam mini-batches and logistic cross-entropy with a different decay convention.',
      convergence=conv(),opt_in_without_decay_or_epochs=json.loads(Path('checks/defaults.json').read_text()),
      opt_in_note='The nnet flag alone inherited decay=.0005, epochs=100 on cli-ann1. All 18 GuloGulo models hit the limit. An explicit paired recipe uses .05 and 300.',
      controls={mode:{'original_vs_R':collect('baseline026','ANN',mode),'paired_vs_R':collect('native_cli-ann1_ann','ANN',mode)}for mode in ['raw','sample']})
    runs['DNN'].update(reference_model='R cito::dnn 1.2.1, loss=binomial (logit), hidden=(16,8), tanh, Adam lr=.01, epochs=80, batchsize=32, lambda=0, CPU, ce=FALSE, no post-fit calibration.',
      input='Within-fold sample SD, reproducing the final scale() in biomod2; scaling twice with the same training subset cancels the earlier population-SD denominator. No use of held-out rows in scaling.',
      backend='Official R torch 0.17.0 with Lantern and LibTorch 2.8.0+cpu uses C++ tensors, float32 affine operators, autograd, Torch Adam and shuffled data loader. Native Rust reuses its existing CPU-compatible random stream, deterministic permutation, f64 manual backpropagation and bias-corrected Adam. No libtorch, R or Python dependency in product. No bitwise equivalence claim.',
      original_to_paired='Original DNN already uses 16/8 tanh, 80 epochs, Adam, lr=.01 and batch=32 at this sample size. Paired enables torch_cpu, sets decay=0 and uses sample rather than population SD.',
      validation_binary_cito='validation/binary_cito.R defines separate SELU (50,50), SGD, 100 epochs and round(.1*n_train) batches at lr=.01 or .001. This is not the primary matched tanh recipe.')
    p=home/'sensitivity.json'
    if p.exists():runs['DNN']['scale_controls']=json.loads(p.read_text())
    runs['DNN']['precision_diagnostics']=[json.loads(p.read_text())for p in sorted(Path("checks").glob("*_*_*/precision.json"))]
    versionfile=home/'versions.json'
    output=dict(generated_utc=datetime.now(timezone.utc).isoformat(),
        status="complete" if all(r['paired_vs_R']['completed_fits']==90 for r in runs.values())else "partial",
        scope="Direct R package calls, not an end-to-end BIOMOD_Modeling run. No 0..1000 rounding. Numeric response, empirical held-out predictions only. No model selection on held-out rows. Screening tests agreement, not biological validity.",
        reference=dict(R="4.1.2",runtime_versions=json.loads(versionfile.read_text()) if versionfile.exists()else {'nnet':'7.3-17','cito':'1.2.1','torch':'0.17.0'},
            used_archive='archive-nnet_7.3-17.tar.gz matches the version of Ubuntu r-cran-nnet. CRAN nnet_7.3-21 and ppm torch source are inspected only.',
            dependencies='sources.json records actual HTTPS source URLs, SHA-256 and bytes. Binary CPU distribution MD5 checked against its own PACKAGES.gz. The installed wrapper is compiled from CRAN torch 0.17.0.',
            install_incident='The R 4.5.3 precompiled torchpkg.so failed on R 4.1.2 with undefined R_getVarEx. The QA-only wrapper was compiled for R 4.1.2 from CRAN. The official CPU distribution supplies only LibTorch and Lantern runtime libraries through the private lib/torch/lib symlink. TORCH_HOME points to the new package. torch_is_installed() and actual cito training verified.',
            urls=['https://stat.ethz.ch/R-manual/R-devel/library/nnet/html/nnet.html','https://citoverse.github.io/cito/reference/dnn.html','https://torch.mlverse.org/docs/articles/installation.html','https://raw.githubusercontent.com/biomodhub/biomod2/master/R/biomod2_classes_0.R','https://raw.githubusercontent.com/biomodhub/biomod2/master/R/bm_RunModelsLoop.R']),
        design=dict(species=species,rows_per_species=2488,source=str(root/'matrix_raw'),reference_observations='/work/spec/next/public6_r2/<species>/observations.csv',
           layers=[str(f)for f in layers],cv='user',folds=5,weights='uniform',sample_unit='species + seed + source_row, source_row=2..2489; fold and observed verified',seeding=seed_info(),
           comparison='Each species passes if the mean absolute paired OOF AUC difference over 3 seeds is <=0.03 and the minimum Pearson correlation over these 3 pairs is >=0.90. Tied ranks receive midranks. No score rounding. No pooling across species for decisions.'),
        runs=runs,artifacts={str(f):fileinfo(f)for f in [ref,root/artifact,home/'r_oof.csv',home/'sources.json',home/'oracle.R',home/'native.py',home/'score.py']})
    output['reference']['locator']={
        'nnet 7.3-17':{'R/nnet.R':{'nnet.formula':19,'nnet.default':75,'predict.nnet':179},'src/nnet.c':{'VR_nntest':117,'sigmoid':158,'fpass':188,'bpass':253,'fminfn':327,'fmingr':349,'VR_dovm':436,'vmmin_call':446}},
        'cito 1.2.1':{'R/dnn.R':{'dnn':228,'predict.citodnn':997},'R/model.R':{'build_dnn':65},'R/training.R':{'train_model':1},'R/utils.R':{'binomial_loss':498},'R/optimizer.R':{'get_optimizer':145}},
        'torch 0.17.0':{'R/nn-linear.R':{'nn_linear':57,'weight_initialization':73,'bias_initialization':77},'R/nnf-linear.R':{'nnf_linear':12},'R/utils-data-sampler.R':{'torch_randperm':90},'R/optim-adam.R':{'optim_adam':32,'moment_updates':83,'bias_correction':93,'parameter_step':97},'R/optim-sgd.R':{'optim_sgd':57}},
        'biomod2 4.3-4-8 CRAN source only':{'R/biomod2_classes_0.R':{'DNNloss_binomial':196},'R/bm_RunModelsLoop.R':{'DNN_scale_training_data':316,'DNN_store_scaling':394,'post_fit_scaling':528,'force_scaling_ANN':779}}
    }
    output['reference']['precision']='nnet uses C doubles. R torch orchestrates Adam updates, tensors and autograd through the torch C++ bridge and LibTorch CPU operations. The Rust CPU-compatible pathway emulates the random stream and order but computes activation and accumulated gradients in f64. Differences may accumulate. The comparison does not isolate a specific low-level rounding instruction.'
    output['reference']['library_environment']=dict(TORCH_HOME=str(home/'lib/torch'),R_LIBS_USER=os.environ.get('R_LIBS_USER'),TORCH_INSTALL='0',cpu_threads=1)
    output['reference']['profile_limits']='The repository validation scripts require biomod2 4.3-4-9. Here we ran direct package oracles and used biomod2 4.3-4-8 source for an API cross-check only. biomod2 ANN post-fit scaling and rounding are excluded. Cito ce=FALSE omits post-training conditional effects.'
    output['reference']['checks']={'runtime':'logs/runtime.log','sha256':'sources.json','R_calls':'oracle.R','full_seed_proof':'seed_reference.R','sample_identity_checks':'native.py','paired_scores':'score.py'}
    for name in ['small_verified','statistics_replay']:
        table=home/'checks'/(name+'.csv')
        if not table.exists():continue
        group=read(table)
        if name=='small_verified':
            output['synthetic_validation']={'scope':'60 rows; full-data fits only. Does not enter the public benchmark.', 'profiles':[]}
            for a,mode,n in sorted({(r['algorithm'],r['sd_type'],int(r['epochs'])) for r in group}):
                items=[float(r['absolute_difference'])for r in group if (r['algorithm'],r['sd_type'],int(r['epochs']))==(a,mode,n)]
                output['synthetic_validation']['profiles'].append(dict(method=a,scale=mode,steps=n,rows=len(items),max_abs_error=max(items)))
        if name=='statistics_replay':
            output['independent_metric_replay']={'engine':'R rank, Pearson, mean absolute error and maximum error recomputed from row-aligned predictions','groups':len(group),'max_discrepancy':max(max(float(r['max_paired_difference']),float(r['max_original_difference']))for r in group)}
    temporary=home/'summary.partial'
    temporary.write_text(json.dumps(output,ensure_ascii=False,indent=2,allow_nan=False))
    temporary.rename(home/'summary.json')
    print(output['status'],[(a,r['paired_vs_R']['completed_fits'])for a,r in runs.items()])
    print(runs['ANN']['convergence'])
if __name__=='__main__':make()
