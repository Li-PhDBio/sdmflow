options(digits=17)
q <- 0:59
x <- cbind((q%%7)-3, ((q*13)%%19)-9)
y <- as.numeric((q%%7)==4 | ((q*13)%%19)>13)
Z <- sweep(x,2,colMeans(x))
z <- sweep(Z,2,sqrt(colMeans(Z^2)),"/")
parts=list()
for (it in c(1L,2L,20L,300L)) {
 for (wt in c(FALSE,TRUE)) {
  set.seed(43L)
  v <- if (wt)ifelse(q%%3==1,2,.75) else rep(1,60)
  model <- nnet::nnet(z,y,weights=v,size=3L,decay=.05,maxit=it,trace=FALSE)
  parts[[length(parts)+1L]]=data.frame(epochs=it,weighted=wt,row=q+1L,actual=as.numeric(predict(model,z)))
  cat(it,wt,model$convergence,model$value,"\\n")
  print(as.numeric(predict(model,z[c(1,4,16,30,45,55),,drop=FALSE])))
 }
}
set.seed(43L);print(runif(13,-.7,.7))

write.csv(do.call(rbind,parts),"checks/small_ann.csv",row.names=FALSE)
