options(warn=1,digits=16)
args=commandArgs(TRUE)
stopifnot(length(args)>=2)
dir=normalizePath(args[1])
out=normalizePath(args[2])
setwd(out)
suppressPackageStartupMessages(library(biomod2))
stopifnot(packageVersion("biomod2")==package_version("4.3-4-9"))
ref=read.csv(file.path(dir,"reference_continuous.csv"))
obs=read.csv(file.path(dir,"observations.csv"))
stopifnot(all(obs$presence==ref$resp),all(obs$fold==ref$fold))
env=ref[,c("bio3","bio4","bio7","bio11","bio12")]
x=obs[,c("longitude","latitude")]
# A decimal CSV round trip can move observations across an exact split midpoint.
# Use original TIFF values for forest training on both sides.
if(any(args[-c(1,2)] %in% c("RF","RFd")) || length(args)==2L){
  rasters=terra::rast(file.path(dir,"current",paste0(names(env),".tif")))
  names(rasters)=names(env)
  original=terra::extract(rasters,x)[,-1]
  stopifnot(identical(names(original),names(env)),max(abs(as.matrix(original-env)))<1e-8)
  cat("CSV roundtrip maximum absolute difference",max(abs(as.matrix(original-env))),"\n")
}
cal=sapply(1:5,function(k)obs$fold!=k)
colnames(cal)=paste0("_allData_RUN",1:5)
cal=cbind(cal,"_allData_allRun"=rep(TRUE,nrow(cal)))
models=if(length(args)>2) args[3:length(args)] else c("CTA","RF","RFd","GBM","XGBOOST","MAXNET","MARS","FDA","ANN","GAM")
failures=c()
for (algo in models) {
  fm=BIOMOD_FormatingData(resp.name="GuloGulo",resp.var=ref$resp,resp.xy=x,expl.var=if(algo%in%c("RF","RFd")) original else env,seed.val=42)
  for (seed in c(42,314,2718)){
    key=paste0(algo,"_",seed)
    if(file.exists(paste0(key,"-complete.txt"))) next
    cat("BEGIN",key,"\n")
    tryCatch({
      model=BIOMOD_Modeling(fm,modeling.id=key,models=algo,CV.strategy="user.defined",CV.user.table=cal,CV.do.full.models=FALSE,OPT.strategy="default",metric.eval=c("TSS","AUCroc"),weights=rep(1,nrow(obs)),var.import=0,nb.cpu=1,seed.val=seed,do.progress=FALSE)
      ids=get_built_models(model)
      stopifnot(length(ids)==6)
      m=get_evaluations(model)
      pred=get_predictions(model)
      stopifnot(nrow(m)>0,nrow(pred)>0)
      write.csv(m,paste0(key,"-metrics.csv"),row.names=FALSE)
      write.csv(pred,paste0(key,"-pred.csv"),row.names=FALSE)
      writeLines(ids,paste0(key,"-complete.txt"))
      cat("PASS",key,"\n")
    },error=function(e) {
      message("FAILED ",key,": ",conditionMessage(e))
      failures<<-c(failures,key)
    })
  }
}
if (length(failures)) stop(paste(failures,collapse=", "))
print("ALL REFERENCE MODELS COMPLETE")
