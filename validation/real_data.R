# Reference only. Input files stay outside the repository.
suppressPackageStartupMessages(library(biomod2))
stopifnot(packageVersion("biomod2")==package_version("4.3-4-9"))
options(warn=1,digits=16)
set.seed(42)
args=commandArgs(TRUE)
stopifnot(length(args)%in%c(1,2),dir.exists(args[1]))
dest=normalizePath(args[1])
setwd(dest)
data("DataSpecies",package="biomod2")
data("bioclim_current",package="biomod2")
data("bioclim_future",package="biomod2")
e=terra::rast(bioclim_current)
future=terra::rast(bioclim_future)
xy=DataSpecies[,c("X_WGS84","Y_WGS84")]
colnames(xy)=c("longitude","latitude")
env=terra::extract(e,xy)[,-1]
species=if(length(args)==2) args[2] else "GuloGulo"
stopifnot(species%in%setdiff(names(DataSpecies),c("X_WGS84","Y_WGS84")))
resp=DataSpecies[[species]]
keep=complete.cases(env,xy,resp)
xy=xy[keep,]
resp=resp[keep]
env=env[keep,]
ids=terra::cellFromXY(e,xy)
stopifnot(!anyDuplicated(ids))
print(table(resp))
fold=rep(NA_integer_,length(resp))
for (v in 0:1) fold[resp==v]=sample(rep_len(1:5,sum(resp==v)))
tab=data.frame(species=species,xy,presence=resp,fold=fold)
write.csv(tab,"observations.csv",row.names=FALSE)
write.csv(tab[resp==1,1:3],"presences.csv",row.names=FALSE)
for (state in c("current","future")) {
  dir.create(state,showWarnings=FALSE)
  layers=if (state=="current") e else future
  print(layers)
  for (name in names(layers)) {
    terra::writeRaster(layers[[name]],file.path(state,paste0(name,".tif")),datatype="FLT4S",NAflag=-9999,gdal=c("COMPRESS=DEFLATE","PREDICTOR=1"),overwrite=TRUE)
  }
}
fm=BIOMOD_FormatingData(resp.name=species,resp.var=resp,resp.xy=xy,expl.var=env,seed.val=42)
cal=sapply(1:5,function(k)fold!=k)
colnames(cal)=paste0("_allData_RUN",1:5)
cal=cbind(cal,"_allData_allRun"=rep(TRUE,nrow(cal)))
formula=bm_MakeFormula(resp.name=species,expl.var=env,type="simple",interaction.level=0)
opt=list(GLM.binary.stats.glm=list(for_all_datasets=list(formula=formula)),SRE.binary.biomod2.bm_SRE=list(for_all_datasets=list(quant=.025,do.extrem=TRUE)))
model=BIOMOD_Modeling(fm,modeling.id="comparison",models=c("GLM","SRE"),CV.strategy="user.defined",CV.user.table=cal,CV.do.full.models=TRUE,OPT.strategy="user.defined",OPT.user.val=opt,OPT.user.base="default",metric.eval=c("TSS","AUCroc"),weights=rep(1,length(resp)),var.import=0,nb.cpu=1,seed.val=42,do.progress=FALSE)
print(get_built_models(model))
write.csv(get_evaluations(model),"reference_scores.csv",row.names=FALSE)
write.csv(get_predictions(model),"reference_predictions.csv",row.names=FALSE)
names=BIOMOD_LoadModels(model)
stopifnot(length(names)==12)
ref=data.frame(row=seq_along(resp),id=ids-1,resp=resp,fold=fold,env)
for (n in names[grepl("_GLM$",names)]){
  ref[[n]]=as.numeric(predict(get_formal_model(get(n)),newdata=env,type="response"))
}
write.csv(ref,"reference_continuous.csv",row.names=FALSE)
print("REAL DATA COMPLETE")
