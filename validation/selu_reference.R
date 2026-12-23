options(warn=1,digits=16)
suppressPackageStartupMessages(library(cito))
suppressPackageStartupMessages(library(torch))
stopifnot(packageVersion("cito")==package_version("1.2.1"),torch_is_installed())
torch_set_num_threads(1L)
args=commandArgs(TRUE)
stopifnot(length(args)==1L)
setwd(args[1])
n=103L
x=as.data.frame(scale(data.frame(a=sin(1:n),b=cos(1:n),v=1:n/n)))
y=as.numeric(1:n%%3L)
ref=list()
for(opt in c("sgd","adam")){
 for(ep in c(1L,3L,10L)){
  set.seed(42)
  torch_manual_seed(42)
  fit=dnn(y~.,data=cbind(y,x),hidden=c(16L,8L),activation="selu",loss="mse",optimizer=opt,
          lr=.001,epochs=ep,device="cpu",plot=FALSE,verbose=FALSE,ce=FALSE)
  p=as.numeric(predict(fit,newdata=x,type="response"))
  stopifnot(length(p)==n,all(is.finite(p)),fit$training_properties$batchsize==10L)
  ref[[length(ref)+1]]=data.frame(optimizer=opt,epoch=ep,row=1:n,prediction=p)
  cat("SELU",opt,ep,range(p),"\n")
 }
}
write.csv(do.call(rbind,ref),"selu_predictions.csv",row.names=FALSE,quote=FALSE)
