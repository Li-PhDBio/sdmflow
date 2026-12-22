options(warn=1,digits=16)
suppressPackageStartupMessages(library(terra))
args=commandArgs(TRUE)
stopifnot(length(args)==1L,dir.exists(args[1]))
setwd(args[1])
write_layer=function(x,path){
 writeRaster(x,path,datatype="FLT8S",NAflag=-9999,gdal=c("COMPRESS=DEFLATE","PREDICTOR=1"))
}
for(epsg in c(3857,32650,32756)){
 dir.create(as.character(epsg))
 setwd(as.character(epsg))
 lon=if(epsg==32756)151 else 116
 lat=if(epsg==32756)-34 else 38
 w=rast(nrow=19,ncol=23,xmin=lon-1,xmax=lon+1,ymin=lat-1,ymax=lat+1,crs="EPSG:4326")
 xy=xyFromCell(w,1:ncell(w))
 values(w)=xy[,1]-xy[,2]
 write_layer(w,"anchor.tif")
 target=paste0("EPSG:",epsg)
 meters=terra::project(xy,"EPSG:4326",target)
 x=rast(nrow=33,ncol=37,xmin=min(meters[,1])-12543,xmax=max(meters[,1])+16432,
    ymin=min(meters[,2])-12345,ymax=max(meters[,2])+17345,crs=target)
 z=xyFromCell(x,1:ncell(x))
 values(x)=sin(z[,1]/10000)+z[,2]/30000
 write_layer(x,"projected.tif")
 disc=x;values(disc)=rep_len(1:3,ncell(disc))
 write_layer(disc,"class.tif")
 mask=x;values(mask)=as.numeric(z[,1]>median(z[,1]))
 write_layer(mask,"mask.tif")
 values_at=function(g,method)terra::extract(g,meters,method=method)[,1]
 tab=data.frame(species="Grid",longitude=xy[,1],latitude=xy[,2],response=as.integer((1:nrow(xy))%%3>0),fold=(1:nrow(xy))%%5+1,
    nearest=values_at(x,"simple"),bilinear=values_at(x,"bilinear"),
    category=values_at(disc,"simple"),keep=values_at(mask,"simple"))
 write.csv(tab,"records.csv",row.names=FALSE)
 setwd("..")
}
cat("CRS INPUTS COMPLETE\n")
