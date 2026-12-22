# Controlled, train-only standardization. Keep raw default runs separate.
options(warn=1,digits=16)
args=commandArgs(TRUE)
stopifnot(length(args)==2L,dir.exists(args[2]))
src=read.csv(file.path(args[1],"stoc.csv"))
setwd(args[2])
stopifnot(nrow(src)==2006,all(sort(unique(src$fold))==1:5))
suppressPackageStartupMessages(library(biomod2))
stopifnot(packageVersion("biomod2")==package_version("4.3-4-9"))
x=as.matrix(src[,c("temp","precip","cover_agri","cover_water","cover_wet","sdiv_hab")])
xy=src[,c("longitude","latitude")]
write.csv(src,"stoc.csv",row.names=FALSE)
opt=list(DNN.nonbinary.cito.dnn=list(for_all_datasets=list(hidden=c(16L,8L),activation="tanh",loss="mse",
    epochs=30L,lr=.01,lambda=0,optimizer="adam",batchsize=32L,device="cpu",plot=FALSE,verbose=FALSE)))
for(seed in c(42,314,2718)){
  parts=list()
  for(k in 0:5){
    train=src$fold!=k
    center=colMeans(x[train,])
    spread=sqrt(colMeans(sweep(x[train,],2,center)^2))
    scaled=as.data.frame(sweep(sweep(x,2,center),2,spread,"/"))
    fm=BIOMOD_FormatingData(resp.name="Alauda.arvensis",resp.var=src$response,resp.xy=xy,expl.var=scaled,data.type="abundance",seed.val=42)
    fold=matrix(train,ncol=1,dimnames=list(NULL,if(k==0)"_allData_allRun" else "_allData_RUN1"))
    torch::torch_manual_seed(seed+k)
    m=BIOMOD_Modeling(fm,modeling.id=paste0("DNN",seed,"fold",k),models="DNN",CV.strategy="user.defined",CV.user.table=fold,CV.do.full.models=FALSE,
        OPT.strategy="user.defined",OPT.user.val=opt,OPT.user.base="default",weights=rep(1,nrow(src)),metric.eval=c("RMSE","MAE"),
        nb.cpu=1,seed.val=seed+k,do.progress=FALSE)
    stopifnot(length(get_built_models(m))==1)
    used=get_options(m)@options[[1]]@args.values[[1]]
    stopifnot(used$epochs==30,used$optimizer=="adam",used$activation=="tanh",used$loss=="mse",used$batchsize==32)
    pred=get_predictions(m)
    stopifnot(nrow(pred)==nrow(src),all(is.finite(pred$pred)))
    pred$run=if(k==0)"allRun" else paste0("RUN",k)
    parts[[k+1]]=pred
    message("OK ",seed," fold ",k)
  }
  write.csv(do.call(rbind,parts),paste0("DNN-",seed,"-pred.csv"),row.names=FALSE)
}
writeLines("mse-tanh-30","controlled.txt")
cat("STOC DNN CONTROLLED COMPLETE\n")
