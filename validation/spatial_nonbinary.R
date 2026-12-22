options(warn=1,digits=16)
suppressPackageStartupMessages(library(biomod2))
stopifnot(packageVersion("biomod2")==package_version("4.3-4-9"))
args=commandArgs(TRUE)
stopifnot(length(args)==2L,dir.exists(args[2]))
base=normalizePath(args[1])
setwd(args[2])
v=c("temp","precip","cover_agri","cover_water","cover_wet","sdiv_hab")
for(kind in c("count","abundance","relative","ordinal","multiclass")){
  tab=read.csv(file.path(base,kind,"stoc.csv"))
  y=switch(kind,ordinal=ordered(tab$response+1L),multiclass=factor(tab$response+1L),tab$response)
  fm=BIOMOD_FormatingData(resp.name="STOC",resp.var=y,resp.xy=tab[,c("longitude","latitude")],
          expl.var=tab[,v],data.type=kind,filter.raster=FALSE,seed.val=42)
  yy=as.numeric(fm@data.species)
  stopifnot(all(yy==as.numeric(y)),all(fm@coord[,1]==tab$longitude))
  high=if(any(yy==0)) yy>0 else yy>median(yy)
  for(seed in c(42L,314L,2718L)){
    for(method in c("random","kfold")){
      calibrated=bm_CrossValidation(fm,method,nb.rep=3,k=5,perc=0.73,do.full.models=FALSE,seed.val=seed)
      stopifnot(!anyNA(calibrated),ncol(calibrated)==if(method=="random")3 else 15)
      write.csv(1L*calibrated,paste0(kind,"-",method,"-",seed,".csv"),row.names=FALSE)
    }
  }
  catx=tab[,v]
  catx$thermal=factor(cut(tab$temp,breaks=4,labels=FALSE))
  catx$wet=factor(as.integer(tab$cover_wet>0))
  input=tab
  input$thermal=as.integer(catx$thermal)
  input$wet=as.integer(catx$wet)
  write.csv(input,paste0(kind,"-categories.csv"),row.names=FALSE)
  catfm=BIOMOD_FormatingData(resp.name="STOC",resp.var=y,resp.xy=tab[,c("longitude","latitude")],
          expl.var=catx,data.type=kind,filter.raster=FALSE,seed.val=42)
  for(seed in c(42L,314L,2718L)){
     train=bm_CrossValidation(catfm,"random",nb.rep=3,perc=0.73,do.full.models=FALSE,seed.val=seed)
     stopifnot(!anyNA(train),ncol(train)==3)
     write.csv(1L*train,paste0(kind,"-categories-",seed,".csv"),row.names=FALSE)
  }
  results=list()
  add=function(key,z){
    stopifnot(nrow(z)==nrow(tab),all(!is.na(z)))
    for(i in seq_len(ncol(z))) results[[paste0(key,"_",i)]]<<-as.integer(!z[,i])
  }
  add("block",bm_CrossValidation(fm,"block",do.full.models=FALSE,seed.val=42))
  for(side in c("presences","absences","all")){
    subset=switch(side,presences=high,absences=!high,all=rep(TRUE,length(high)))
    for(k in c(3L,5L)){
      for(method in c("strat","env")){
        grad=method=="env"
        vars=if(grad)v else c("x","y")
        direct=if(grad)bm_CrossValidation_env(fm,balance=subset,k=k,env.var=v) else
          bm_CrossValidation_strat(fm,balance=subset,k=k,strat="both")
        if(side!="all"){
          wrapper=try(bm_CrossValidation(fm,method,balance=side,k=k,strat="both",
                         env.var=v,do.full.models=FALSE,seed.val=42),silent=TRUE)
          agrees=!inherits(wrapper,"try-error") && isTRUE(all(wrapper==direct))
          cat("HIGHLEVEL",kind,method,side,k,agrees,"\n")
          if(any(yy==0))stopifnot(agrees)
        }
        for(i in seq_along(vars)){
          key=paste(method,if(grad)i else vars[i],side,k,sep="_")
          add(key,direct[,((i-1)*k+1):(i*k),drop=FALSE])
        }
      }
    }
  }
  write.csv(as.data.frame(results),paste0("masks-",kind,".csv"),row.names=FALSE)
}
cat("NONBINARY SPATIAL COMPLETE\n")
