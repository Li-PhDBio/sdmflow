options(warn=1,digits=16)
args=commandArgs(TRUE)
stopifnot(length(args)>=1L,dir.exists(args[1]))
setwd(args[1])
suppressPackageStartupMessages(library(biomod2))
stopifnot(packageVersion("biomod2")==package_version("4.3-4-9"))
data("DataSTOC",package="biomod2")
set.seed(581)
y=DataSTOC$Alauda.arvensis
v=c("temp","precip","cover_agri","cover_water","cover_wet","sdiv_hab")
x=DataSTOC[,v]
xy=DataSTOC[,c("X_WGS84","Y_WGS84")]
sites=unique(DataSTOC$site)
fold=sample(rep_len(1:5,length(sites)))[match(DataSTOC$site,sites)]
stopifnot(length(sites)==1003,all(complete.cases(x,y)),length(fold)==2006)
input=data.frame(species="Alauda.arvensis",longitude=xy[,1],latitude=xy[,2],site=DataSTOC$site,period=DataSTOC$period,response=y,fold=fold,x)
write.csv(input,"stoc.csv",row.names=FALSE)
cal=sapply(1:5,function(k)fold!=k)
colnames(cal)=paste0("_allData_RUN",1:5)
cal=cbind(cal,"_allData_allRun"=rep(TRUE,nrow(x)))
fm=BIOMOD_FormatingData(resp.name="Alauda.arvensis",resp.var=y,resp.xy=xy,expl.var=x,data.type="abundance",filter.raster=FALSE,seed.val=42)
f=bm_MakeFormula("Alauda.arvensis",x,type="simple")
param=list(GLM.nonbinary.stats.glm=list(for_all_datasets=list(formula=f)))
models=if(length(args)>1)args[-1] else c("GLM","CTA","GAM","MARS","RF","GBM","XGBOOST","DNN")
errors=c()
for (algo in models){
  for(seed in if(algo%in%c("RF","GBM","XGBOOST","DNN")) c(42,314,2718) else 42){
    key=paste0(algo,"-",seed)
    message("BEGIN ",key)
    tryCatch({
      if(algo=="DNN")torch::torch_manual_seed(seed)
      m=BIOMOD_Modeling(fm,modeling.id=key,models=algo,CV.strategy="user.defined",CV.user.table=cal,CV.do.full.models=FALSE,
          OPT.strategy=if(algo=="GLM")"user.defined" else "default",OPT.user.val=if(algo=="GLM")param else NULL,OPT.user.base="default",
          weights=rep(1,nrow(x)),metric.eval=c("MSE","MAE","RMSE","Rsquared","Rsquared_aj","Max_error"),seed.val=seed,nb.cpu=1,do.progress=FALSE)
      stopifnot(length(get_built_models(m))==6)
      predictions=get_predictions(m)
      stopifnot(nrow(predictions)==length(y)*6,all(is.finite(predictions$pred)))
      write.csv(get_evaluations(m),paste0(key,"-eval.csv"),row.names=FALSE)
      write.csv(predictions,paste0(key,"-pred.csv"),row.names=FALSE)
      message("PASS ",key)
    },error=function(e){
       message("FAILED ",key," ",conditionMessage(e))
       errors<<-c(errors,key)
    })
  }
}
if(length(errors)) stop(paste(errors,collapse=", "))
cat("STOC COMPLETE\n")
