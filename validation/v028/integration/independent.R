# Synthetic integration data. Recompute from source rows and predictions in the authenticated service archive.
options(warn=2,digits=16)
args=commandArgs(TRUE);stopifnot(length(args)==1)
setwd(args[1])
read=function(file)read.csv(file,check.names=FALSE,stringsAsFactors=FALSE)
raw=read("raw.csv");raw$source_row=seq_len(nrow(raw))+1L
audit=read("train/environment_bins.csv")
rows=read("train/samples.csv")
roles=read("train/cv_roles.csv");mask=read("train/calibration.csv")
removed=read("train/variable_selection.csv")
sites=raw[raw$response==1,]
bins=pmin(39,floor((sites$a-1)*40/46))
ix=match(sites$source_row,audit$source_row)
stopifnot(!anyNA(ix),all(audit$bin_1[ix]==bins))
ch=split(audit$representative_row[ix],bins)
stopifnot(all(vapply(ch,function(x)length(unique(x))==1L,logical(1))),
          identical(sort(rows$source_row),sort(c(audit$source_row[audit$action=="kept"],raw$source_row[raw$response==0]))))
for(z in split(audit,audit$bin_1)){
 stopifnot(sum(z$action=="kept")==1,all(z$representative_row==z$source_row[z$action=="kept"]))
}
to_rad=pi/180
separation=function(a,b){
 dx=outer(a$longitude,b$longitude,"-")*to_rad
 dy=outer(a$latitude,b$latitude,"-")*to_rad
 h=sin(dy/2)^2+outer(cos(a$latitude*to_rad),cos(b$latitude*to_rad))*sin(dx/2)^2
 apply(2*6378.137*asin(sqrt(h)),1,min)
}
auc=function(y,x) {
 n=sum(y==1)
 (sum(rank(x,ties.method="average")[y==1])-n*(n+1)/2)/(n*sum(y==0))
}
checks=list();foldcheck=list()
for(k in 0:3){
 tag=if(k==0)"allRun"else paste0("RUN",k)
 part=rows
 excluded=0L
 if(k>0){
  test=rows$fold==k
  near=separation(rows,rows[test,])<=.25
  checks0=ifelse(test,"validation",ifelse(near,"excluded","training"))
  r=roles[roles$fold==k,]
  stopifnot(nrow(r)==nrow(rows),all(r$role[match(rows$source_row,r$source_row)]==checks0))
  cal=mask[match(rows$source_row,mask$source_row),paste0("_PA1_RUN",k)]
  stopifnot(identical(is.na(cal),checks0=="excluded"),all(cal[!is.na(cal)]==(checks0=="training")[!is.na(cal)]))
  part=rows[checks0=="training",]
  excluded=sum(checks0=="excluded")
 }
 selection=removed[removed$run==tag & removed$decision=="removed",]
 rho=cor(part$var_a,part$var_b,method="spearman")
 stopifnot(nrow(selection)==1,selection$variable=="b",selection$reason=="spearman",abs(rho-selection$value)<1e-12)
 folder=file.path("train/folds/selection/MAXNET",paste0("RUN",k))
 inside=read(file.path(folder,"inputs.csv"))
 stopifnot(identical(sort(inside$source_row),sort(part$source_row)))
 v=read(file.path(folder,"predictions.csv")); c=read(file.path(folder,"candidates.csv")); beta=read(file.path(folder,"coefficients.csv"))
 results=list()
 for(j in c$id){
  r=v[v$candidate==j,]
  stopifnot(all(r$source_row %in% part$source_row))
  sub=sapply(1:2,function(fold){
   pres=r$score[r$inner_fold==fold & r$partition=="training" & r$response==1]
   o=r[r$inner_fold==fold & r$partition=="validation",]
   novel=o$score[o$response==1]
   c(auc=auc(o$response,o$score),or10=mean(novel<quantile(pres,.1,names=FALSE,type=7)),or_mtp=mean(novel<min(pres)))
  })
  pred=r[r$partition=="refit",];presence=pred$log_raw[pred$response==1];bg=pred$log_raw[pred$response==0]
  peak=max(bg); ll=sum(presence-peak-log(sum(exp(bg-peak))))
  m=sum(beta$candidate==j & beta$coefficient!=0);n=length(presence)
  stopifnot(n>m+1)
  ic=2*m-2*ll+2*m*(m+1)/(n-m-1)
  results[[j]]=data.frame(id=j,ncoef=m,auc=mean(sub["auc",]),or10=mean(sub["or10",]),or_mtp=mean(sub["or_mtp",]),aicc=ic)
 }
 rr=do.call(rbind,results)
 rr$delta_aicc=rr$aicc-min(rr$aicc)
 rr$aic_weight=exp(-rr$delta_aicc/2)/sum(exp(-rr$delta_aicc/2))
 order0=with(rr,order(or10,-auc,ncoef,aicc,id));rr$rank=match(rr$id,rr$id[order0])
 for(field in names(rr))stopifnot(max(abs(rr[[field]]-c[[field]]))<1e-9)
 stopifnot(c$id[which(c$selected=="true")]==rr$id[order0[1]])
 checks[[k+1]]=data.frame(run=tag,rr,aicc_error=abs(rr$aicc-c$aicc),weight_error=abs(rr$aic_weight-c$aic_weight))
 foldcheck[[k+1]]=data.frame(run=tag,n_train=nrow(part),n_excluded=excluded,rho=rho,winner=rr$id[order0[1]])
}
a=do.call(rbind,checks);b=do.call(rbind,foldcheck)
write.csv(a,"r-candidates.csv",row.names=FALSE);write.csv(b,"r-roles.csv",row.names=FALSE)
cat("R_RECHECK",nrow(raw),nrow(audit),length(ch),nrow(rows),nrow(roles),sum(b$n_excluded),nrow(a),max(a$aicc_error),max(a$weight_error),"\n")
