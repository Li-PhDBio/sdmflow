options(warn=1,digits=16)
suppressPackageStartupMessages(library(biomod2))
stopifnot(packageVersion("biomod2")==package_version("4.3-4-9"))
args=commandArgs(TRUE)
stopifnot(length(args)==2L,dir.exists(args[2]))
raw=read.csv(file.path(args[1],"observations.csv"))
data=read.csv(file.path(args[1],"reference_continuous.csv"))
stopifnot(all(data$resp==raw$presence))
setwd(args[2])
v=c("bio3","bio4","bio7","bio11","bio12")
for(ordering in c("source","reversed")){
  ids=if(ordering=="source")seq_len(nrow(raw)) else rev(seq_len(nrow(raw)))
  xy=raw[ids,c("longitude","latitude")]
  y=raw$presence[ids]
  x=data[ids,v]
  input=data.frame(species="GuloGulo",xy,response=y,x)
  write.csv(input,paste0("inputs-",ordering,".csv"),row.names=FALSE)
  fm=BIOMOD_FormatingData(resp.name="GuloGulo",resp.var=y,resp.xy=xy,expl.var=x,seed.val=42)
  out=list()
  add=function(key,z){
    cat("FOLDS",key,dim(z),"unassigned",sum(rowSums(!z)==0),"overlap",sum(rowSums(!z)>1),"\n")
    stopifnot(nrow(z)==nrow(raw),all(!is.na(z)))
    for(j in seq_len(ncol(z)))out[[paste0(key,"_",j)]]<<-as.integer(!z[,j])
  }
  add("block",bm_CrossValidation(fm,"block",do.full.models=FALSE,seed.val=42))
  for(balance in c("presences","absences")){
    for(k in c(3L,5L)){
      for(axis in c("x","y")){
        z=bm_CrossValidation(fm,"strat",strat=axis,balance=balance,k=k,do.full.models=FALSE,seed.val=42)
        add(paste("strat",axis,balance,k,sep="_"),z)
      }
      for(j in seq_along(v)){
        z=bm_CrossValidation(fm,"env",env.var=v[j],balance=balance,k=k,do.full.models=FALSE,seed.val=42)
        add(paste("env",j,balance,k,sep="_"),z)
      }
    }
  }
  write.csv(as.data.frame(out),paste0("masks-",ordering,".csv"),row.names=FALSE)
}
cat("SPATIAL COMPLETE\n")
