options(warn=1)
suppressPackageStartupMessages(library(terra))
args=commandArgs(TRUE)
stopifnot(length(args)==2L)
for(code in c(32601,32660,32701,32760)){
  source=file.path(args[1],as.character(code))
  template=rast(file.path(source,"anchor.tif"))
  native=rast(file.path(source,"utm.tif"))
  for(mode in c("auto","nearest","bilinear")){
    out=rast(file.path(args[2],paste0(code,"-",mode),"current","probability.tif"))
    stopifnot(same.crs(out,"EPSG:4326"),xmin(out)<180,xmax(out)>180,xmax(out)-xmin(out)<5)
    if(mode!="auto")stopifnot(compareGeom(template,out))
    xy=xyFromCell(out,seq_len(ncell(out)))
    xy[,1]=((xy[,1]+180)%%360)-180
    uv=project(xy,"EPSG:4326",paste0("EPSG:",code))
    expected=is.finite(cellFromXY(native,uv))
    actual=is.finite(values(out,mat=FALSE))
    stopifnot(identical(as.logical(expected),as.logical(actual)))
    cat("PASS",code,mode,ncell(out),sum(actual),"\n")
  }
}
cat("DATELINE OUTPUT VERIFIED\n")
