# Reference-only run. Use the same observations, covariates and folds as real_data.R.
options(warn=1,digits=16)
suppressPackageStartupMessages(library(biomod2))
stopifnot(packageVersion("biomod2")==package_version("4.3-4-9"))
args=commandArgs(TRUE)
stopifnot(length(args)>=3L)
base=normalizePath(args[1])
root=normalizePath(args[2])
ref=read.csv(file.path(base,"reference_continuous.csv"))
obs=read.csv(file.path(base,"observations.csv"))
stopifnot(all(obs$presence==ref$resp),all(obs$fold==ref$fold))
env=ref[,c("bio3","bio4","bio7","bio11","bio12")]
xy=obs[,c("longitude","latitude")]
# A decimal CSV round trip can move observations across an exact split midpoint.
# Use original TIFF values for forest training on both sides.
if(any(args[-c(1,2)] %in% c("RF","RFd")) || length(args)==2L){
  rasters=terra::rast(file.path(base,"current",paste0(names(env),".tif")))
  names(rasters)=names(env)
  original=terra::extract(rasters,xy)[,-1]
  stopifnot(identical(names(original),names(env)),max(abs(as.matrix(original-env)))<1e-8)
  cat("CSV roundtrip maximum absolute difference",max(abs(as.matrix(original-env))),"\n")
}
cal=sapply(1:5,function(k)obs$fold!=k)
colnames(cal)=paste0("_allData_RUN",1:5)
cal=cbind(cal,"_allData_allRun"=rep(TRUE,nrow(obs)))
failures=c()
for (algo in args[-c(1,2)]) {
  work=file.path(root,algo)
  stopifnot(dir.create(work))
  setwd(work)
  fm=BIOMOD_FormatingData(resp.name="GuloGulo",resp.var=ref$resp,resp.xy=xy,expl.var=if(algo%in%c("RF","RFd")) original else env,seed.val=42)
  for(seed in if(algo%in%c("RF","RFd","XGBOOST","GBM")) c(42L,314L,2718L) else 42L) {
    key=paste0("bigboss",seed)
    tryCatch({
      m=BIOMOD_Modeling(fm,modeling.id=key,models=algo,CV.strategy="user.defined",
          CV.user.table=cal,CV.do.full.models=FALSE,OPT.strategy="bigboss",metric.eval=c("TSS","AUCroc"),
          weights=rep(1,nrow(obs)),var.import=0,nb.cpu=1,seed.val=seed,do.progress=FALSE)
      ids=get_built_models(m)
      stopifnot(length(ids)==6L,!anyNA(ids))
      pred=get_predictions(m)
      stopifnot(nrow(pred)==6L*nrow(obs),all(is.finite(pred$pred)),all(pred$pred>=0 & pred$pred<=1000))
      saveRDS(get_options(m),paste0(key,"-settings.rds"))
      write.csv(pred,paste0(key,"-pred.csv"),row.names=FALSE)
      write.csv(get_evaluations(m),paste0(key,"-scores.csv"),row.names=FALSE)
      if(algo=="GBM"){
        loaded=BIOMOD_LoadModels(m)
        for(name in loaded)cat("BEST",key,name,get(name)@n.trees_optim,"\n")
      }
      cat("VERIFIED",algo,seed,nrow(pred),"\n")
    },error=function(e){
      message("FAILED ",algo," ",seed," ",conditionMessage(e))
      failures<<-c(failures,paste(algo,seed))
    })
  }
}
if(length(failures))stop(paste(failures,collapse=", "))
