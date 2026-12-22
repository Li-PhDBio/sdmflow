# Additional response families derived from the real STOC table.
# No pseudo-observations, model-based labels or random outcome values are used.
options(warn=1,digits=16)
args=commandArgs(TRUE)
stopifnot(length(args)>=1L,dir.exists(args[1]))
root=normalizePath(args[1])
suppressPackageStartupMessages(library(biomod2))
stopifnot(packageVersion("biomod2")==package_version("4.3-4-9"))
data("DataSTOC",package="biomod2")
birds=DataSTOC[,11:30]
stopifnot(nrow(birds)==2006,all(complete.cases(birds)),all(rowSums(birds)>0))
v=c("temp","precip","cover_agri","cover_water","cover_wet","sdiv_hab")
sky=birds$Alauda.arvensis
group=birds[,c("Alauda.arvensis","Erithacus.rubecula","Passer.domesticus")]
winner=max.col(as.matrix(group),ties.method="first")
winner[rowSums(group==apply(group,1,max))!=1]=NA
set.seed(581)
sites=unique(DataSTOC$site)
fold=sample(rep_len(1:5,length(sites)))[match(DataSTOC$site,sites)]
stopifnot(length(sites)==1003)
target=list(count=rowSums(birds>0),relative=sky/rowSums(birds),abundance=sky,
            multiclass=factor(winner),ordinal=ordered(1L+(sky>=1)+(sky>=5)))
numeric_algos=c("GLM","CTA","GAM","MARS","RF","GBM","XGBOOST","DNN")
factor_algos=c("CTA","FDA","MARS","RF","XGBOOST","DNN")
failures=c()
for(kind in intersect(names(target),if (length(args)>1)strsplit(args[2],",",fixed=TRUE)[[1]] else names(target))){
  dest=file.path(root,kind)
  dir.create(dest,showWarnings=FALSE)
  setwd(dest)
  active=!is.na(target[[kind]])
  values=target[[kind]][active]
  x=DataSTOC[active,v]
  xy=DataSTOC[active,c("X_WGS84","Y_WGS84")]
  split=fold[active]
  stopifnot(all(complete.cases(x,xy,values)),all(split%in%1:5))
  classification=is.factor(values)
  input=data.frame(species="STOC",longitude=xy[,1],latitude=xy[,2],site=DataSTOC$site[active],
                   period=DataSTOC$period[active],source_id=which(active),
                   response=if(classification)as.integer(values)-1 else values,fold=split,x)
  write.csv(input,"stoc.csv",row.names=FALSE)
  cal=sapply(1:5,function(k)split!=k)
  colnames(cal)=paste0("_allData_RUN",1:5)
  cal=cbind(cal,"_allData_allRun"=rep(TRUE,nrow(x)))
  fm=BIOMOD_FormatingData(resp.name="STOC",resp.var=values,resp.xy=xy,expl.var=x,data.type=kind,filter.raster=FALSE,seed.val=42)
  algos=if(!classification)numeric_algos else if(kind=="ordinal")c("GLM","GAM",factor_algos) else factor_algos
  if(length(args)>2L)algos=intersect(algos,args[-c(1,2)])
  stopifnot(length(algos)>0)
  for(algo in algos){
    for(seed in if(algo%in%c("RF","GBM","XGBOOST","DNN")) c(42L,314L,2718L) else 42L){
      for(mode in if(algo=="GLM")c("default","linear") else "default"){
        key=paste(algo,mode,seed,sep="-")
        message("BEGIN ",kind," ",key)
        tryCatch({
          if(algo=="DNN"){
            torch::torch_set_num_threads(1)
            torch::torch_manual_seed(seed)
          }
          opts=if(mode=="linear")list(GLM.nonbinary.stats.glm=list(
            for_all_datasets=list(formula=bm_MakeFormula("STOC",x,type="simple")))) else NULL
          m=BIOMOD_Modeling(fm,modeling.id=key,models=algo,CV.strategy="user.defined",CV.user.table=cal,CV.do.full.models=FALSE,
            OPT.strategy=if(mode=="linear")"user.defined" else "default",OPT.user.val=opts,OPT.user.base="default",
            weights=rep(1,nrow(x)),metric.eval=if(classification)c("Accuracy","Recall","Precision","F1") else
            c("MSE","MAE","RMSE","Rsquared","Rsquared_aj","Max_error"),seed.val=seed,nb.cpu=1,do.progress=FALSE)
          ids=get_built_models(m)
          stopifnot(length(ids)==6L,!anyNA(ids))
          preds=get_predictions(m)
          if(classification)preds$pred=as.numeric(as.character(preds$pred))-1
          stopifnot(nrow(preds)==nrow(x)*6L,all(is.finite(preds$pred)))
          if(classification)stopifnot(all(preds$pred%in%0:2))
          saveRDS(get_options(m),paste0(key,"-options.rds"))
          write.csv(get_evaluations(m),paste0(key,"-scores.csv"),row.names=FALSE)
          write.csv(preds,paste0(key,"-pred.csv"),row.names=FALSE)
          message("PASS ",kind," ",key)
        },error=function(e){
          msg=paste("FAILED",kind,key,conditionMessage(e))
          message(msg)
          failures<<-c(failures,msg)
        })
      }
    }
  }
}
if(length(failures))stop(paste(failures,collapse="\n"))
cat("STOC RESPONSE REFERENCES COMPLETE\n")
