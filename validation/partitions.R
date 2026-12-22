args=commandArgs(TRUE)
stopifnot(length(args)==1,dir.exists(args[1]))
suppressPackageStartupMessages(library(biomod2))
stopifnot(packageVersion("biomod2")==package_version("4.3-4-9"))
set.seed(314)
for(i in c(8,9,10,11,12,13)){
 xy=data.frame(lon=sample(1:40),lat=sample(1:40))
 y=as.integer(1:40<=i)
 env=data.frame(bio1=sample(1:40),bio2=sample(1:40))
 m=BIOMOD_FormatingData(resp.name="Partition",resp.var=y,resp.xy=xy,expl.var=env,seed.val=42)
 hold=function(method,...) {
   table=bm_CrossValidation(m,method,...,seed.val=42,do.full.models=FALSE)
   stopifnot(all(rowSums(!table)<=1))
   ifelse(rowSums(!table)==0,0,max.col(!table,ties.method="first"))
 }
 block=hold("block")
 sx=hold("strat",k=3,strat="x",balance="presences")
 sy=hold("strat",k=3,strat="y",balance="presences")
 e=hold("env",k=3,env.var="bio1",balance="presences")
 write.csv(data.frame(xy,y,env,block,sx,sy,e),file.path(args[1],paste0("partition",i,".csv")),row.names=FALSE)
}
cat("PARTITIONS COMPLETE\n")
