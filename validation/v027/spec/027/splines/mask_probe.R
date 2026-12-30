# Probe only the first backward-step design mask of a separately built package.
# The frozen r_oof.csv is never rewritten.
args=commandArgs(TRUE)
label=args[1]
root=normalizePath(file.path("mda-mask-probe",label))
.libPaths(c(file.path(root,"lib"),.libPaths()))
suppressPackageStartupMessages(library(mda))
stopifnot(find.package("mda")==file.path(root,"lib","mda"))
fields=c('bio3','bio4','bio7','bio11','bio12')
form=as.formula(paste('observed ~',paste(fields,collapse='+')))
reference=read.csv('r_oof.csv')
rows=list()
for (f in list.files('../matrix_raw',pattern='[.]csv$',full.names=TRUE)){
 sp=sub('[.]csv$','',basename(f))
 d=read.csv(f)
 r=reference[reference$species==sp&reference$algorithm=='FDA'&reference$seed==42,]
 z=read.csv(file.path('test4',paste0(sp,'_42'),'samples.csv'))
 z=z[order(z$source_row),]
 stopifnot(all(z$source_row==d$source_row),all(r$source_row==d$source_row),all(z$fold==r$fold))
 for(k in 1:5){
  set.seed(42);train=d$fold!=k
  fit=mda::fda(form,data=d[train,],method=mda::mars,degree=1,nk=21,penalty=1.5)
  a=predict(fit,newdata=d[!train,fields],type="posterior")[,2]
  e=abs(a-z$oof_FDA[!train]); g=abs(a-r$r_prediction[!train])
  rows[[length(rows)+1]]=data.frame(label=label,species=sp,fold=k,seed=42,n=length(e),selected=paste(fit$fit$selected.terms,collapse=';'),max_to_frozen=max(g),mae_to_rust=mean(e),max_to_rust=max(e))
 }
}
result=do.call(rbind,rows)
stopifnot(nrow(result)==30)
write.csv(result,file.path(root,'probe.csv'),row.names=FALSE)
print(result[result$max_to_rust>1e-6|result$max_to_frozen>1e-6,])
print(max(result$max_to_rust))
print(max(result$max_to_frozen))
