options(warn=1,digits=17)
r=read.csv("r_oof.csv")
r=r[r$profile=="matched",]
orig=read.csv("verification/original026_networks.csv")
ann=read.csv("native_cli-ann1_ann_oof.csv")
dnn=read.csv("native_cli-ann1_matched_oof.csv")
models=rbind(ann,dnn)
x1=read.csv("native_cli-ann1_ann_by_seed.csv")
x2=read.csv("native_cli-ann1_matched_by_seed.csv")
paired=rbind(x1,x2)
base=read.csv("baseline026_by_seed.csv")
auc=function(y,p) {
    nr=sum(y==1)
    (sum(rank(p,ties.method="average")[y==1])-nr*(nr+1)/2)/(nr*sum(y==0))
}
check_stats=function(rust,y,p,reported){
    stopifnot(nrow(reported)==1)
    observed=c(auc(y,p),auc(y,rust),stats::cor(p,rust),mean(abs(p-rust)),max(abs(p-rust)))
    expected=unlist(reported[,c("r_auc","rust_auc","pearson","mae","max_abs")],use.names=FALSE)
    max(abs(observed-expected))
}
select_group=function(x,g,s,i){
    x[x$profile=="matched" & x$algorithm==g & x$species==s & x$seed==i,]
}
out=list()
for(g in c("ANN","DNN"))for(s in unique(r$species))for(i in c(42L,314L,2718L)){
   d=select_group(r,g,s,i)
   if(!nrow(d))next
   v=select_group(models,g,s,i)
   b=orig[orig$species==s & orig$seed==i,]
   b=b[order(b$source_row),]
   stopifnot(nrow(d)==2488,nrow(v)==2488,nrow(b)==2488,all(d$source_row==2:2489),
     all(d$source_row==v$source_row),all(d$source_row==b$source_row),
     all(d$fold==v$fold),all(d$fold==b$fold),all(d$observed==v$observed),all(d$observed==b$response))
   a=check_stats(v$rust_prediction,d$observed,d$r_prediction,select_group(paired,g,s,i))
   z=check_stats(b[[g]],d$observed,d$r_prediction,select_group(base,g,s,i))
   out[[length(out)+1]]=data.frame(algorithm=g,species=s,seed=i,max_paired_difference=a,max_original_difference=z)
}
ans=do.call(rbind,out)
stopifnot(nrow(ans)==36,max(ans$max_paired_difference)<1e-10,max(ans$max_original_difference)<1e-10)
write.csv(ans,"checks/statistics_replay.csv",row.names=FALSE)
cat("R independent metric replay",nrow(ans),max(ans$max_paired_difference),max(ans$max_original_difference),"\\n")
