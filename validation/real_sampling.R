# Keep coordinates and input order from the pinned real_data.R run.
options(warn=1)
suppressPackageStartupMessages(library(biomod2))
stopifnot(packageVersion("biomod2")==package_version("4.3-4-9"))
args=commandArgs(TRUE)
stopifnot(length(args)==2L,dir.exists(args[2]))
input=read.csv(file.path(args[1],"observations.csv"))
env=read.csv(file.path(args[1],"reference_continuous.csv"))
stopifnot(nrow(input)==2488,all(env$resp==input$presence))
setwd(args[2])
v=c("bio3","bio4","bio7","bio11","bio12")
fm=BIOMOD_FormatingData(resp.name="GuloGulo",resp.var=input$presence,
         resp.xy=input[,c("longitude","latitude")],expl.var=env[,v],seed.val=42)
for(seed in c(42,314,2718)){
  cv=bm_CrossValidation(fm,"kfold",nb.rep=3,k=5,seed.val=seed,do.full.models=FALSE)
  random=bm_CrossValidation(fm,"random",nb.rep=3,perc=.7,seed.val=seed,do.full.models=FALSE)
  # The helper uses a time-dependent seed when seedval is omitted.
  vector=sapply(0:2,function(i)bm_SampleBinaryVector(input$presence,.7,as.logical=TRUE,seedval=seed+i)$calibration)
  parts=list()
  for(run in 1:3){
    f=!cv[,(run-1)*5+1:5]
    stopifnot(all(rowSums(f)==1))
    parts[[run]]=data.frame(source_row=seq_len(nrow(input))+1,run=run,
       kfold=max.col(f,ties.method="first"),random=as.integer(!random[,run]),sample=as.integer(!vector[,run]))
  }
  write.csv(do.call(rbind,parts),paste0("fold-",seed,".csv"),row.names=FALSE)
}
cat("REAL SAMPLING COMPLETE\n")
