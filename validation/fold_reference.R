options(warn=1,digits=16)
args=commandArgs(TRUE)
stopifnot(length(args)==2,dir.exists(args[1]),dir.exists(args[2]))
base=normalizePath(args[1])
setwd(args[2])
suppressPackageStartupMessages(library(biomod2))
stopifnot(packageVersion("biomod2")==package_version("4.3-4-9"))
set.seed(42)
data=read.csv(file.path(base,"observations.csv"))
vars=c("bio3","bio4","bio7","bio11","bio12")
read_stack=function(name){
  s=terra::rast(file.path(base,name,paste0(vars,".tif")))
  names(s)=vars
  s
}
current=read_stack("current")
future=read_stack("future")
xy=data[,c("longitude","latitude")]
fm=BIOMOD_FormatingData(resp.name="GuloGulo",resp.var=data$presence,resp.xy=xy,expl.var=current,seed.val=42)
cal=sapply(1:5,function(k)data$fold!=k)
colnames(cal)=paste0("_allData_RUN",1:5)
f=bm_MakeFormula(resp.name="GuloGulo",expl.var=as.data.frame(current),type="simple",interaction.level=0)
opt=list(GLM.binary.stats.glm=list(for_all_datasets=list(formula=f)),SRE.binary.biomod2.bm_SRE=list(for_all_datasets=list(quant=.025,do.extrem=TRUE)))
m=BIOMOD_Modeling(fm,modeling.id="folds",models=c("GLM","SRE"),CV.strategy="user.defined",CV.user.table=cal,CV.do.full.models=FALSE,OPT.strategy="user.defined",OPT.user.val=opt,OPT.user.base="default",metric.eval=c("TSS","AUCroc"),weights=rep(1,nrow(data)),var.import=0,nb.cpu=1,seed.val=42,do.progress=FALSE)
ids=get_built_models(m)
stopifnot(length(ids)==10,all(!grepl("allRun",ids)))
write.csv(get_evaluations(m),"eval.csv",row.names=FALSE)
write.csv(get_predictions(m),"predictions.csv",row.names=FALSE)
stacks=list(current=current,future=future)
projections=list()
for (name in names(stacks)){
  projections[[name]]=BIOMOD_Projection(m,proj.name=name,new.env=stacks[[name]],models.chosen=ids,build.clamping.mask=TRUE,nb.cpu=1,seed.val=42,on_0_1000=FALSE,digits=7,keep.in.memory=TRUE,output.format=".tif")
  singles=terra::values(get_predictions(projections[[name]]))
  stopifnot(ncol(singles)==10,all(colnames(singles)%in%ids))
  write.csv(singles,paste0(name,"-members.csv"),row.names=FALSE)
}
for(by in c("all","PA+run","algo")){
  em=BIOMOD_EnsembleModeling(m,models.chosen=ids,em.by=by,em.algo=c("EMmean","EMmedian","EMcv","EMci","EMca","EMwmean"),metric.select="AUCroc",metric.select.dataset="validation",metric.select.thresh=0,metric.eval=c("TSS","AUCroc"),EMwmean.decay="proportional",var.import=0,nb.cpu=1,seed.val=42,do.progress=FALSE)
  emids=get_built_models(em)
  expected=switch(by,all=7L,"PA+run"=35L,algo=13L)
  if(by=="algo"){
    stopifnot(!any(grepl("EMwmean.*_SRE$",emids)),sum(grepl("_SRE$",emids))==6L)
    writeLines("EMwmean_SRE: reference omits SRE from weighted means","excluded.txt")
  }
  stopifnot(length(emids)==expected)
  writeLines(emids,paste0(by,"-ids.txt"))
  for (name in names(stacks)){
    forecast=BIOMOD_EnsembleForecasting(em,bm.proj=projections[[name]],nb.cpu=1,on_0_1000=FALSE,digits=7,keep.in.memory=TRUE,output.format=".tif",overwrite=TRUE)
    pred=terra::values(get_predictions(forecast))
    stopifnot(ncol(pred)==length(emids),all(colnames(pred)%in%emids))
    write.csv(pred,paste0(name,"-",by,".csv"),row.names=FALSE)
  }
}
cat("REFERENCE FOLD ENSEMBLES COMPLETE\n")
