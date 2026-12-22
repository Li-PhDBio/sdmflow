args=commandArgs(TRUE)
stopifnot(length(args)==2)
suppressPackageStartupMessages(library(terra))
for(s in c("current","future")){
 baseline=read.csv(file.path(args[1],paste0(s,"-pred.csv")),check.names=FALSE)
 for(n in c("mean","median","EMcv","EMciInf","EMciSup")){
   pattern=switch(n,mean="EMmeanBy",median="EMmedianBy",paste0(n,"By"))
   col=grep(pattern,names(baseline))
   stopifnot(length(col)==1)
   ref=baseline[,col]
   vals=values(rast(file.path(args[2],s,paste0(n,".tif"))),mat=FALSE)
   stopifnot(length(ref)==length(vals),all(is.finite(ref)==is.finite(vals)),any(is.finite(ref)))
   err=max(abs(ref-vals),na.rm=TRUE)
   print(c(s,n,sum(is.finite(ref)),err))
   tol=if(n=="EMcv")1e-5 else if(n %in% c("EMciInf","EMciSup"))0 else 1e-6
   stopifnot(err<=tol)
 }
}
print("ENSEMBLE VERIFIED")
