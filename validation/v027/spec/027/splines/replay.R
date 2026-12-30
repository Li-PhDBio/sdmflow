# Split diagnostics. These checks deliberately fix one stage and are NOT the primary package outputs.
library(jsonlite)
suppressPackageStartupMessages(library(mda))
args=commandArgs(TRUE)
target=args[1]
out=file.path(target,'fixed_basis.csv')
results=list()
files=list.files('../matrix_raw',pattern='[.]csv$',full.names=TRUE)
rmatched=read.csv('matched.csv')
build=function(model,data){
  x=scale(as.matrix(data[,unlist(model$variables)]),center=unlist(model$fits[[1]]$scale$mean),scale=unlist(model$fits[[1]]$scale$sd))
  design=lapply(model$fits[[1]]$terms,function(term){
    if(is.character(term))return(rep(1,nrow(x)))
    if('Linear'%in%names(term))return(x[,term$Linear+1])
    h=unlist(term$Hinge)
    pmax(0,h[3]*(x[,h[1]+1]-h[2]))
  })
  do.call(cbind,design)
}
refit=function(x,y,train){
  xt=x[train,];y=y[train]
  u=rep(0,ncol(x))
  lam=1e-10
  last=Inf
  eta=qlogis((y+.5)/2)
  for(i in 1:120){
    mu=binomial()$linkinv(eta)
    w=mu*(1-mu);z=eta+(y-mu)/w
    # QR on the augmented design is independent of the Rust normal-equation path.
    design=rbind(sqrt(w)*xt,sqrt(lam)*diag(ncol(x)))
    b=qr.solve(design,c(sqrt(w)*z,rep(0,ncol(x))),tol=1e-12)
    for(j in 0:32){
      eta=as.numeric(xt%*%b)
      v=ifelse(y==1,-eta,eta)
      cost=2*sum(pmax(v,0)+log1p(exp(-abs(v))))+lam*sum(b*b)
      if(cost<=last)break
      b=(b+u)/2
    }
    ratio=abs(cost-last)/(0.1+cost)
    if(ratio<1e-8)break
    last=cost
    u=b
  }
  stopifnot(ratio<1e-8)
  list(pred=as.vector(binomial()$linkinv(x[!train,]%*%b)),iterations=i)
}
for(f in files) {
  sp=sub('[.]csv$','',basename(f))
  d=read.csv(f);folder=file.path(target,paste0(sp,'_42'))
  obs=read.csv(file.path(folder,'samples.csv'))
  obs=obs[order(obs$source_row),]
  stopifnot(all(obs$source_row==d$source_row),all(obs$fold==d$fold))
  for(alg in c('MARS','FDA')){
    yy=rmatched[rmatched$species==sp&rmatched$algorithm==alg&rmatched$seed==42,]
    stopifnot(all(yy$source_row==d$source_row))
    for(k in 1:5){
      training=d$fold!=k
      v=fromJSON(file.path(folder,'folds',paste0('RUN',k),alg,'models.json'),simplifyVector=FALSE)
      X=build(v,d)
      rust=obs[!training,paste0('oof_',alg)]
      if(alg=='MARS'){
        audit=v$fits[[1]]$binomial_fit
        res=refit(X,d$observed,training);pred=res$pred;steps=res$iterations
        actual=audit$iterations;boundary=audit$boundary_rows
      } else {
        # Use mda posterior on the exact same predictor subspace as the Rust fit.
        df=data.frame(observed=d$observed,Z=X[,-1,drop=FALSE])
        fit=mda::fda(observed~.,data=df[training,],method=mda::polyreg,degree=1)
        pred=as.numeric(predict(fit,newdata=df[!training,],type='posterior')[,2])
        actual=steps=boundary=NA_integer_
      }
      err=abs(pred-rust)
      stopifnot(all(is.finite(err)))
      results[[length(results)+1]]=data.frame(algorithm=alg,species=sp,seed=42,fold=k,n=length(err),max_same_basis=max(err),
         mean_same_basis=mean(err),max_raw=max(abs(yy$r_prediction[!training]-rust)),rust_iterations=actual,r_iterations=steps,rust_boundary=boundary)
    }
  }
  write.csv(do.call(rbind,results),out,row.names=FALSE)
}
d=do.call(rbind,results)
print(aggregate(cbind(max_same_basis,mean_same_basis,max_raw)~algorithm,data=d,max))
stopifnot(nrow(d)==60)
