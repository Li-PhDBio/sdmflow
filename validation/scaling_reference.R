# Calibrate each GLM on a separate set of observations. Labels of the outer
# validation fold are absent from the object supplied to the reference backend.
options(warn=1,digits=16)
suppressPackageStartupMessages(library(biomod2))
stopifnot(packageVersion("biomod2")==package_version("4.3-4-9"))
args=commandArgs(TRUE)
stopifnot(length(args)==2L,dir.exists(args[2]))
base=normalizePath(args[1])
setwd(args[2])
input=read.csv(file.path(base,"reference_continuous.csv"))
xy=read.csv(file.path(base,"observations.csv"))[,c("longitude","latitude")]
x=input[,c("bio3","bio4","bio7","bio11","bio12")]
y=input$resp
stopifnot(length(y)==2488)
opts=list(GLM.binary.stats.glm=list(for_all_datasets=list(formula=bm_MakeFormula("Guide",x,type="simple"))))
summary=list()
for(prevalence in c(.10,.30,.50,.75)){
  parts=list()
  for(k in 0:5){
    keep=input$fold!=k
    fm=BIOMOD_FormatingData(resp.name="Guide",resp.var=y[keep],resp.xy=xy[keep,],expl.var=x[keep,],seed.val=42)
    mask=matrix(TRUE,nrow=sum(keep),ncol=1,dimnames=list(NULL,"_allData_allRun"))
    name=paste0("prop",100*prevalence,"fold",k)
    m=BIOMOD_Modeling(fm,modeling.id=name,models="GLM",CV.strategy="user.defined",CV.user.table=mask,
       CV.do.full.models=FALSE,OPT.strategy="user.defined",OPT.user.val=opts,OPT.user.base="default",
       prevalence=prevalence,scale.models=TRUE,metric.eval=c("AUCroc","TSS"),nb.cpu=1,do.progress=FALSE,seed.val=42)
    ids=BIOMOD_LoadModels(m)
    stopifnot(length(ids)==1L)
    obj=get(ids[1])
    fit=get_formal_model(obj)
    cal=get_scaling_model(obj)
    stopifnot(inherits(cal,"glm"),family(cal)$link=="probit",nrow(cal$model)==sum(keep))
    raw=as.numeric(predict(fit,newdata=x,type="response"))
    stopifnot(all(as.numeric(cal$y)==y[keep]),max(abs(cal$model$pred-round(raw[keep],3)))<1e-9)
    scaled=as.numeric(predict(cal,newdata=data.frame(pred=raw),type="response"))
    high=get_predictions(m)
    cat("max error in high-level prediction",max(abs(high$pred/1000-scaled[keep])),"\n")
    stopifnot(max(abs(high$pred/1000-scaled[keep]))<.000501)
    yes=unique(fit$prior.weights[fit$y==1])
    no=unique(fit$prior.weights[fit$y==0])
    stopifnot(length(yes)==1L,length(no)==1L)
    summary[[length(summary)+1L]]=data.frame(prevalence=prevalence,fold=k,positive=yes,negative=no,
            intercept=coef(cal)[1],slope=coef(cal)[2],n=sum(keep))
    parts[[k+1]]=data.frame(source_row=seq_along(y)+1L,fold=k,training=keep,raw=raw,scaled=scaled)
    message("PASS ",name," weights ",yes," ",no," calibration ",coef(cal)[1]," ",coef(cal)[2])
  }
  write.csv(do.call(rbind,parts),paste0("scale-",100*prevalence,".csv"),row.names=FALSE)
}
write.csv(do.call(rbind,summary),"coefficients.csv",row.names=FALSE)
message("SCALING COMPLETE")
