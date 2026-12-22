# Verify the large-grid (sparse draw) path, reusing the expanded benchmark inputs.
options(warn=1)
suppressPackageStartupMessages(library(terra))
suppressPackageStartupMessages(library(biomod2))
stopifnot(packageVersion("biomod2")==package_version("4.3-4-9"))
args=commandArgs(TRUE)
stopifnot(length(args)==3L)
d=read.csv(file.path(args[1],"presences.csv"))
layers=rast(file.path(args[2],"inputs",paste0(c("bio3","bio4","bio7","bio11","bio12"),".tif")))
setwd(args[3])
stopifnot(ncell(layers)==12994560,nlyr(layers)==5L,nrow(d)==661)
obs=vect(data.frame(d[,2:3],y=1),geom=c("longitude","latitude"),crs=crs(layers))
ans=bm_PseudoAbsences(obs,layers,strategy="random",nb.absences=5000,nb.rep=2,seed.val=42)
for(i in 1:2){
 used=which(is.na(ans$sp)&ans$pa.tab[,i])
 pixels=cellFromXY(layers,as.matrix(ans$xy[used,]))-1
 stopifnot(length(pixels)==5000,!anyDuplicated(pixels))
 write.csv(data.frame(pixel_id=sort(pixels)),paste0("large",i,".csv"),row.names=FALSE)
}
message("LARGE BACKGROUND REFERENCE COMPLETE")
