# 两个微型回归测试的 R 依据
d <- data.frame(x=seq_len(45), y=as.numeric(((1:45)*7)%%19<6))
set.seed(81)
g <- gbm::gbm(y~x,data=d,distribution="bernoulli",n.trees=4,interaction.depth=1,
              n.minobsinnode=4,shrinkage=.1,bag.fraction=.5,verbose=FALSE)
options(digits=17)
print(predict(g,d,n.trees=4,type="response")[c(1,12,17,19,20,45)])
print(sapply(1:4,function(i)gbm::pretty.gbm.tree(g,i)$SplitCodePred[1]))
i <- 1:49
x <- data.frame(i,b=(i*13)%%53,c=(i*7)%%59,d=(i*5)%%61,e=(i*19)%%67)
y <- factor(as.integer(i%%6==0),levels=0:1)
set.seed(2)
m <- randomForest::randomForest(x=x,y=y,weights=rep(1,49),ntree=12,mtry=1,nodesize=1,
          replace=TRUE,strata=y,sampsize=c(8L,8L),importance=FALSE)
print(rowSums(predict(m,x,predict.all=TRUE)$individual=="1"))
