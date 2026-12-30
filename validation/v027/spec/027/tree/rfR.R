library(randomForest)
d<-read.csv("../matrix_raw/ConnochaetesGnou.csv")
d<-d[d$fold!=5,]
x<-d[,5:9]
y<-factor(d$observed,levels=0:1)
ns<-min(table(y))
s<-as.numeric(table(y))
print(cbind(s,((s/sum(s))*sum(s))/s),digits=17)
for(seed in c(42L,314L,2718L)){
 set.seed(seed)
 fit<-randomForest(x=x,y=y,weights=rep(1,nrow(x)),ntree=500,mtry=1,nodesize=1,
                   replace=TRUE,strata=y,sampsize=c(ns,ns),keep.forest=TRUE,importance=FALSE,keep.inbag=TRUE)
 tt<-do.call('rbind',lapply(seq_len(500),function(i) cbind(i,getTree(fit,i))))
 write.table(tt,file=paste0("forest",seed,".csv"),row.names=FALSE,col.names=FALSE,sep=",")
 bag<-which(fit$inbag>0,arr.ind=TRUE)
 write.table(cbind(bag,fit$inbag[bag]),file=paste0("bags",seed,".csv"),row.names=FALSE,col.names=FALSE,sep=",")
}
