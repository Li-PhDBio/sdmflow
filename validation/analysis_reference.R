options(digits=16,warn=1)
suppressPackageStartupMessages(library(biomod2))
stopifnot(packageVersion("biomod2")==package_version("4.3-4-9"))
args=commandArgs(TRUE)
stopifnot(length(args)==2,dir.exists(args[1]),dir.exists(args[2]))
dest=normalizePath(args[2])
setwd(args[1])
m=get(load("GuloGulo/GuloGulo.comparison.models.out"))
ids=BIOMOD_LoadModels(m,run="allRun")
stopifnot(length(ids)==2)
env=get_formal_data(m,"expl.var")
print(dim(env))
for (name in ids) {
  fit=get(name)
  tab=bm_VariablesImportance(fit,expl.var=env,nb.rep=20,seed.val=42,do.progress=FALSE)
  stopifnot(nrow(tab)==100)
  print(aggregate(var.imp~expl.var,tab,mean))
  write.csv(tab,file.path(dest,paste0(name,"-importance.csv")),row.names=FALSE)
}
for(b in c(FALSE,TRUE)){
  x=bm_PlotResponseCurves(m,models.chosen=ids,fixed.var="mean",do.bivariate=b,do.plot=FALSE,do.progress=FALSE)
  print(names(x))
  df=x[[which(vapply(x,is.data.frame,logical(1)))[1]]]
  print(dim(df))
  print(head(df))
  write.csv(df,file.path(dest,if(b)"surface.csv" else "curves.csv"),row.names=FALSE)
}
a=bm_ModelAnalysis(m,models.chosen=ids,do.plot=FALSE)
print(names(a))
for(n in names(a)){
 if(is.data.frame(a[[n]])){
   print(head(a[[n]]))
   write.csv(a[[n]],file.path(dest,paste0("diagnostic-",n,".csv")),row.names=FALSE)
 }
}
data("ODMAP",package="biomod2")
write.csv(ODMAP,file.path(dest,"odmap.csv"),row.names=FALSE,na="")
cat("ANALYSIS COMPLETE\n")
