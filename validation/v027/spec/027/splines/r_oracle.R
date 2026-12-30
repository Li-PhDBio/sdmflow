# Standalone R-package oracles. Model inputs and folds come from the frozen public matrices.
options(stringsAsFactors=FALSE,digits=17,warn=1)
suppressPackageStartupMessages(library(mgcv))
suppressPackageStartupMessages(library(earth))
suppressPackageStartupMessages(library(mda))
args=commandArgs(TRUE)
root='/work/spec/027'
out=file.path(root,'splines',args[1])
stopifnot(nzchar(args[1]),!file.exists(out))
dir.create(out)
fields=c('bio3','bio4','bio7','bio11','bio12')
form=as.formula(paste('observed ~',paste(fields,collapse='+')))
gam0=as.formula(paste('observed ~',paste(sprintf('s(%s)',fields),collapse='+')))
gamps=as.formula(paste('observed ~',paste(sprintf("s(%s,bs='ps',k=10,m=c(2,2))",fields),collapse='+')))
save.models=TRUE
run_one=function(alg,train,test,profile,seed,saveprefix) {
  set.seed(seed)
  x=test[,fields]
  knots=NULL
  if (alg=='GAM' && profile=='matched') {
    knots=lapply(train[,fields],function(z) {
      a=range(z)
      a[1]+diff(a)*(-3:10)/7
    })
    for (v in fields) {
      x[[v]]=pmax(min(train[[v]]),pmin(max(train[[v]]),x[[v]]))
    }
    fit=mgcv::gam(gamps,data=train,family=binomial(),method='GCV.Cp',knots=knots,
          control=mgcv::gam.control(scalePenalty=FALSE),sp=rep(1,5))
    pred=predict(fit,newdata=x,type='response')
  }
  if (alg=='GAM' && profile=='package_default') {
    fit=mgcv::gam(gam0,data=train,family=binomial(),method='GCV.Cp')
    pred=predict(fit,newdata=x,type='response')
  }
  penalty=if(profile=='matched')1.5 else 2
  if (alg=='MARS') {
    fit=earth::earth(form,data=train,degree=1,nk=21,penalty=penalty,pmethod='backward',
                     glm=list(family=binomial()))
    pred=predict(fit,newdata=x,type='response')
  }
  if (alg=='FDA') {
    fit=mda::fda(form,data=train,method=mda::mars,degree=1,nk=21,penalty=penalty)
    pred=predict(fit,newdata=x,type='posterior')[,2]
  }
  if (seed==42 && save.models && alg!='GAM') {
    if (alg=='MARS') {
      df=fit$dirs; cuts=fit$cuts; keep=fit$selected.terms
    } else {
      df=fit$fit$factor; cuts=fit$fit$cuts; keep=fit$fit$selected.terms
    }
    if (!is.null(df) && !is.null(cuts)) write.csv(cbind(data.frame(term=seq_len(nrow(df)),selected=seq_len(nrow(df))%in%keep),df,cuts),paste0(saveprefix,'-basis.csv'),row.names=FALSE)
  }
  stopifnot(length(pred)==nrow(test),all(is.finite(pred)),min(pred)>=0,max(pred)<=1)
  list(pred=as.numeric(pred),effective=if(alg=='GAM') sum(fit$edf) else if(alg=='MARS')length(fit$selected.terms)else length(fit$fit$selected.terms))
}
algos=c('GAM','MARS','FDA')
seeds=c(42,314,2718)
files=list.files(file.path(root,'matrix_raw'),pattern='[.]csv$',full.names=TRUE)
if ('pilot'%in%args) {
  files=files[grepl('GuloGulo|ConnochaetesGnou',files)]
  seeds=42
}
result=file.path(out,'r_oof.csv')
diag=file.path(out,'fits.csv')
save.csv=function(rows,file) write.table(rows,file,row.names=FALSE,col.names=!file.exists(file),sep=',',append=file.exists(file),qmethod='double')
writeLines(c(capture.output(sessionInfo()),'--- parameters ---',capture.output(formals(mda::mars))),file.path(out,'session.txt'))
for (file in files) {
  data=read.csv(file)
  sp=sub('[.]csv$','',basename(file))
  stopifnot(nrow(data)==2488,identical(data$source_row,2:2489))
  for (alg in algos) for (profile in args[2]) for (seed in seeds) {
    tic=proc.time()
    cat('start',sp,alg,profile,seed,'\n');flush.console()
    z=data.frame(algorithm=alg,species=sp,seed=seed,source_row=data$source_row,fold=data$fold,observed=data$observed,r_prediction=NA_real_,profile=profile)
    for(k in 1:5){
      w=NULL;err=NULL
      te=data$fold==k
      prefix=file.path(out,paste(alg,sp,profile,k,sep='_'))
      fit=tryCatch(withCallingHandlers(run_one(alg,data[!te,],data[te,],profile,seed,prefix),warning=function(e){w<<-c(w,conditionMessage(e));invokeRestart('muffleWarning')}),error=function(e){err<<-conditionMessage(e);NULL})
      if(!is.null(fit))z$r_prediction[te]=fit$pred else cat('failure',k,err,'\n')
      save.csv(data.frame(algorithm=alg,species=sp,seed=seed,profile=profile,fold=k,n_train=sum(!te),n_val=sum(te),positive=sum(data$observed[!te]),effective=if(!is.null(fit))fit$effective else NA,ok=!is.null(fit),error=paste(err,collapse=' / '),warnings=paste(unique(w),collapse=' / ')),diag)
    }
    save.csv(z,result)
    cat('complete',sp,alg,profile,seed,round((proc.time()-tic)[3],2),sum(is.na(z$r_prediction)),'\n')
    flush.console()
  }
}
