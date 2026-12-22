# Small deterministic parity tests for the randomForest backend.
options(warn=1,digits=16)
suppressPackageStartupMessages(library(randomForest))
stopifnot(packageVersion("randomForest")==package_version("4.7-1.2"))
args=commandArgs(TRUE)
stopifnot(length(args)==1L,dir.exists(args[1]))
setwd(args[1])
i=0:89
x=data.frame(a=i%%13,b=(7*i+2)%%19,c=(i*i+5*i)%%23)
y=as.integer((i*31+3)%%17<6)
z=as.integer((i*31+3)%%17%%3)
w=1+i%%4
write.csv(data.frame(x,y,z,w),"inputs.csv",row.names=FALSE)
oracle=file("forest_votes.txt","wt")
for(k in c("binary","down","multi","weighted")){
 labels=if(k=="multi")factor(z) else factor(y)
 weight=if(k=="weighted")w else rep(1,length(i))
 for(m in c(1,2)){
  id=paste0(k,"-",m)
  set.seed(42)
  size=if(k=="down")rep(min(table(labels)),2) else nrow(x)
  fit=randomForest(x,labels,ntree=25,mtry=m,nodesize=if(m==1)1 else 5,
                   sampsize=size,weights=weight,strata=labels,keep.inbag=TRUE)
  values=predict(fit,x,predict.all=TRUE)$individual
  for (t in seq_len(ncol(values)))writeLines(paste(id,t,paste0(values[,t],collapse="")),oracle)
  write.csv(values,paste0(id,".csv"),row.names=FALSE)
  write.csv(fit$inbag,paste0(id,"-bag.csv"),row.names=FALSE)
  for(t in 1:3)write.csv(getTree(fit,t),paste0(id,"-tree",t,".csv"),row.names=FALSE)
  cat("REFERENCE",id,nrow(values),ncol(values),"\n")
 }
}
close(oracle)
out=file("forest_regression.txt","wt")
for (m in 1:2){
  for(case in c("integer","fraction","weighted")){
    target=if(case=="fraction")((i*13)%%17)/19 else (i*13)%%17
    weight=if(case=="weighted")w else rep(1,length(i))
    set.seed(42)
    fit=randomForest(x,target,ntree=25,mtry=m,nodesize=5,weights=weight)
    for(t in 1:3)write.csv(getTree(fit,t),paste0(case,"-",m,"-tree",t,".csv"),row.names=FALSE)
    pred=predict(fit,x)
    writeLines(paste(case,m,paste(sprintf("%.17g",pred),collapse=" ")),out)
  }
}
close(out)
