args=commandArgs(TRUE)
stopifnot(length(args) %in% c(3,4),dir.exists(args[1]),dir.exists(args[2]),dir.exists(args[3]))
diagnostic=length(args)==4
if(diagnostic)stopifnot(identical(args[4],"--reference-layers"))
suppressPackageStartupMessages(library(terra))
base=normalizePath(args[1])
ref=normalizePath(args[2])
runs=normalizePath(args[3])
stopifnot(file.exists(file.path(ref,"excluded.txt")))
results=list()
check=function(actual,expected,tol,case){
  stopifnot(length(expected)>0,length(actual)==length(expected))
  mismatch=sum(is.finite(actual)!=is.finite(expected))
  common=is.finite(actual)&is.finite(expected)
  maxerr=if (any(common)) max(abs(actual[common]-expected[common])) else Inf
  results[[case]] <<- data.frame(case=case,n=sum(common),mask=mismatch,error=maxerr,tolerance=tol,passed=mismatch==0&&maxerr<=tol)
}
metrics=read.csv(file.path(ref,"eval.csv"),check.names=FALSE)
stopifnot(nrow(metrics)==20)
runscores=jsonlite::fromJSON(file.path(runs,"all","metrics.json"),simplifyVector=FALSE)
for(i in seq_len(nrow(metrics))){
  v=metrics[i,]
  f=as.integer(sub("RUN","",v$run))
  stats=runscores[[v$algo]]$folds[[f]]
  stopifnot(stats$fold==f)
  k=if(v$metric.eval=="AUCroc") "auc" else "tss"
  native=stats$selection[[k]]
  for(field in c("cutoff","calibration","validation")){
    compare=v[[field]]
    if(field=="cutoff")compare=compare/1000
    check(native[[field]],compare,1e-10,paste(v$full.name,k,field,sep="/"))
  }
}
for(period in c("current","future")){
  grid=rast(file.path(base,period,"bio3.tif"))
  check_raster=function(filename,expected,tol,key){
    x=rast(filename)
    stopifnot(compareGeom(grid,x))
    check(values(x,mat=FALSE),expected,tol,key)
  }
  single=read.csv(file.path(ref,paste0(period,"-members.csv")),check.names=FALSE)
  stopifnot(ncol(single)==10)
  for(n in names(single)){
    file=paste0(sub("GuloGulo_allData_","PA1_",n),".tif")
    check_raster(file.path(runs,"all","ensembles","all",period,file),single[[n]],if(endsWith(n,"_SRE"))0 else 1e-6,paste(period,n))
  }
  for(by in c("all","PA+run","algo")){
    target=read.csv(file.path(ref,paste0(period,"-",by,".csv")),check.names=FALSE)
    stopifnot(ncol(target)==switch(by,all=7L,"PA+run"=35L,algo=13L))
    for(n in names(target)){
      split=strsplit(n,"_",fixed=TRUE)[[1]]
      group=switch(by,all="all",algo=split[5],"PA+run"=paste0("PA1_",split[4]))
      method=sub("ByAUCroc","",split[2],fixed=TRUE)
      layer=switch(method,EMmean="mean",EMmedian="median",EMwmean="weighted",EMca="committee",method)
      if(diagnostic && method=="EMca")layer="reference_committee"
      if(diagnostic && method=="EMwmean")layer="reference_weighted"
      tol=switch(method,EMciInf=0,EMciSup=0,EMcv=2e-5,1e-6)
      check_raster(file.path(runs,by,"ensembles",group,period,paste0(layer,".tif")),target[[n]],tol,paste(period,by,n,sep="/"))
    }
  }
  absent=rast(file.path(runs,"algo","ensembles","SRE",period,if(diagnostic)"reference_weighted.tif" else "weighted.tif"))
  stopifnot(all(is.na(values(absent))))
}
r=do.call(rbind,results)
write.csv(r,file.path(runs,if(diagnostic)"reference-comparison.csv" else "comparison.csv"),row.names=FALSE)
print(table(r$passed))
if(any(!r$passed))print(head(r[!r$passed,],20))
stopifnot(nrow(r)==190,all(r$passed))
cat("FOLD AND ENSEMBLE RESULTS VERIFIED\n")
