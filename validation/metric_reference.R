options(warn=1,digits=16)
suppressPackageStartupMessages(library(biomod2))
stopifnot(packageVersion("biomod2")==package_version("4.3-4-9"))
args=commandArgs(TRUE)
stopifnot(length(args)==1,dir.exists(args[1]))
setwd(args[1])
set.seed(3312)
n=80L
obs=sample(rep(c(1,0),times=c(23,57)))
cases=list(balanced=round(runif(n)*.55+.4*obs,4),
           ties=sample(0:8,n,replace=TRUE)/8,uncorrelated=round(runif(n),4),
           perfect=obs,reverse=1-obs,constant=rep(.36,n),
           skewed=pmin(.999,round(rbeta(n,1,4)+.15*obs,4)),rare=round(runif(n),3))
metrics=c("TSS","KAPPA","POD","SR","POFD","FAR","ACCURACY","BIAS","CSI","ETS","OR","ORSS","AUCroc","AUCprg","BOYCE","MPA")
inputs=list()
ref=list()
for(k in names(cases)){
  y=if(k=="rare") as.numeric(seq_len(n)<=4) else obs
  p=cases[[k]]
  inputs[[k]]=data.frame(case=k,obs=y,fit=p)
  for(name in metrics){
    for(cut in c(0.2,0.5,0.8,NA)){
      result=tryCatch(bm_FindOptimStat(metric.eval=name,obs=y,fit=p,threshold=if(is.na(cut))NULL else cut),error=function(e)e)
      if(inherits(result,"error")){
        cat(k,name,cut,conditionMessage(result),"\n")
        item=data.frame(case=k,name=name,input=cut,score=NA,cutoff=NA,status="error")
      }else{
        stopifnot(nrow(result)==1)
        item=data.frame(case=k,name=name,input=cut,score=result$best.stat,cutoff=result$cutoff,status="ok")
      }
      ref[[length(ref)+1]]=item
    }
  }
}
write.csv(do.call(rbind,inputs),"metric_inputs.csv",row.names=FALSE)
write.csv(do.call(rbind,ref),"metric_scores.csv",row.names=FALSE)
print(table(do.call(rbind,ref)$status))
cat("METRIC TESTS COMPLETE\n")
