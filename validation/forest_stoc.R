# Row-preserving comparison using round-trip-safe explanatory variables.
options(warn=1,digits=16)
suppressPackageStartupMessages(library(biomod2))
stopifnot(packageVersion("biomod2")==package_version("4.3-4-9"))
args=commandArgs(TRUE)
stopifnot(length(args)>=2)
base=normalizePath(args[1])
root=normalizePath(args[2])
v=c("temp","precip","cover_agri","cover_water","cover_wet","sdiv_hab")
for(kind in args[-c(1,2)]){
  work=file.path(root,kind)
  stopifnot(dir.create(work))
  setwd(work)
  tab=read.csv(file.path(base,kind,"stoc.csv"))
  y=switch(kind,ordinal=ordered(tab$response+1L),multiclass=factor(tab$response+1L),tab$response)
  x=tab[,v]
  output=tab
  for(n in c(v,"longitude","latitude","response")) output[[n]]=sprintf("%.17g",tab[[n]])
  write.csv(output,"stoc.csv",row.names=FALSE,quote=FALSE)
  check=read.csv("stoc.csv")
  stopifnot(all(as.matrix(x)==as.matrix(check[,v])),all(check$response==tab$response))
  fm=BIOMOD_FormatingData(resp.name="STOC",resp.var=y,resp.xy=tab[,c("longitude","latitude")],
       expl.var=x,data.type=kind,filter.raster=FALSE,seed.val=42)
  cal=sapply(1:5,function(k)tab$fold!=k)
  colnames(cal)=paste0("_allData_RUN",1:5)
  cal=cbind(cal,"_allData_allRun"=TRUE)
  for(seed in c(42L,314L,2718L)){
    key=paste0("RF-default-",seed)
    m=BIOMOD_Modeling(fm,modeling.id=key,models="RF",CV.strategy="user.defined",CV.user.table=cal,
        CV.do.full.models=FALSE,OPT.strategy="default",weights=rep(1,nrow(tab)),
        metric.eval=if(is.factor(y)) "Accuracy" else "RMSE",seed.val=seed,nb.cpu=1,do.progress=FALSE)
    ids=get_built_models(m)
    stopifnot(length(ids)==6L,!anyNA(ids))
    preds=get_predictions(m)
    if(is.factor(y))preds$pred=as.numeric(as.character(preds$pred))-1
    stopifnot(all(is.finite(preds$pred)),nrow(preds)==6*nrow(tab))
    write.csv(preds,paste0(key,"-pred.csv"),row.names=FALSE)
    if(is.factor(y)){
      for(a in BIOMOD_LoadModels(m)){
        fit=get_formal_model(get(a))
        probs=predict(fit,x,type="prob")
        stopifnot(ncol(probs)==3L)
        write.csv(round(500*probs),paste0(key,"-",a,"-votes.csv"),row.names=FALSE)
      }
    }
    cat("VERIFIED",kind,seed,nrow(preds),"\n")
  }
}
