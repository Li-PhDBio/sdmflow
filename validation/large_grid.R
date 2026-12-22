# Expand the real grid by exact nearest-neighbor replication. No new ecological records.
options(warn=1,digits=16)
suppressPackageStartupMessages(library(terra))
args=commandArgs(TRUE)
stopifnot(length(args)==4L,dir.exists(args[2]),dir.exists(args[3]))
mode=args[1]
source=normalizePath(args[2])
work=normalizePath(args[3])
multiple=as.integer(args[4])
stopifnot(multiple>=2L,multiple<=64L)
setwd(work)
if(mode=="prepare"){
  stopifnot(!file.exists("inputs"))
  dir.create("inputs")
  for(name in c("bio3","bio4","bio7","bio11","bio12")){
    grid=rast(file.path(source,"current",paste0(name,".tif")))
    target=disagg(grid,fact=multiple,method="near",filename=file.path("inputs",paste0(name,".tif")),
                  datatype="FLT4S",NAflag=-9999,
                  gdal=c("TILED=YES","BLOCKXSIZE=256","BLOCKYSIZE=256","COMPRESS=DEFLATE","PREDICTOR=1"))
    stopifnot(ncell(target)==ncell(grid)*multiple^2)
    cat(name,nrow(target),ncol(target),ncell(target),"\n")
  }
}else if(mode=="check"){
  reference=jsonlite::fromJSON(file.path(source,"current","layers.json"))
  result=jsonlite::fromJSON("projection/current/layers.json")
  stopifnot(length(reference$outputs)==20,identical(reference$outputs,result$outputs),
            result$valid_pixels==reference$valid_pixels*multiple^2,result$range_comparison=="different_grid")
  inspect=function(layer){
    original=rast(file.path(source,"current",paste0(layer,".tif")))
    actual=rast(file.path("projection","current",paste0(layer,".tif")))
    stopifnot(nrow(actual)==nrow(original)*multiple,ncol(actual)==ncol(original)*multiple,
              same.crs(original,actual),all(abs(as.vector(ext(original))-as.vector(ext(actual)))<1e-7))
    expected=as.matrix(original,wide=TRUE)
    readStart(actual)
    on.exit(readStop(actual))
    ok=0
    for(i in seq_len(nrow(original))){
      observed=readValues(actual,row=(i-1L)*multiple+1L,nrows=multiple,mat=FALSE)
      relative=rep(rep(expected[i,],each=multiple),times=multiple)
      stopifnot(length(observed)==length(relative),all(is.na(observed)==is.na(relative)))
      stopifnot(all(observed[!is.na(relative)]==relative[!is.na(relative)]))
      ok=ok+length(observed)
    }
    stopifnot(ok==ncell(actual))
    cat("PASS",layer,ok,"\n")
    ok
  }
  total=sum(vapply(reference$outputs,inspect,numeric(1)))
  cat("VERIFIED",total,"including NoData, valid pixels",result$valid_pixels,"\n")
}else stop("mode must be prepare or check")
