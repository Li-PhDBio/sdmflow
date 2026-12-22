# Reference selections on the locked data. Store record and cell IDs separately.
options(warn=1,digits=16)
suppressPackageStartupMessages(library(biomod2))
suppressPackageStartupMessages(library(terra))
stopifnot(packageVersion("biomod2")==package_version("4.3-4-9"))
args=commandArgs(TRUE)
stopifnot(length(args)==2L,dir.exists(args[2]))
base=normalizePath(args[1])
setwd(args[2])
obs=read.csv(file.path(base,"observations.csv"))
keys=c("bio3","bio4","bio7","bio11","bio12")
grid=rast(file.path(base,"current",paste0(keys,".tif")))
names(grid)=keys
xy=obs[,c("longitude","latitude")]
cells=cellFromXY(grid,as.matrix(xy))
stopifnot(!anyDuplicated(cells),length(cells)==2488)
is_presence=obs$presence==1
env=terra::extract(grid,as.matrix(xy))
response=ifelse(is_presence,1,NA_real_)
table=data.frame(species="GuloGulo",xy,response=response,env)
write.csv(table,"candidates.csv",row.names=FALSE)
make=function(x,fields){
  tmp=vect(x,geom=c("longitude","latitude"),crs=crs(grid))
  values(tmp)=fields
  tmp
}
sites=make(xy[is_presence,],data.frame(resp=rep(1,sum(is_presence))))
all_points=make(xy,data.frame(resp=response))
variables=make(xy,env)
hole=grid[[1]]
reserved=cells[!is_presence][seq(1,sum(!is_presence),by=5)]
values(hole)=1
hole[reserved]=NA
writeRaster(hole,"mask.tif",datatype="INT1U",NAflag=255,gdal=c("COMPRESS=DEFLATE","PREDICTOR=1"))
blocked=terra::mask(grid,hole)
run=function(key,method,n,seed=42,source=grid,locations=sites,aggr=NULL,min=0,max=NULL){
  cat("\nBEGIN",key,"\n")
  ans=bm_PseudoAbsences(resp.var=locations,expl.var=source,strategy=method,nb.rep=length(n),nb.absences=n,
    dist.min=min,dist.max=max,sre.quant=.1,fact.aggr=aggr,seed.val=seed)
  stopifnot(ncol(ans$pa.tab)==length(n))
  ids=cellFromXY(grid,as.matrix(ans$xy))
  out=list()
  for(j in seq_along(n)){
    # Equal sizes are emitted together by the reference, restore the requested index.
    order=unlist(lapply(unique(n),function(size)which(n==size)))
    used=which(ans$pa.tab[,match(j,order)]&is.na(ans$sp))
    id=ids[used]
    stopifnot(all(is.finite(id)),!anyDuplicated(id),length(id)==n[j])
    out[[j]]=data.frame(run=j,cell=id-1,lon=ans$xy[used,1],lat=ans$xy[used,2],ans$env[used,,drop=FALSE])
  }
  write.csv(do.call(rbind,out),paste0(key,".csv"),row.names=FALSE)
  if(!is.null(aggr)){
    fm=BIOMOD_FormatingData(resp.var=rep(1,nrow(xy[is_presence,])),resp.name="GuloGulo",
       resp.xy=xy[is_presence,],expl.var=grid,PA.nb.rep=length(n),PA.nb.absences=n[1],
       PA.strategy="random",PA.fact.aggr=aggr,seed.val=seed)
    for(j in seq_along(n)){
      rows=which(fm@PA.table[,j])
      ids=cellFromXY(grid,as.matrix(fm@coord[rows,]))
      z=data.frame(cell=ids-1,response=ifelse(is.na(fm@data.species[rows]),0L,1L),
                   fm@data.env.var[rows,,drop=FALSE])
      stopifnot(setequal(z$cell[z$response==0],out[[j]]$cell))
      write.csv(z,paste0(key,"-full-",j,".csv"),row.names=FALSE)
    }
  }
  message("PASS ",key," ",sum(n))
}
checks=list(
  raster=list("random",c(200,200,200)),
  varying=list("random",c(120,80,120,70),314L),
  masked=list("random",c(100,200),2718L,blocked),
  sre=list("sre",c(180,180,180)),
  band=list("disk",c(13,16),min=120000,max=210000),
  outside=list("disk",c(350,350),min=250000),
  coarser=list("random",c(100,100),aggr=2L),
  coarse3=list("random",c(35,35),aggr=3L),
  points=list("random",c(200,200),42L,variables,all_points),
  pointsizes=list("random",c(100,130,100),314L,variables,all_points),
  single=list("random",c(300)),
  points_sre=list("sre",c(140,140),42L,variables,all_points))
failures=c()
for(key in names(checks)){
 tryCatch(do.call(run,c(list(key),checks[[key]])),error=function(e){
    message("FAILED ",key," ",conditionMessage(e))
    failures<<-c(failures,key)
 })
}
if(length(failures))stop(paste(failures,collapse=","))
cat("BACKGROUND COMPLETE\n")
