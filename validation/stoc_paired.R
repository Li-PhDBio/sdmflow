# Controlled neural fits through biomod2 and direct xgboost classification
# when the high-level wrapper cannot pass its factor labels to DMatrix.
options(warn=1,digits=16)
args=commandArgs(TRUE)
stopifnot(length(args)>=2L,dir.exists(args[1]),dir.exists(args[2]))
src=normalizePath(args[1])
root=normalizePath(args[2])
suppressPackageStartupMessages(library(biomod2))
stopifnot(packageVersion("biomod2")==package_version("4.3-4-9"))
kinds=if(length(args)>2)args[-c(1,2)] else c("multiclass","ordinal","count","relative","abundance")
keys=c("temp","precip","cover_agri","cover_water","cover_wet","sdiv_hab")
failures=c()
for(kind in kinds){
  dest=file.path(root,kind)
  dir.create(dest,showWarnings=FALSE)
  setwd(dest)
  input=read.csv(file.path(src,kind,"stoc.csv"))
  x=as.matrix(input[,keys])
  y=input$response
  xy=input[,c("longitude","latitude")]
  classes=kind%in%c("multiclass","ordinal")
  if(classes){
    stopifnot(all(sort(unique(y))==0:2))
    resp=factor(y+1,levels=1:3,ordered=kind=="ordinal")
  }else resp=y
  for(algo in if(classes)c("XGBOOST","DNN") else "DNN"){
    for(seed in c(42L,314L,2718L)){
      key=paste0(algo,"-paired-",seed)
      message("BEGIN ",kind," ",key)
      tryCatch({
        parts=list()
        for(k in 0:5){
          tr=input$fold!=k
          if(algo=="XGBOOST"){
            stopifnot(all(y[tr]%in%0:2))
            data=xgboost::xgb.DMatrix(data=x[tr,,drop=FALSE],label=as.numeric(y[tr]))
            params=list(objective="multi:softmax",num_class=3L,eta=0.3,max_depth=6L,min_child_weight=1,
                        lambda=1,subsample=1,tree_method="exact",nthread=1L,seed=seed+k)
            fit=xgboost::xgb.train(data=data,params=params,nrounds=4L,verbose=0)
            z=as.numeric(predict(fit,newdata=x))
          }else{
            torch::torch_set_num_threads(1L)
            torch::torch_manual_seed(seed+k)
            avg=colMeans(x[tr,,drop=FALSE])
            sdpop=sqrt(colMeans(sweep(x[tr,,drop=FALSE],2,avg)^2))
            scaled=as.data.frame(sweep(sweep(x,2,avg),2,sdpop,"/"))
            fm=BIOMOD_FormatingData(resp.name="Paired",resp.var=resp,resp.xy=xy,expl.var=scaled,data.type=kind,seed.val=42)
            fold=matrix(tr,ncol=1,dimnames=list(NULL,if(k==0)"_allData_allRun" else "_allData_RUN1"))
            epochs=if(classes)12L else 30L
            loss=if(classes)"softmax" else "mse"
            config=list(DNN.nonbinary.cito.dnn=list(for_all_datasets=list(hidden=c(16L,8L),activation="tanh",loss=loss,
                        epochs=epochs,lr=.01,lambda=0,optimizer="adam",batchsize=32L,device="cpu",plot=FALSE,verbose=FALSE)))
            m=BIOMOD_Modeling(fm,modeling.id=paste0(key,"fold",k),models="DNN",
              CV.strategy="user.defined",CV.user.table=fold,CV.do.full.models=FALSE,
              OPT.strategy="user.defined",OPT.user.val=config,OPT.user.base="default",weights=rep(1,nrow(x)),
              metric.eval=if(classes)c("Accuracy","F1") else c("RMSE","MAE"),
              nb.cpu=1,seed.val=seed+k,do.progress=FALSE)
            stopifnot(length(get_built_models(m))==1L)
            used=get_options(m)@options[[1]]@args.values[[1]]
            stopifnot(used$epochs==epochs,used$optimizer=="adam",used$activation=="tanh",used$loss==loss,used$batchsize==32)
            p=get_predictions(m)
            stopifnot(all(p$points==seq_len(nrow(x))))
            z=if(classes)as.numeric(as.character(p$pred))-1 else p$pred
          }
          stopifnot(length(z)==nrow(x),all(is.finite(z)))
          if(classes)stopifnot(all(z%in%0:2))
          parts[[k+1]]=data.frame(algo=algo,points=seq_along(y),run=if(k==0)"allRun" else paste0("RUN",k),pred=z)
          message("FOLD ",kind," ",key," ",k)
        }
        write.csv(do.call(rbind,parts),paste0(key,"-pred.csv"),row.names=FALSE)
        message("PASS ",kind," ",key)
      },error=function(e){
        msg=paste("FAILED",kind,key,conditionMessage(e))
        message(msg)
        failures<<-c(failures,msg)
      })
    }
  }
}
if(length(failures))stop(paste(failures,collapse="\n"))
cat("PAIRED COMPLETE\n")
