options(warn=1,digits=16)
suppressPackageStartupMessages(library(biomod2))
stopifnot(packageVersion("biomod2")==package_version("4.3-4-9"))
args=commandArgs(TRUE)
stopifnot(length(args)==3L)
base=normalizePath(args[1])
masks=normalizePath(args[2])
root=normalizePath(args[3])
v=c("temp","precip","cover_agri","cover_water","cover_wet","sdiv_hab")
for(kind in c("count","abundance","relative","ordinal","multiclass")){
  dest=file.path(root,kind)
  stopifnot(dir.create(dest))
  setwd(dest)
  tab=read.csv(file.path(base,kind,"stoc.csv"))
  y=switch(kind,ordinal=ordered(tab$response+1L),multiclass=factor(tab$response+1L),tab$response)
  fm=BIOMOD_FormatingData(resp.name="STOC",resp.var=y,resp.xy=tab[,c("longitude","latitude")],
          expl.var=tab[,v],data.type=kind,filter.raster=FALSE,seed.val=42)
  for(method in c("kfold","random","block")){
    if(method=="block"){
      cal=!as.matrix(read.csv(file.path(masks,paste0("masks-",kind,".csv")))[,paste0("block_",1:4)])
      colnames(cal)=paste0("_allData_RUN",1:4)
    }else{
      cal=as.matrix(read.csv(file.path(masks,paste0(kind,"-",method,"-42.csv")),check.names=FALSE))==1
    }
    model=BIOMOD_Modeling(fm,modeling.id=method,models="CTA",CV.strategy="user.defined",
      CV.user.table=cbind(cal,"_allData_allRun"=TRUE),CV.do.full.models=FALSE,OPT.strategy="default",weights=rep(1,nrow(tab)),
      metric.eval=if(is.factor(y))"Accuracy" else "RMSE",seed.val=42,nb.cpu=1,do.progress=FALSE)
    ids=get_built_models(model)
    stopifnot(length(ids)==ncol(cal)+1L,!anyNA(ids))
    preds=get_predictions(model)
    if(is.factor(y))preds$pred=as.numeric(as.character(preds$pred))-1
    stopifnot(nrow(preds)==length(ids)*nrow(tab),all(is.finite(preds$pred)))
    write.csv(preds,paste0(method,".csv"),row.names=FALSE)
    cat("FITTED",kind,method,length(ids),"\n")
  }
}
