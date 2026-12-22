options(warn=1,digits=16)
suppressPackageStartupMessages(library(biomod2))
suppressPackageStartupMessages(library(terra))
args=commandArgs(TRUE)
stopifnot(packageVersion('biomod2')==package_version('4.3-4-9'),length(args)==2L,dir.exists(args[2]))
base=normalizePath(args[1])
setwd(args[2])
d=read.csv(file.path(base,"presences.csv"))
v=c("bio3","bio4","bio7","bio11","bio12")
env=rast(file.path(base,"current",paste0(v,".tif")));names(env)=v
for(key in c("one","equal","different")){
 sizes=switch(key,one=200L,equal=c(200L,200L,200L),different=c(120L,80L,120L,70L))
 m=BIOMOD_FormatingData(resp.var=rep(1,nrow(d)),resp.name="GuloGulo",resp.xy=d[,2:3],expl.var=env,PA.nb.rep=length(sizes),PA.nb.absences=sizes,PA.strategy="random",seed.val=42)
 lab=m@data.species
 id=cellFromXY(env,as.matrix(m@coord))-1L
 cat("CASE",key,"sizes",colSums(m@PA.table),"\n")
 print(head(id[is.na(lab)]))
 out=data.frame(cell=id,response=lab,m@PA.table)
 for(strategy in c("kfold","random","block","strat","env")){
   cat("BEGIN CV",strategy,"\n")
   z=bm_CrossValidation(m,strategy,nb.rep=2,perc=.7,k=3,strat="x",env.var="bio3",balance="presences",do.full.models=FALSE,seed.val=42)
   print(colnames(z));print(colSums(!z,na.rm=TRUE));print(colSums(is.na(z)))
   colnames(z)=paste0(strategy,colnames(z));out=cbind(out,z)
 }
 write.csv(out,paste0("masks-",key,".csv"),row.names=FALSE)
 if(key=="different"){
   f=bm_MakeFormula("GuloGulo",m@data.env.var,type="simple")
   opt=list(GLM.binary.stats.glm=list(for_all_datasets=list(formula=f)),
            SRE.binary.biomod2.bm_SRE=list(for_all_datasets=list(quant=.025,do.extrem=TRUE)))
   models=list(GLM=c("PA1","PA2","PA4"),SRE=c("PA1","PA3"))
   fit=BIOMOD_Modeling(m,modeling.id="pa",models=names(models),models.pa=models,
       CV.strategy="kfold",CV.nb.rep=1,CV.k=3,CV.do.full.models=FALSE,
       OPT.strategy="user.defined",OPT.user.val=opt,OPT.user.base="default",
       weights=rep(1,length(lab)),metric.eval=c("AUCroc","TSS"),seed.val=42,nb.cpu=1,do.progress=FALSE)
   ids=BIOMOD_LoadModels(fit)
   print(ids)
   stopifnot(length(ids)==15L)
   write.csv(get_predictions(fit),"assigned-predictions.csv",row.names=FALSE)
   write.csv(get_calib_lines(fit),"assigned-calibration.csv",row.names=FALSE)
   write.csv(get_evaluations(fit),"assigned-scores.csv",row.names=FALSE)
 }
}
cat("PA MODEL COMPARISON COMPLETE\n")
