options(warn=1,digits=16)
suppressPackageStartupMessages(library(terra))
args=commandArgs(TRUE)
stopifnot(length(args)==2L,dir.exists(args[2]))
obs=read.csv(file.path(args[1],"observations.csv"))
anchor=rast(file.path(args[1],"current","bio3.tif"))
src=rast(file.path(args[1],"current","bio4.tif"))
setwd(args[2])
xy=as.matrix(obs[,c("longitude","latitude")])
projected=project(src,"EPSG:3857",method="near")
writeRaster(projected,"bio4.tif",datatype="FLT8S",NAflag=-9999,gdal=c("COMPRESS=DEFLATE","PREDICTOR=1"))
points=project(xy,"EPSG:4326","EPSG:3857")
obs$bio3=extract(anchor,xy)[,1]
obs$bio4=extract(projected,points)[,1]
keep=complete.cases(obs)
obs=obs[keep,]
stopifnot(nrow(obs)>1000,all(table(obs$fold,obs$presence)>0))
obs$expected=NA_real_
for(k in 1:5){
  tr=obs$fold!=k
  fit=glm(presence~bio3+bio4,data=obs[tr,],family=binomial())
  obs$expected[!tr]=predict(fit,newdata=obs[!tr,],type="response")
}
write.csv(obs,"observations.csv",row.names=FALSE)
cat("Verified reference",nrow(obs),"\n")
