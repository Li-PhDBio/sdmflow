# Sensitivity to the final logistic solve. Knot selection is frozen to the R package's chosen basis.
options(digits=17)
suppressPackageStartupMessages(library(earth))
suppressPackageStartupMessages(library(mda))
fields=c('bio3','bio4','bio7','bio11','bio12')
spec=c('ConnochaetesGnou','GuloGulo','PantheraOnca','PteropusGiganteus','TenrecEcaudatus','VulpesVulpes')
dataroot='/work/spec/027/matrix_raw'
form=as.formula(paste('observed ~',paste(fields,collapse='+')))
get_auc=function(y,q) {n=sum(y); (sum(rank(q)[y==1])-n*(n+1)/2)/(n*(length(y)-n))}
model_matrix=function(m,X) {
  bg=as.matrix(X[,fields])
  cols=lapply(seq_len(nrow(m$dirs)),function(i) {
    dt=m$dirs[i,];j=which(dt!=0)
    if(!length(j))return(rep(1,nrow(bg)))
    if(dt[j]==2)return(bg[,j])
    pmax(0,dt[j]*(bg[,j]-m$cuts[i,j]))
  })
  do.call(cbind,cols)[,m$selected.terms,drop=FALSE]
}
fit_glm=function(train,test,y,ridge,maxit=120) {
  b=rep(0,ncol(train))
  prev=Inf; step=Inf
  if(ridge==0){
    fit=suppressWarnings(glm.fit(train,y,family=binomial(),control=list(maxit=maxit)))
    return(list(pred=as.numeric(binomial()$linkinv(test%*%fit$coefficients)),n=fit$iter,converged=fit$converged))
  }
  eta=qlogis((y+.5)/2)
  for(k in seq_len(maxit)){
    mu=binomial()$linkinv(eta)
    w=binomial()$mu.eta(eta)
    z=eta+(y-mu)/w
    b=solve(crossprod(train,w*train)+diag(ridge,ncol(train)),crossprod(train,w*z))
    eta=as.numeric(train%*%b)
    mu=binomial()$linkinv(eta)
    dev= -2*sum(log(ifelse(y==1,mu,1-mu)))+ridge*sum(b*b)
    step=abs(dev-prev)/(0.1+abs(dev))
    if(step<1e-8)break
    prev=dev
  }
  list(pred=as.numeric(binomial()$linkinv(test%*%b)),n=k,converged=step<1e-8)
}
prune=function(model,rows,y,pen=1.5) {
 fit=model$fit
 idx=fit$all.terms
 X=mda:::model.matrix.mars(fit,as.matrix(rows[,fields]),which=idx,full=TRUE)
 X=X[,idx,drop=FALSE]
 n=nrow(X)
 selected=seq_len(ncol(X))
 scores=c()
 out=list()
 while(length(selected)>0){
   M=X[,selected,drop=FALSE]
   b=lm.fit(M,y)
   k=length(selected)
   score=sum(b$residuals^2)/(1-(k+pen*(k-1)/2)/n)^2
   scores=c(scores,score);out[[length(scores)]]=idx[selected]
   if(k==1)break
   diag_v=diag(chol2inv(qr.R(b$qr)))
   cost=b$coefficients^2/diag_v
   selected=selected[-(which.min(cost[-1])+1)]
 }
 j=which.min(scores)
 actual=fit$selected.terms
 current_gcv=fit$gcv
 z=lm.fit(X[,match(actual,idx),drop=FALSE],y)
 k=length(actual)
 actual_score=sum(z$residuals^2)/(1-(k+pen*(k-1)/2)/n)^2
 data.frame(mda=paste(actual,collapse=';'),recomputed=paste(out[[j]],collapse=';'),identical=identical(as.integer(out[[j]]),as.integer(actual)),rss_mda=actual_score,rss_recomputed=scores[j],gcv_reported=current_gcv)
}
res=list(); tab=list(); curves=list()
rlib=read.csv("matched.csv")
for(sp in spec){
 d=read.csv(file.path(dataroot,paste0(sp,'.csv')))
 r=rlib[rlib$algorithm=='MARS'&rlib$species==sp&rlib$seed==42,]
 stopifnot(nrow(r)==nrow(d),all(r$source_row==d$source_row))
 preds=list(); diagnostics=list()
 for(k in 1:5) {
   train=d$fold!=k; y=d$observed[train]
   fit=suppressWarnings(earth::earth(form,data=d[train,],degree=1,nk=21,penalty=1.5,pmethod='backward',glm=list(family=binomial())))
   X=model_matrix(fit,d)
   stopifnot(all(is.finite(X)), max(abs(X[train,]-fit$bx))<1e-8)
   sc=apply(d[train,fields],2,sd)
   V=fit$dirs[fit$selected.terms,,drop=FALSE]
   scale=rep(1,ncol(X));scale[-1]=sc[apply(V[-1,,drop=FALSE]!=0,1,which.max)]
   X2=sweep(X,2,scale,'/')
   for(setting in c('plain25','plain120','1e-6','1e-8','1e-10','1e-12','1e-14')){
     orig=grepl('plain',setting)
     x=if(orig) X else X2
     ll=fit_glm(x[train,,drop=FALSE],x[!train,,drop=FALSE],y,if(orig)0 else as.numeric(setting),if(setting=='plain25')25 else 120)
     if (is.null(preds[[setting]])) preds[[setting]]=rep(NA_real_,nrow(d))
     preds[[setting]][!train]=ll$pred
     tab[[length(tab)+1]]=data.frame(species=sp,fold=k,setting=setting,iterations=ll$n,converged=ll$converged)
   }
   f=mda::fda(form,data=d[train,],method=mda::mars,degree=1,nk=21,penalty=1.5)
   curves[[length(curves)+1]]=cbind(data.frame(species=sp,fold=k),prune(f,d[train,],y))
 }
 for(setting in names(preds)){
   score=preds[[setting]]
   a=get_auc(d$observed,score);b=get_auc(d$observed,r$r_prediction)
   res[[length(res)+1]]=data.frame(species=sp,setting=setting,AUC=a,auc_diff=a-b,mae=mean(abs(score-r$r_prediction)),maxerr=max(abs(score-r$r_prediction)),pearson=cor(score,r$r_prediction))
 }
 cat(sp,'OK\n')
 write.csv(do.call(rbind,res),'logistic.csv',row.names=FALSE)
 write.csv(do.call(rbind,tab),'iterations.csv',row.names=FALSE)
 write.csv(do.call(rbind,curves),'fda_prune.csv',row.names=FALSE)
}
