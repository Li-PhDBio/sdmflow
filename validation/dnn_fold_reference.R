# Fit each fold with an independent torch seed, including the full model.
options(warn=1,digits=16)
suppressPackageStartupMessages(library(biomod2))
stopifnot(packageVersion("biomod2")==package_version("4.3-4-9"),
          packageVersion("cito")==package_version("1.2.1"),
          packageVersion("torch")==package_version("0.17.0"),torch::torch_is_installed())
torch::torch_set_num_threads(1L)
args=commandArgs(TRUE)
stopifnot(length(args)>=3L)
source=normalizePath(args[1])
root=normalizePath(args[2])
for(kind in args[-c(1,2)]){
 dest=file.path(root,kind)
 stopifnot(dir.create(dest))
 setwd(dest)
 input=read.csv(file.path(source,kind,"stoc.csv"))
 x=input[,c("temp","precip","cover_agri","cover_water","cover_wet","sdiv_hab")]
 y=switch(kind,ordinal=ordered(input$response+1L),multiclass=factor(input$response+1L),input$response)
 fm=BIOMOD_FormatingData(resp.name="STOC",resp.var=y,resp.xy=input[,c("longitude","latitude")],
        expl.var=x,data.type=kind,filter.raster=FALSE,seed.val=42)
 for(seed in if(kind=="abundance")c(42L,314L,2718L) else 42L){
   parts=list()
   for(k in 0:5){
     train=input$fold!=k
     mask=matrix(train,ncol=1,dimnames=list(NULL,if(k==0)"_allData_allRun" else "_allData_RUN1"))
     torch::torch_manual_seed(seed+k)
     val=list(DNN.nonbinary.cito.dnn=list(for_all_datasets=list(lr=.001,device="cpu")))
     obj=BIOMOD_Modeling(fm,modeling.id=paste0("paired",seed,"fold",k),models="DNN",CV.strategy="user.defined",
        CV.user.table=mask,CV.do.full.models=FALSE,OPT.strategy="user.defined",OPT.user.val=val,
        OPT.user.base="default",metric.eval=if(is.factor(y))"Accuracy" else "RMSE",weights=rep(1,nrow(x)),
        seed.val=seed+k,nb.cpu=1,do.progress=FALSE)
     id=get_built_models(obj)
     stopifnot(length(id)==1,!anyNA(id))
     opt=get_options(obj)@options[[1]]@args.values[[1]]
     trained=get_formal_model(get(BIOMOD_LoadModels(obj)[1]))
     actual=trained$training_properties
     stopifnot(opt$activation=="selu",actual$optimizer[[1]]=="sgd",actual$epochs==100L,actual$lr==.001,
               actual$batchsize==round(sum(train)*.1))
     scores=get_predictions(obj)
     stopifnot(nrow(scores)==nrow(input),all(scores$points==seq_len(nrow(input))))
     if(is.factor(y)) scores$pred=as.numeric(as.character(scores$pred))-1
     stopifnot(all(is.finite(scores$pred)))
     parts[[k+1]]=data.frame(fold=k,points=scores$points,pred=scores$pred,batch=round(sum(train)*.1))
     cat("FOLD",kind,seed,k,"complete\n")
   }
   write.csv(do.call(rbind,parts),paste0("seed",seed,".csv"),row.names=FALSE)
 }
}
cat("PAIRED SELU COMPLETE\n")
