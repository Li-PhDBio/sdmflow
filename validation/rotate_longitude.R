options(warn=1,digits=16)
suppressPackageStartupMessages(library(terra))
args=commandArgs(TRUE)
stopifnot(length(args)==2L,dir.exists(args[2]))
for(state in c("current","future")){
  path=file.path(args[2],state)
  stopifnot(dir.create(path))
  for(name in c("bio3","bio4","bio7","bio11","bio12")){
    original=rast(file.path(args[1],state,paste0(name,".tif")))
    stopifnot(abs(xmax(original)-xmin(original)-360)<1e-6)
    shifted=rotate(original)
    stopifnot(abs(xmin(shifted))<1e-6,abs(xmax(shifted)-360)<1e-6)
    writeRaster(shifted,file.path(path,paste0(name,".tif")),datatype="FLT4S",NAflag=-9999,
                gdal=c("COMPRESS=DEFLATE","PREDICTOR=1"))
  }
}
d=read.csv(file.path(args[1],"observations.csv"))
d$longitude=d$longitude%%360
write.csv(d,file.path(args[2],"observations.csv"),row.names=FALSE)
message("LONGITUDES ROTATED")
