options(warn=1,digits=16)
suppressPackageStartupMessages(library(terra))
args=commandArgs(TRUE)
stopifnot(length(args)%in%1:2,dir.exists(args[1]))
all_zones=length(args)==2L
if(all_zones)stopifnot(args[2]%in%c("all","coarse"))
fine=all_zones&&args[2]=="all"
setwd(args[1])
write_layer=function(x,path){
 writeRaster(x,path,datatype="FLT8S",NAflag=-9999,gdal=c("COMPRESS=DEFLATE","PREDICTOR=1"))
}
codes=if(all_zones)c(3857,32601:32660,32701:32760) else c(3857,32650,32756)
if(all_zones&&!fine)codes=32622L
for(epsg in codes){
 stopifnot(!file.exists(as.character(epsg)))
 dir.create(as.character(epsg))
 setwd(as.character(epsg))
 lon=if(epsg==32756)151 else 116
 lat=if(epsg==32756)-34 else 38
 if(all_zones && epsg!=3857){
   zone=epsg%%100
   lon=zone*6-183+ifelse(zone%%2==0,-.5,.5)
   lat=if(epsg>32700) -(3+(zone*17)%%70) else 3+(zone*17)%%75
 }
 w=rast(nrow=19,ncol=23,xmin=lon-1,xmax=lon+1,ymin=lat-1,ymax=lat+1,crs="EPSG:4326")
 xy=xyFromCell(w,1:ncell(w))
 values(w)=xy[,1]-xy[,2]
 write_layer(w,"anchor.tif")
 target=paste0("EPSG:",epsg)
 meters=terra::project(xy,"EPSG:4326",target)
 x=rast(nrow=if(fine)49 else 33,ncol=if(fine)73 else 37,xmin=min(meters[,1])-12543,xmax=max(meters[,1])+16432,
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
 message("Generated EPSG ",epsg)
}
cat("CRS INPUTS COMPLETE\n")
