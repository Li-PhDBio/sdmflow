# Read a locked real_data.R project without fitting again. Record both the
# reference plot tables and the inputs needed to independently verify grouping.
options(warn=1,digits=16)
suppressPackageStartupMessages(library(biomod2))
stopifnot(packageVersion("biomod2")==package_version("4.3-4-9"))
args=commandArgs(TRUE)
stopifnot(length(args)==2L)
dest=normalizePath(args[2])
stopifnot(length(list.files(dest))==0)
setwd(args[1])
m=get(load("GuloGulo/GuloGulo.comparison.models.out")[1])
names=BIOMOD_LoadModels(m)
stopifnot(length(names)==12L)
x=get_formal_data(m,"expl.var")
stopifnot(nrow(x)==2488L,ncol(x)==5L)
for (partition in c("calibration","validation")){
  for (level in c("algo","run","PA","full.name")){
    tab=bm_PlotEvalMean(m,metric.eval=c("TSS","AUCroc"),dataset=partition,group.by=level,do.plot=FALSE)$tab
    print(head(tab))
    stopifnot(nrow(tab)>0)
    write.csv(tab,file.path(dest,paste0(partition,"-",level,".csv")),row.names=FALSE,na="")
  }
}
write.csv(get_evaluations(m),file.path(dest,"scores.csv"),row.names=FALSE,na="")
metrics=c("POD","FAR","POFD","SR","ACCURACY","BIAS","AUCroc","AUCprg","TSS","KAPPA","OR","ORSS","CSI","ETS","BOYCE","MPA")
write.csv(data.frame(metric=metrics,target=vapply(metrics,get_optim_value,numeric(1))),
          file.path(dest,"targets.csv"),row.names=FALSE)
imp=do.call(rbind,lapply(names,function(name){
  fit=get(name)
  scores=bm_VariablesImportance(fit,expl.var=x,nb.rep=5,seed.val=42,do.progress=FALSE)
  stopifnot(nrow(scores)==25L)
  data.frame(full_name=name,scores)
}))
write.csv(imp,file.path(dest,"importance.csv"),row.names=FALSE)
cat("GROUP REFERENCE COMPLETE",nrow(imp),"\n")
