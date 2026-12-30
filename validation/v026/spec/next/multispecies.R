# Reference fixture only. Public biomod2 data and original SRE implementation run in the QA container.
options(warn=1,digits=17)
args=commandArgs(TRUE)
stopifnot(length(args)==1,grepl("^[A-Za-z0-9_-]+$",args[1]))
root=normalizePath('/work/spec/next')
base='/work/public-reference/biomod2'
dest=file.path(root,args[1])
stopifnot(!file.exists(dest))
dir.create(dest)
.libPaths(c(file.path(root,'r-lib'),.libPaths()))
suppressPackageStartupMessages(library(randomForest))
suppressPackageStartupMessages(library(terra))
stopifnot(packageVersion('randomForest')==package_version('4.7-1.2'))
writeLines(capture.output(sessionInfo()),file.path(dest,'R-session.txt'))
load(file.path(root,'DataSpecies.rda'))
helpers=parse(file.path(root,'biomod2_internal.R'))
wanted=c('.fun_testIfSameSize','.fun_testIfIn','.fun_testIf0X','.fun_testIfPosNum')
for(e in helpers){
 if(is.call(e) && length(e)>=3 && identical(e[[1]],as.name('<-')) && is.symbol(e[[2]]) && as.character(e[[2]]) %in% wanted) eval(e)
}
stopifnot(all(vapply(wanted,exists,logical(1))))
source(file.path(root,"bm_SRE.R"),local=TRUE)
vars=c("bio3","bio4","bio7","bio11","bio12")
r=rast(file.path(base,"current",paste0(vars,".tif")))
names(r)=vars
xy=DataSpecies[,c('X_WGS84','Y_WGS84')]
names(xy)=c('longitude','latitude')
x=terra::extract(r,xy)[,-1]
ids=terra::cellFromXY(r,xy)
stopifnot(all(complete.cases(x,xy)),!anyDuplicated(ids),nrow(x)==2488L,identical(names(x),vars))
write.csv(data.frame(id=ids,x),file.path(dest,"input-matrix.csv"),row.names=FALSE)
all_species=setdiff(names(DataSpecies),c("X_WGS84","Y_WGS84"))
seeds=c(42,314,2718)
summary=list()
checks=list()
for(name in all_species) {
 cat('BEGIN',name,'\n')
 folder=file.path(dest,name)
 dir.create(folder)
 y=DataSpecies[[name]]
 stopifnot(sum(y==1)>5,all(y %in% 0:1))
 set.seed(42)
 fold=rep(NA_integer_,length(y))
 for(v in 0:1) fold[y==v]=sample(rep_len(1:5,sum(y==v)))
 obs=data.frame(species=name,xy,presence=y,fold=fold)
 write.csv(obs,file.path(folder,'observations.csv'),row.names=FALSE)
 if(name=="GuloGulo"){
  hist=read.csv(file.path(base,'observations.csv'))
  stopifnot(all(obs$presence==hist$presence),all(obs$fold==hist$fold))
 }
 plans=c(1:5,0)
 val=data.frame(id=ids,presence=y,fold=fold)
 for(k in c('oof_GLM','full_GLM','oof_SRE','full_SRE')) val[[k]]=NA_real_
 for(f in plans){
  train=if(f==0) rep(TRUE,length(y)) else fold!=f
  test=if(f==0) train else !train
  prefix=if(f==0) 'full_' else 'oof_'
  data=data.frame(y=y[train],x[train,,drop=FALSE])
  warn=character()
  model=withCallingHandlers(glm(y~.,data=data,family=binomial()),warning=function(w){warn<<-c(warn,conditionMessage(w));invokeRestart("muffleWarning")})
  glm_prob=as.numeric(predict(model,newdata=x[test,,drop=FALSE],type="response"))
  sre=as.numeric(bm_SRE(resp.var=y[train],expl.var=x[train,,drop=FALSE],new.env=x[test,,drop=FALSE],quant=.025,do.extrem=FALSE))
  stopifnot(length(sre)==sum(test),length(glm_prob)==sum(test),all(sre%in%0:1),all(is.finite(glm_prob)))
  val[[paste0(prefix,'GLM')]][test]=glm_prob
  val[[paste0(prefix,'SRE')]][test]=sre
  checks[[length(checks)+1]]=data.frame(species=name,fold=f,n_train=sum(train),n_test=sum(test),positive_train=sum(y[train]),positive_test=sum(y[test]),glm_converged=model$converged,glm_iterations=model$iter,glm_warning=paste(unique(warn),collapse=" | "))
 }
 stopifnot(all(complete.cases(val)))
 write.csv(val,file.path(folder,"glm_sre.csv"),row.names=FALSE)
 write.csv(do.call(rbind,checks),file.path(dest,"fit_checks.csv"),row.names=FALSE)
 for(seed in seeds){
  started=proc.time()[3]
  rf=data.frame(id=ids,presence=y,fold=fold,oof_RF=NA_real_,full_RF=NA_real_)
  for(f in plans){
   train=if(f==0) rep(TRUE,length(y)) else fold!=f
   test=if(f==0) train else !train
   set.seed(seed)
   target=factor(y[train],levels=c(0,1))
   fitted=randomForest(x[train,,drop=FALSE],target,ntree=500,mtry=1,nodesize=1,sampsize=sum(train),weights=rep(1,sum(train)),strata=target,replace=TRUE)
   scores=predict(fitted,x[test,,drop=FALSE],type='prob')[,'1']
   rf[[if(f==0)'full_RF' else 'oof_RF']][test]=scores
  }
  stopifnot(all(complete.cases(rf)))
  write.csv(rf,file.path(folder,paste0('rf_',seed,'.csv')),row.names=FALSE)
  summary[[length(summary)+1]]=data.frame(species=name,n=nrow(x),positive=sum(y),seed=seed,seconds=proc.time()[3]-started)
  write.csv(do.call(rbind,summary),file.path(dest,'runs.csv'),row.names=FALSE)
  cat('DONE',name,seed,'\n')
 }
}
stopifnot(length(summary)==18L,length(checks)==36L)
writeLines('complete',file.path(dest,"complete.txt"))
