# Public fixtures only. Compare raw package probabilities before any report rounding.
options(digits=17, warn=1)
args=commandArgs(TRUE)
stopifnot(length(args)>=2)
algo=args[1]
mode=args[2]
stopifnot(mode %in% c("matched","bundled343","linear","bg_negative","cloglog"),algo%in%c("MAXNET","MAXENT"))
root=normalizePath("/work/spec/027/entropy")
if(algo=="MAXENT"){
 if(mode!="bundled343").libPaths(c(file.path(root,"lib344"),.libPaths()))
 options(java.parameters=c("-Xmx1100m","-Djava.awt.headless=true",paste0("-Duser.home=",root)))
 suppressPackageStartupMessages(library(dismo))
 stopifnot(maxent(silent=TRUE))
 version=rJava::.jcall(rJava::.jnew("meversion"),"S","meversion")
 stopifnot(trimws(version)==if(mode=="bundled343")"3.4.3"else"3.4.4")
} else {suppressPackageStartupMessages(library(maxnet));version=as.character(packageVersion("maxnet"))}
dest=file.path(root,paste0(algo,"_",mode))
dir.create(dest,showWarnings=FALSE)
writeLines(c(version,capture.output(sessionInfo())),file.path(dest,"session.txt"))
files=list.files(file.path(root,"../matrix_raw"),pattern="[.]csv$",full.names=TRUE)
files=files[order(!grepl("GuloGulo",files),basename(files))]
if(length(args)>=3)files=files[grepl(args[3],basename(files))]
seeds=if(mode=="matched")c(42,314,2718)else 42
if(length(args)>=4)seeds=as.integer(args[4])
for(seed in seeds)for(f in files) {
 data=read.csv(f,check.names=FALSE)
 species=tools::file_path_sans_ext(basename(f))
 key=paste(species,seed,sep="_")
 out=file.path(dest,paste0(key,".csv"))
 if(file.exists(out))next
 pred=rep(NA_real_,nrow(data));metric=list()
 cols=c("bio3","bio4","bio7","bio11","bio12")
 x=data[,cols,drop=FALSE];names(x)=paste0("v",0:4)
 t=proc.time()
 for(k in 1:5) {
  test=which(data$fold==k)
  train=which(data$fold!=k)
  train=train[order(data$pixel_id[train])]
  xx=x[train,,drop=FALSE]
  y=data$observed[train]
  query=x[test,,drop=FALSE]
  set.seed(seed+k)
  if(algo=="MAXENT"){
   wd=file.path(dest,paste0(key,"_fold",k));dir.create(wd,showWarnings=FALSE)
   fit=dismo::maxent(xx,y,path=wd,silent=TRUE,args=c("nowarnings","noaskoverwrite","nopictures","nojackknife","noresponsecurves","outputformat=cloglog","threshold=false","betamultiplier=1","maximumiterations=500"))
   v=as.numeric(predict(fit,query,args="outputformat=cloglog"))
   nf=length(fit@lambdas)-4L
  }else{
   ff=maxnet::maxnet.formula(y,xx,classes=if(mode=="linear")"l" else "default")
   fit=maxnet::maxnet(y,xx,f=ff,regmult=1,addsamplestobackground=mode!="bg_negative")
   v=as.numeric(predict(fit,query,type=if(mode=="cloglog")"cloglog" else "logistic",clamp=TRUE))
   nf=length(fit$betas)
   if(seed==42){
    saveRDS(list(betas=fit$betas,coef=as.vector(fit$beta[,200]),alpha=fit$alpha,entropy=fit$entropy,penalty=fit$penalty.factor,terms=rownames(fit$beta),lambda=fit$lambda,intercept=fit$a0,train=train,test=test),file.path(dest,paste0(key,"_fold",k,".rds")))
   }
  }
  stopifnot(length(v)==length(test),all(is.finite(v)),min(v)>=0,max(v)<=1)
  pred[test]=v
  metric[[k]]=data.frame(algorithm=algo,species,seed,fold=k,n_train=length(train),n_pres=sum(y),ncoef=nf,n_test=length(test),version)
 }
 stopifnot(all(is.finite(pred)))
 write.csv(data.frame(algorithm=algo,species,seed,data[,c("source_row","fold","observed")],r_prediction=pred,profile=mode),out,row.names=FALSE)
 write.csv(do.call(rbind,metric),sub(".csv$",".meta.csv",out),row.names=FALSE)
 cat("OK",key,algo,mode,range(pred),round((proc.time()-t)[3],2),"\n");flush(stdout());gc()
}
