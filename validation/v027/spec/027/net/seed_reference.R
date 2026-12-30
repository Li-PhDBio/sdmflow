options(warn=1,digits=17)
stopifnot(packageVersion("nnet")==package_version("7.3-17"))
data=read.csv("/work/spec/027/matrix_raw/GuloGulo.csv")
x=as.matrix(data[,c("bio3","bio4","bio7","bio11","bio12")])
parts=list()
for(seed in c(42L,314L,2718L))for(k in 0:5) {
   train=data$fold!=k
   z=sweep(x,2,colMeans(x[train,,drop=FALSE]),"-")
   z=sweep(z,2,sqrt(colMeans(z[train,,drop=FALSE]^2)),"/")
   set.seed(seed+k)
   fit=nnet::nnet(z[train,,drop=FALSE],data$observed[train],size=6L,decay=.05,maxit=1L,trace=FALSE,entropy=FALSE)
   set.seed(seed+k)
   first=runif(1,-.7,.7)
   parts[[length(parts)+1]]=data.frame(seed=seed,fold=k,start_seed=seed+k,first_weight=first,
                                      weight_index=seq_along(fit$wts),after_one=fit$wts)
}
write.csv(do.call(rbind,parts),"checks/seed_reference.csv",row.names=FALSE)
cat("Direct R nnet initial-step checks complete.\\n")
