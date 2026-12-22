options(warn=1,digits=16)
suppressPackageStartupMessages(library(biomod2))
suppressPackageStartupMessages(library(terra))
stopifnot(packageVersion("biomod2")==package_version("4.3-4-9"))
args=commandArgs(TRUE)
base=normalizePath(args[1])
setwd(args[2])
raw=read.csv(file.path(base,"reference_continuous.csv"))
xy=read.csv(file.path(base,"observations.csv"))[,c("longitude","latitude")]
n=nrow(raw)
y=ifelse(raw$resp==1,1,NA_real_)
land=cut(raw$bio11,c(-Inf,-300,-100,0,100,200,Inf),labels=FALSE)
humidity=cut(raw$bio12,c(-Inf,200,500,1000,1500,Inf),labels=FALSE)
p1=xy$longitude>50&xy$latitude>25
p2=xy$latitude>10
x=data.frame(bio3=raw$bio3,bio4=raw$bio4,thermal=factor(land),moisture=factor(humidity))
df=data.frame(species="GuloGulo",xy,response=y,bio3=raw$bio3,bio4=raw$bio4,thermal=land,moisture=humidity,
              first=p1,second=p2)
write.csv(df,"factors.csv",row.names=FALSE)
covered=data.frame(pres=raw$resp==1)
priority=data.frame(first=p1,second=p2)
for(s in c(42,314,2718)){
 for(order in c("plain","preferred")){
  set.seed(s)
  idx=bm_SampleFactorLevels(x,mask.out=covered,mask.in=if(order=="plain")NULL else priority)
  stopifnot(all(is.na(y[idx])))
  for(name in c("thermal","moisture")){
    stopifnot(setequal(unique(x[[name]][c(which(raw$resp==1),idx)]),unique(x[[name]])))
  }
  write.csv(data.frame(source_row=idx+1L),paste0(order,"-",s,".csv"),row.names=FALSE)
 }
}
tr=which(raw$resp==1)
bg=which(raw$resp==0)
user=cbind(PA1=seq_len(n)%in%c(tr,bg[seq(1,length(bg),by=4)]),
           PA2=seq_len(n)%in%c(tr,bg[seq(1,length(bg),by=3)]))
env=vect(xy,geom=c("longitude","latitude"),crs="EPSG:4326")
values(env)=data.frame(bio3=raw$bio3,bio4=raw$bio4)
sv=vect(xy,geom=c("longitude","latitude"),crs="EPSG:4326")
values(sv)=data.frame(resp=y)
r=bm_PseudoAbsences(sv,env,strategy="user.defined",user.table=as.data.frame(user),seed.val=42)
stopifnot(nrow(r$pa.tab)==n,all(r$pa.tab==user))
write.csv(data.frame(df,user),"user.csv",row.names=FALSE)
cat("FACTOR AND USER MASKS COMPLETE\n")
