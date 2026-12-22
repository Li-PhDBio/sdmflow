args=commandArgs(TRUE)
stopifnot(length(args)%in%c(2,3),dir.exists(args[1]),dir.exists(args[2]))
options(warn=1,digits=16)
suppressPackageStartupMessages(library(biomod2))
stopifnot(packageVersion("biomod2")==package_version("4.3-4-9"))
native=normalizePath(args[2])
setwd(args[1])
species=if(length(args)==3) args[3] else "GuloGulo"
stopifnot(grepl("^[A-Za-z]+$",species))
path=file.path(species,paste0(species,".comparison.models.out"))
mod=get(load(path)[1])
ids=BIOMOD_LoadModels(mod,run="allRun")
stopifnot(length(ids)==2)
print(ids)
glm=get_formal_model(get(ids[grepl("GLM$",ids)]))
obs=read.csv("reference_continuous.csv")
samples=read.csv(file.path(native,"samples.csv"))
names=c("bio3","bio4","bio7","bio11","bio12")
train=obs[,names]
sre_oof=rep(NA_real_,nrow(obs))
for(k in 1:5){
  held=obs$fold==k
  sre_oof[held]=bm_SRE(obs$resp[!held],train[!held,],new.env=train[held,],quant=.025)
}
stopifnot(all(sre_oof==samples$oof_SRE))
print("SRE out of fold verified")
binary=list()
for(s in c("current","future")){
  lay=terra::rast(file.path(s,paste0(names,".tif")))
  names(lay)=names
  values=as.data.frame(lay,na.rm=FALSE)
  good=complete.cases(values)
  x=values[good,]
  glmp=as.numeric(predict(glm,newdata=x,type="response"))
  sre=as.numeric(bm_SRE(obs$resp,train,new.env=x,quant=.025))
  means=(glmp+sre)/2
  bin=bm_BinaryTransformation(means,.5)
  binary[[s]]=rep(NA_real_,nrow(values))
  binary[[s]][good]=bin
  for(file in c("GLM","SRE","mean","binary","filtered")){
    reference=switch(file,GLM=glmp,SRE=sre,mean=means,binary=bin,filtered=bm_BinaryTransformation(means,.5,do.filtering=TRUE))
    out=terra::rast(file.path(native,s,paste0(file,".tif")))
    stopifnot(terra::compareGeom(lay[[1]],out))
    result=terra::values(out,mat=FALSE)
    stopifnot(all(is.finite(result)==good))
    err=max(abs(reference-result[good]))
    cat(s,file,sum(good),err,"\n")
    stopifnot(err<if(file %in% c("SRE","binary")) 1e-14 else 1e-6)
  }
}
common=complete.cases(binary$current,binary$future)
delta=bm_RangeSize(data.frame(sp=binary$current[common]),data.frame(sp=binary$future[common]))
change=terra::values(terra::rast(file.path(native,"future","change.tif")),mat=FALSE)
stopifnot(all(is.finite(change)==common),all(change[common]==delta$loss.gain[,1]))
counts=delta$Compt.By.Models
native_counts=read.csv(paste0(native,"-range.csv"),check.names=FALSE)
for(field in c("Loss","Stable_Abs","Stable_Pres","Gain","CurrentRangeSize","FutureRangeSize.NoDisp","FutureRangeSize.FullDisp")){
  stopifnot(is.numeric(native_counts[[field]]),length(counts[[field]])==1L,counts[[field]]==native_counts[[field]])
}
for(field in c("PercLoss","PercGain","SpeciesRangeChange")){
  stopifnot(is.numeric(native_counts[[field]]),length(counts[[field]])==1L,
            abs(counts[[field]]-native_counts[[field]])<=0.0005000001)
}
print(counts)
print("PROJECTION VERIFIED")
