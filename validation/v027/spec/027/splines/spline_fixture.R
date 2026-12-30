# Controlled, deterministic asymmetric nonlinear and two-tail structure.
suppressPackageStartupMessages(library(mgcv))
suppressPackageStartupMessages(library(mda))
suppressPackageStartupMessages(library(earth))
options(digits=17)
i=0:359
data=data.frame(x=((i*73)%%373)/10,z=((i*23+17)%%113)/5)
with(data,print(cor(x,z)))
score=with(data,pmax(0.01,pmin(0.97,0.92 - 0.045*abs(x-11)-0.038*abs(z-16) + 0.67*pmax(0,x-30)/7)))
data$observed=as.integer(((i*71+5)%%211)<score*211)
sample=data.frame(x=c(3,10,17,28,33,36),z=c(11,18,20,2,15,7))
for (family in c('GAM','MARS','FDA')) {
 if(family=='GAM') {
   knots=lapply(data[c('x','z')],function(v) min(v)+diff(range(v))*(-3:10)/7)
   fit=mgcv::gam(observed~s(x,bs='ps',k=10,m=c(2,2))+s(z,bs='ps',k=10,m=c(2,2)),data=data,family=binomial(),control=mgcv::gam.control(scalePenalty=FALSE),sp=c(1,1),knots=knots)
   pred=as.numeric(predict(fit,newdata=sample,type='response'))
 }
 if(family=='MARS'){
   fit=earth::earth(observed~x+z,data=data,degree=1,nk=21,penalty=1.5,pmethod='backward',glm=list(family=binomial()))
   print(cbind(fit$dirs, fit$cuts));print(fit$selected.terms)
   pred=as.numeric(predict(fit,newdata=sample,type='response'))
 }
 if(family=='FDA'){
   fit=mda::fda(observed~x+z,data=data,method=mda::mars,degree=1,nk=21,penalty=1.5)
   print(cbind(fit$fit$factor,fit$fit$cuts));print(fit$fit$selected.terms)
   pred=as.numeric(predict(fit,newdata=sample,type='posterior')[,2])
 }
 cat(family, paste(format(pred,digits=17),collapse=', '),'\n')
}
