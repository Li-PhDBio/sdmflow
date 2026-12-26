# Produce independent, held-out predictions for both fixed binary cito recipes.
# A fresh torch seed is used for each fit just as in dnn_fold_reference.R.
options(warn=1,digits=17)
suppressPackageStartupMessages(library(biomod2))
stopifnot(packageVersion("biomod2")==package_version("4.3-4-9"),
          packageVersion("cito")==package_version("1.2.1"),
          packageVersion("torch")==package_version("0.17.0"),torch::torch_is_installed())
torch::torch_set_num_threads(1L)
args=commandArgs(TRUE)
stopifnot(length(args)>=2L,dir.exists(args[2]))
base=normalizePath(args[1])
root=normalizePath(args[2])
input=read.csv(file.path(base,"observations.csv"))
species=unique(input$species)
stopifnot(length(species)==1L,nrow(input)==2488L,all(input$fold%in%1:5))
variables=c("bio3","bio4","bio7","bio11","bio12")
rasters=terra::rast(file.path(base,"current",paste0(variables,".tif")))
names(rasters)=variables
xy=input[,c("longitude","latitude")]
x=terra::extract(rasters,xy)[,-1]
stopifnot(all(complete.cases(x)),all(names(x)==variables))
setwd(root)
fm=BIOMOD_FormatingData(resp.name=species,resp.var=input$presence,resp.xy=xy,expl.var=x,
                        data.type="binary",filter.raster=FALSE,seed.val=42L)
seeds=if(length(args)>2L)as.integer(args[-c(1,2)])else c(42L,314L,2718L)
stopifnot(all(is.finite(seeds)),all(seeds>0),!anyDuplicated(seeds))
failures=character()
for(mode in c("cito_default","cito_lower")){
 for(seed in seeds){
  key=paste0(mode,"-",seed)
  stopifnot(!file.exists(paste0(key,".csv")))
  parts=list()
  for(k in 0:5){
   tryCatch({
    tr=input$fold!=k
    mask=matrix(tr,ncol=1,dimnames=list(NULL,if(k==0)"_allData_allRun" else "_allData_RUN1"))
    torch::torch_manual_seed(seed+k)
    lower=mode=="cito_lower"
    val=if(lower)list(DNN.binary.cito.dnn=list(for_all_datasets=list(lr=.001,device="cpu"))) else NULL
    obj=BIOMOD_Modeling(fm,modeling.id=paste0(key,"-fold",k),models="DNN",CV.strategy="user.defined",
        CV.user.table=mask,CV.do.full.models=FALSE,OPT.strategy=if(lower)"user.defined" else "default",
        OPT.user.val=val,OPT.user.base="default",metric.eval=c("TSS","AUCroc"),
        weights=rep(1,nrow(x)),var.import=0,seed.val=seed+k,nb.cpu=1,do.progress=FALSE)
    id=get_built_models(obj)
    stopifnot(length(id)==1L,!anyNA(id))
    fit=get_formal_model(get(BIOMOD_LoadModels(obj)[1]))
    p=fit$training_properties
    actual=fit$model_properties
    stopifnot(all(actual$hidden==c(50L,50L)),actual$activation=="selu",p$optimizer[[1]]=="sgd",
              p$epochs==100L,p$lr==if(lower) .001 else .01,p$batchsize==round(sum(tr)*.1))
    tab=get_predictions(obj)
    stopifnot(nrow(tab)==nrow(x),all(tab$points==seq_len(nrow(x))),all(is.finite(tab$pred)),
              all(tab$pred>=0 & tab$pred<=1000),max(tab$pred)>1)
    parts[[k+1]]=data.frame(species=species,fold=k,point=tab$points,held=!tr,
        response=input$presence,prediction=tab$pred/1000,seed=seed+k,batch=p$batchsize,lr=p$lr)
    cat("VERIFIED",species,mode,seed,k,sum(tr),p$batchsize,"\n")
   },error=function(e){
    failure=paste("FAILED",species,mode,seed,k,conditionMessage(e))
    message(failure)
    failures<<-c(failures,failure)
   })
  }
  if(length(parts)==6L&&all(vapply(parts,is.data.frame,logical(1)))){
    write.csv(do.call(rbind,parts),paste0(key,".csv"),row.names=FALSE)
  }
 }
}
if(length(failures))stop(paste(failures,collapse="\n"))
cat("BINARY CITO REFERENCE COMPLETE",species,"\n")
