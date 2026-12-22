args=commandArgs(TRUE)
stopifnot(length(args)==1,dir.exists(args[1]))
setwd(args[1])
options(warn=1,digits=16)
suppressPackageStartupMessages(library(biomod2))
stopifnot(packageVersion("biomod2")==package_version("4.3-4-9"))
set.seed(42)
xy=expand.grid(longitude=100.5:111.5,latitude=seq(11.5,.5,-1))
x=(xy$longitude-106)/5
y=(xy$latitude-6)/5
env=data.frame(bioA=x,bioB=y)
fold=rep(1:4,length.out=nrow(xy))
cal=sapply(1:4,function(k)fold!=k)
colnames(cal)=paste0("_allData_RUN",1:4)
cal=cbind(cal,"_allData_allRun"=rep(TRUE,nrow(xy)))
for (v in names(env)){
 r=terra::rast(ncols=12,nrows=12,xmin=100,xmax=112,ymin=0,ymax=12,crs="EPSG:4326")
 terra::values(r)=env[,v]
 terra::writeRaster(r,paste0(v,".tif"),overwrite=TRUE,datatype="FLT8S",gdal=c("COMPRESS=DEFLATE","PREDICTOR=1"))
}
responses=list(count=rpois(length(x),exp(1+.4*x-.1*y)),relative=plogis(.3*x+.8*y+rnorm(length(y),0,.2)),abundance=exp(1+.5*x+.3*y+rnorm(length(y),0,.2)),multiclass=factor(1L+((1:length(x)+floor(x*4))%%3L)),ordinal=ordered(1L+(1:length(x)%%3L)))
for (kind in names(responses)){
  resp=responses[[kind]]
  value=if(is.factor(resp))as.integer(resp)-1 else resp
  write.csv(data.frame(species="test",xy,response=value,fold=fold),paste0(kind,".csv"),row.names=FALSE)
  tryCatch({
   fm=BIOMOD_FormatingData(resp.name="test",resp.var=resp,resp.xy=xy,expl.var=env,data.type=kind,seed.val=42)
   cls=is.factor(resp)
   algo=if(cls)"CTA" else "GLM"
   custom=list(GLM.nonbinary.stats.glm=list(for_all_datasets=list(formula=test~1+bioA+bioB)))
   m=BIOMOD_Modeling(fm,modeling.id=kind,models=algo,CV.strategy="user.defined",CV.user.table=cal,CV.do.full.models=FALSE,OPT.strategy=if(cls)"default" else "user.defined",OPT.user.val=if(cls)NULL else custom,OPT.user.base="default",weights=rep(1,nrow(env)),metric.eval=if(cls)c("Accuracy","F1") else c("MSE","MAE","RMSE"),seed.val=42,nb.cpu=1,do.progress=FALSE)
   ids=BIOMOD_LoadModels(m)
   stopifnot(length(ids)==5)
   z=get_formal_model(get(ids[grepl("allRun",ids)]))
   if(!cls){print(family(z));print(formula(z));print(coef(z))}
   write.csv(get_predictions(m),paste0(kind,"-ref.csv"),row.names=FALSE)
   write.csv(get_evaluations(m),paste0(kind,"-score.csv"),row.names=FALSE)
   cat("PASS",kind,"\n")
  },error=function(e){message("FAILED ",kind," ",conditionMessage(e))})
}
