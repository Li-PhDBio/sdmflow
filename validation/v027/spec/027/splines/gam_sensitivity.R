# One-change-at-a-time analysis of the distinction between a fixed P-spline
# and the thin-plate smoothing specification used by biomod2.
suppressPackageStartupMessages(library(mgcv))
options(warn=1,digits=17)
fields=c('bio3','bio4','bio7','bio11','bio12')
fps=as.formula(paste("observed ~",paste(sprintf("s(%s,bs='ps',k=10,m=c(2,2))",fields),collapse="+")))
read_gam=function(f) {
 x=read.csv(f);x[x$algorithm=='GAM'&x$seed==42,]
}
r=read_gam('matched.csv');dflt=read_gam('package_default.csv')
au=function(y,p){n=sum(y);(sum(rank(p)[y==1])-n*(n+1)/2)/n/(length(y)-n)}
metrics=list();selected=list()
for(file in list.files('../matrix_raw',pattern='[.]csv$',full.names=TRUE)){
 d=read.csv(file);s=sub('[.]csv$','',basename(file))
 fixed=r[r$species==s,];tp=dflt[dflt$species==s,]
 stopifnot(all(fixed$source_row==d$source_row),all(tp$source_row==d$source_row))
 raw=pauto=recomputed=rep(NA_real_,nrow(d))
 for (k in 1:5) {
   set.seed(42)
   idx=d$fold!=k
   knots=lapply(d[idx,fields],function(z) min(z)+diff(range(z))*(-3:10)/7)
   m=mgcv::gam(fps,data=d[idx,],family=binomial(),method="GCV.Cp",knots=knots,
      control=mgcv::gam.control(scalePenalty=FALSE),sp=rep(1,5))
   m2=mgcv::gam(fps,data=d[idx,],family=binomial(),method="GCV.Cp",knots=knots,control=mgcv::gam.control(scalePenalty=FALSE))
   x=d[!idx,fields]
   raw[!idx]=predict(m,newdata=x,type='response')
   pauto[!idx]=predict(m2,newdata=x,type='response')
   for(v in fields)x[[v]]=pmin(max(d[[v]][idx]),pmax(min(d[[v]][idx]),x[[v]]))
   recomputed[!idx]=predict(m,newdata=x,type='response')
   selected[[length(selected)+1]]=data.frame(species=s,fold=k,fixed_edf=sum(m$edf),auto_edf=sum(m2$edf),
      min_smoothing=min(m2$sp),max_smoothing=max(m2$sp),converged=m2$converged)
 }
 stopifnot(max(abs(recomputed-fixed$r_prediction))<1e-12)
 stages=list(fixed_clamped=recomputed,fixed_extrapolated=raw,auto_extrapolated=pauto,thin_auto=tp$r_prediction)
 for (j in seq_along(stages)) {
   a=stages[[max(j-1,1)]];b=stages[[j]];y=d$observed
   metrics[[length(metrics)+1]]=data.frame(species=s,profile=names(stages)[j],auc=au(y,b),mean_abs_step=mean(abs(a-b)),
    max_abs_step=max(abs(a-b)),cor_step=cor(a,b),r_to_mgcv_default=cor(b,tp$r_prediction),r_to_fixed=cor(b,recomputed))
 }
 write.csv(do.call(rbind,metrics),'gam_sensitivity.csv',row.names=FALSE)
 write.csv(do.call(rbind,selected),'gam_smoothing.csv',row.names=FALSE)
 cat(s,'complete\n')
}
