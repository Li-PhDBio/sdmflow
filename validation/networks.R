# Fold-specific preprocessing for scale-sensitive backends.
options(warn=1,digits=16)
args=commandArgs(TRUE)
ref=read.csv(file.path(args[1],"reference_continuous.csv"))
obs=read.csv(file.path(args[1],"observations.csv"))
stopifnot(all(obs$presence==ref$resp),all(obs$fold==ref$fold))
setwd(args[2])
suppressPackageStartupMessages(library(biomod2))
stopifnot(packageVersion("biomod2")==package_version("4.3-4-9"))
env=as.matrix(ref[,c("bio3","bio4","bio7","bio11","bio12")])
xy=obs[,c("longitude","latitude")]
algos=if (length(args)>2) args[-c(1,2)] else c("ANN","DNN")
for(algo in algos)for (seed in c(42,314,2718)){
 key=paste0(algo,"_",seed)
 if(file.exists(paste0(key,"-complete.txt"))) next
 opt=if (algo=="ANN") list(ANN.binary.nnet.nnet=list(for_all_datasets=list(size=6,maxit=300,decay=.05,trace=FALSE))) else list(DNN.binary.cito.dnn=list(for_all_datasets=list(hidden=c(16L,8L),epochs=80,activation="tanh",optimizer="adam",lr=.01,batchsize=32L,device="cpu",plot=FALSE,verbose=FALSE)))
 scores=list()
 for(k in 1:5){
   train=obs$fold!=k
   meanx=colMeans(env[train,])
   sd_pop=sqrt(colMeans(sweep(env[train,],2,meanx)^2))
   x=as.data.frame(sweep(sweep(env,2,meanx),2,sd_pop,'/'))
   fm=BIOMOD_FormatingData(resp.name="GuloGulo",resp.var=ref$resp,resp.xy=xy,expl.var=x,seed.val=42)
   fold=matrix(train,ncol=1,dimnames=list(NULL,"_allData_RUN1"))
   if (algo=="DNN") torch::torch_manual_seed(seed+k)
   model=BIOMOD_Modeling(fm,modeling.id=paste0(key,"fold",k),models=algo,CV.strategy="user.defined",CV.user.table=fold,CV.do.full.models=FALSE,OPT.strategy="user.defined",OPT.user.val=opt,OPT.user.base="default",metric.eval=c("TSS","AUCroc"),weights=rep(1,nrow(obs)),var.import=0,nb.cpu=1,seed.val=seed+k,do.progress=FALSE)
   stopifnot(length(get_built_models(model))==1)
   pred=get_predictions(model)
   pred$run=paste0("RUN",k)
   stopifnot(nrow(pred)==nrow(obs),all(is.finite(pred$pred)))
   scores[[k]]=pred
 }
 write.csv(do.call(rbind,scores),paste0(key,"-pred.csv"),row.names=FALSE)
 writeLines("OK",paste0(key,"-complete.txt"))
 message("PASS ",key)
}
