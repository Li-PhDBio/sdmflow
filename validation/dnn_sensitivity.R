# Reproduce the default failure and isolate the learning rate on the same folds.
options(warn=1,digits=16)
suppressPackageStartupMessages(library(biomod2))
stopifnot(packageVersion("biomod2")==package_version("4.3-4-9"),
          packageVersion("cito")==package_version("1.2.1"),
          packageVersion("torch")==package_version("0.17.0"),torch::torch_is_installed())
torch::torch_set_num_threads(1)
args=commandArgs(TRUE)
stopifnot(length(args)>=2)
input=read.csv(file.path(args[1],"abundance","stoc.csv"))
root=normalizePath(args[2])
setwd(root)
x=input[,c("temp","precip","cover_agri","cover_water","cover_wet","sdiv_hab")]
y=input$response
xy=input[,c("longitude","latitude")]
fm=BIOMOD_FormatingData(resp.name="STOC",resp.var=y,resp.xy=xy,expl.var=x,data.type="abundance",
                         filter.raster=FALSE,seed.val=42)
cal=sapply(1:5,function(k)input$fold!=k)
colnames(cal)=paste0("_allData_RUN",1:5)
cal=cbind(cal,"_allData_allRun"=TRUE)
status=list()
for(seed in c(42L,314L,2718L)){
 for(mode in c("default","lower")){
   key=paste(mode,seed,sep="-")
   set.seed(seed)
   torch::torch_manual_seed(seed)
   opt=if(mode=="default")NULL else list(DNN.nonbinary.cito.dnn=list(for_all_datasets=list(lr=.001)))
   warnings=character()
   result=withCallingHandlers(BIOMOD_Modeling(fm,modeling.id=key,models="DNN",
     CV.strategy="user.defined",CV.user.table=cal,CV.do.full.models=FALSE,
     OPT.strategy=if(mode=="default")"default" else "user.defined",OPT.user.val=opt,OPT.user.base="default",
     weights=rep(1,nrow(x)),metric.eval=c("RMSE","MAE"),seed.val=seed,nb.cpu=1,do.progress=FALSE),
     warning=function(w){warnings<<-c(warnings,conditionMessage(w))})
   built=get_built_models(result)
   options=get_options(result)@options[[1]]@args.values[[1]]
   stopifnot(options$lr==if(mode=="default").01 else .001,options$epochs==100,options$activation=="selu")
   if(mode=="default")baseline=options else {
     fields=union(names(options),names(baseline))
     difference=fields[!vapply(fields,function(n)identical(options[[n]],baseline[[n]]),logical(1))]
     if("formula"%in%difference){
       frame=data.frame(STOC=y,x)
       stopifnot(identical(model.matrix(options$formula,frame),model.matrix(baseline$formula,frame)))
       difference=setdiff(difference,"formula")
     }
     stopifnot(setequal(difference,"lr"))
   }
   pred=get_predictions(result)
   for(k in c(paste0("RUN",1:5),"allRun")){
     p=pred[pred$run==k,]
     good=nrow(p)==nrow(x) && all(is.finite(p$pred)) && all(p$points==seq_along(y))
     test=if(k=="allRun")rep(TRUE,length(y)) else input$fold==as.integer(sub("RUN","",k))
     status[[length(status)+1]]=data.frame(mode=mode,seed=seed,fold=k,lr=options$lr,valid=good,
           rmse=if(good)sqrt(mean((y[test]-p$pred[test])^2))else NA_real_)
   }
   writeLines(warnings,paste0(key,"-warnings.txt"))
   write.csv(pred,paste0(key,"-pred.csv"),row.names=FALSE)
   write.csv(do.call(rbind,status),"summary.csv",row.names=FALSE)
   cat("SENSITIVITY",key,length(built),"models",nrow(pred),"predictions\n")
 }
}
out=do.call(rbind,status)
stopifnot(nrow(out)==36,all(out$valid[out$mode=="lower"]))
print(out[!out$valid,])
cat("SENSITIVITY COMPLETE\n")
