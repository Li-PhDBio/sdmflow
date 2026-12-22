options(warn=1)
suppressPackageStartupMessages(library(terra))
args=commandArgs(TRUE)
stopifnot(length(args)%in%2:3)
if(length(args)==3L)stopifnot(args[3]=="all")
codes=if(length(args)==3L)c(3857,32601:32660,32701:32760) else c(3857,32650,32756)
for(epsg in codes){
  source=file.path(args[1],as.character(epsg))
  original=rast(file.path(source,"projected.tif"))
  template=rast(file.path(source,"anchor.tif"))
  stopifnot(same.crs(original,paste0("EPSG:",epsg)))
  result=function(dir)rast(file.path(args[2],dir,"current","probability.tif"))
  for(method in c("nearest","bilinear")){
    x=result(paste0(epsg,"-",method))
    masked=result(paste0("masked-",epsg,"-",method))
    stopifnot(compareGeom(x,template),compareGeom(masked,template),same.crs(x,"EPSG:4326"))
    keep=read.csv(file.path(source,"records.csv"))$keep==1
    stopifnot(all(is.finite(values(x))),all(is.finite(values(masked,mat=FALSE))==keep))
  }
  geo=result(paste0("only-",epsg))
  stopifnot(same.crs(geo,"EPSG:4326"),nrow(geo)==nrow(original),ncol(geo)==ncol(original))
  centers=xyFromCell(geo,seq_len(ncell(geo)))
  native=terra::project(centers,"EPSG:4326",paste0("EPSG:",epsg))
  valid=is.finite(cellFromXY(original,native))
  stopifnot(all(is.finite(values(geo,mat=FALSE))==valid))
  message("VERIFIED ",epsg," output grid and ",sum(valid)," projected cells")
}
