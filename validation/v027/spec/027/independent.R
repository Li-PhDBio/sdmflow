# Independently calculate mid-rank AUC, Brier scores, correlation and classification differences.
options(digits=17)
x=read.csv("precision.csv",fileEncoding="UTF-8-BOM")
stopifnot(nrow(x)==198)
n=2488
con=file("check.f64","rb")
auc=function(y,p){
  n1=sum(y==1);n0=sum(y==0)
  (sum(rank(p,ties.method="average")[y==1])-n1*(n1+1)/2)/(n0*n1)
}
out=list()
for(k in seq_len(nrow(x))){
 a=matrix(readBin(con,"double",6*n,size=8,endian="little"),n,6)
 y=a[,1]
 for(j in 1:3){
  native=a[,j+1];ref=a[,if(j==3)6 else 5]
  err=abs(native-ref)
  out[[length(out)+1]]=data.frame(version=c("026","027_native","027_reference")[j],algorithm=x$algorithm[k],species=x$species[k],seed=x$seed[k],auc_diff=abs(auc(y,native)-auc(y,ref)),pearson=cor(native,ref),mae=mean(err),max_abs=max(err),rust_brier=mean((native-y)^2),r_brier=mean((ref-y)^2),flips_0_5=sum((native>=.5)!=(ref>=.5)),over_1e_6=sum(err>1e-6))
 }
}
stopifnot(!length(readBin(con,"raw",1)))
close(con)
write.csv(do.call(rbind,out),"Rcheck.csv",row.names=FALSE)
