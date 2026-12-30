options(digits=17,warn=1)
stopifnot(packageVersion("cito")==package_version("1.2.1"), packageVersion("torch")==package_version("0.17.0"), torch::torch_is_installed())
torch::torch_set_num_threads(1L)
i=0:59
x=cbind(x1=(i%%7)-3,x2=((13*i)%%19)-9)
y=as.numeric((i%%7)==4 | ((i*13)%%19)>13)
out=list()
for (sd_type in c("sample","population")) for (ep in c(1L,10L)){
  center=sweep(x,2,colMeans(x),"-")
  scale=sqrt(colSums(center^2)/if(sd_type=="sample")59 else 60)
  z=as.data.frame(sweep(center,2,scale,"/"))
  set.seed(43L);torch::torch_manual_seed(43L)
  d=cito::dnn(y~.,data=data.frame(y=y,z),hidden=c(16L,8L),activation="tanh",optimizer="adam",loss="binomial",epochs=ep,lr=.01,batchsize=32L,device="cpu",plot=FALSE,verbose=FALSE,ce=FALSE)
  p=as.numeric(predict(d,newdata=z,type="response"))
  stopifnot(length(p)==length(y),all(is.finite(p)))
  out[[length(out)+1]]=data.frame(sd_type=sd_type,epochs=ep,row=i+1L,actual=p)
  cat(sd_type,ep,p[c(1,4,16,30,45,55)],"\\n")
}
write.csv(do.call(rbind,out),"checks/small_dnn.csv",row.names=FALSE)
