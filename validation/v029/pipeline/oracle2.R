options(warn=1,digits=17,java.parameters=c("-Djava.awt.headless=true","-Xmx512m"))
suppressPackageStartupMessages(library(ENMeval))
suppressPackageStartupMessages(library(terra))
args=commandArgs(TRUE)
out=file.path(getwd(),args[1]); stopifnot(dir.create(out));setwd(out)
for(n in c("ENMeval","maxnet","predicts","terra","glmnet","dplyr","rangeModelMetadata","ecospat")){
  cat(n,as.character(packageVersion(n)),"\n")
}
savecsv=function(x,f) write.table(x,f,sep=",",quote=FALSE,row.names=FALSE,na="NA")
i=0:319
# Explicit parentheses avoid R's special operator priority.
a=((i*31)%%331-135)/10
b=((i*11)%%337-90)/10
z=as.integer((a>2 & b<10 & i%%3!=0)| i%%13==0)
raw=data.frame(species="EnmSample",lon=100.5+i%%20,lat=25.5-i%/%20,a=a,b=b,presence=z,fold=i%%4+1)
o=raw[raw$presence==1,2:5];g=raw[raw$presence==0,2:5]
test=data.frame(lon=130.5+0:8,lat=23.5,a=3:11,b=-6:2)
savecsv(raw,"raw.csv")
savecsv(cbind(species="EnmSample",test),"test.csv")
r=rast(nrows=16,ncols=20,xmin=100,xmax=120,ymin=10,ymax=26,nlyrs=2,crs="EPSG:4326")
values(r)=cbind(a,b);names(r)=c("a","b")
for(k in names(r)) terra::writeRaster(r[[k]],paste0(k,".tif"),datatype="FLT8S")
results=list()
check=function(id,algo,method,fc=c("L","LQ"),rm=c(1,2),raster=FALSE,bg="full",clamp=TRUE,af=2,nulls=0,orient="lat_lon"){
  cat("\nBEGIN",id,"\n")
  opts=list(algorithm=algo,partitions=method,orientation=orient,aggregation=as.list(af),kfolds=4,validation_bg=bg,
      fc=as.list(fc),rm=as.list(rm),do_clamp=clamp,null_iterations=nulls)
  cfg=list(observations="raw.csv",response="binary",weights="uniform",seed=42,enmeval=opts)
  if(raster){cfg$layers=c("a.tif","b.tif")}else{cfg$table_columns=c("a","b")}
  grps=if(method=="user")list(occs.grp=raw$fold[raw$presence==1],bg.grp=raw$fold[raw$presence==0]) else NULL
  if(method=="testing")cfg$evaluation="test.csv"
  if(nulls>0)cfg$enmeval$null_candidate=1
  jsonlite::write_json(cfg,paste0(id,".json"),pretty=TRUE,auto_unbox=TRUE)
  ans=tryCatch({
    set.seed(42)
    obs=if(raster)o[,1:2] else o
    bgs=if(raster)g[,1:2] else g
    tune=if(algo=="bioclim")list(tails="both") else list(fc=fc,rm=rm)
    fitted=ENMevaluate(occs=obs,bg=bgs,envs=if(raster)r else NULL,
        partitions=method,algorithm=algo,tune.args=tune,user.grp=grps,
        partition.settings=list(kfolds=4,orientation=orient,aggregation.factor=af),
        other.settings=list(validation.bg=bg,abs.auc.diff=TRUE,pred.type="cloglog"),
        occs.testing=if(method=="testing")test else NULL,
        doClamp=clamp,taxon.name="EnmSample",parallel=FALSE,raster.preds=raster,quiet=TRUE)
    savecsv(fitted@results,paste0(id,"-results.csv"))
    savecsv(fitted@results.partitions,paste0(id,"-parts.csv"))
    savecsv(data.frame(group=c(as.character(fitted@occs.grp),as.character(fitted@bg.grp))),paste0(id,"-groups.csv"))
    if(raster) savecsv(values(fitted@predictions),paste0(id,"-pred.csv"))
    if(method=="randomkfold" && algo=="maxnet" && nulls==0){
      histo=tryCatch(evalplot.envSim.hist(fitted,return.tbl=TRUE,quiet=TRUE),error=function(e){message(e);NULL})
      if(!is.null(histo))savecsv(histo,paste0(id,"-mess.csv"))
    }
    if(nulls>0){
      set.seed(42)
      nt=ENMnulls(fitted, mod.settings=if(algo=="bioclim")list(tails="both")else list(fc=fc[1],rm=rm[1]),
                  no.iter=nulls,parallel=FALSE,quiet=TRUE)
      saveRDS(nt,paste0(id,"-null.rds"))
      for(n in slotNames(nt)){
        obj=slot(nt,n);if(is.data.frame(obj))savecsv(obj,paste0(id,"-null-",n,".csv"))
      }
    }
    list(id=id,status="ok",n=nrow(fitted@results),cv=nrow(fitted@results.partitions))
  },error=function(e){message(e);list(id=id,status="error",reason=conditionMessage(e))})
  results[[id]]<<-ans
  jsonlite::write_json(results,"reference.json",pretty=TRUE,auto_unbox=TRUE)
}
check("random","maxnet","randomkfold")
check("nofold","maxnet","none")
check("user","maxnet","user",bg="partition",clamp=FALSE)
check("block","maxnet","block",clamp=FALSE)
check("blockclamp","maxnet","block")
check("testing","maxnet","testing")
check("bio","bioclim","randomkfold")
check("leave1","bioclim","jackknife")
check("nullbio","bioclim","block",clamp=FALSE,nulls=5)
check("nullnet","maxnet","randomkfold",fc="L",rm=1,nulls=4)
check("grids","maxnet","none",raster=TRUE)
check("chess","maxnet","checkerboard",raster=TRUE,af=2,clamp=FALSE)
check("nested","maxnet","checkerboard",raster=TRUE,af=c(2,3),clamp=FALSE)
check("java","maxent.jar","randomkfold",fc=c("L","LQ"),rm=1)
check("java_grid","maxent.jar","none",fc=c("L","LQ"),rm=1,raster=TRUE)
print(vapply(results,function(x)x$status,""))
