options(warn=1)
suppressPackageStartupMessages(library(biomod2))
stopifnot(packageVersion("biomod2")==package_version("4.3-4-9"))
stopifnot(package_version(readRDS(system.file("Meta","package.rds",package="dismo"))$DESCRIPTION[["Version"]])==package_version("1.3-16"))
args=commandArgs(TRUE)
stopifnot(length(args)==1,dir.exists(args[1]))
setwd(args[1])
results=list()
for(n in c(23L,40L,57L,100L)){
  for(first in 0:1){
    x=as.numeric((seq_len(n)*7)%%11<5)
    if(first==1)x=1-x
    env=data.frame(a=seq_along(x),b=sin(seq_along(x)))
    m=BIOMOD_FormatingData(resp.name="Grouped",resp.var=x,expl.var=env,seed.val=42)
    for(seed in c(42L,314L,2718L)){
      for(method in c("random","kfold","sample")){
        for(t in 1:3){
          k=c(3L,4L,5L)[t]
          ratio=c(.5,.7,.8)[t]
          if(method=="sample"){
            z=matrix(bm_SampleBinaryVector(x,ratio,as.logical=TRUE,seedval=seed)$calibration,ncol=1)
          }else{
            z=bm_CrossValidation(m,method,nb.rep=3,perc=ratio,k=k,seed.val=seed,do.full.models=FALSE)
          }
          for(i in seq_len(if(method=="sample")1L else 3L)){
            v=if(method=="kfold")max.col(!z[,(i-1)*k+seq_len(k)],ties.method="first") else as.integer(!z[,i])
            stopifnot(length(v)==n,all(is.finite(v)))
            results[[length(results)+1]]=data.frame(n=n,first=first,method=method,k=k,ratio=ratio,seed=seed,run=i,response=paste(x,collapse=""),fold=paste(v,collapse=""))
          }
        }
      }
    }
  }
}
out=do.call(rbind,results)
stopifnot(nrow(out)==504)
write.csv(out,"sampling.csv",row.names=FALSE)
print(table(out$method))
cat("SAMPLING COMPLETE\n")
