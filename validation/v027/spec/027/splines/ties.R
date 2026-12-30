suppressPackageStartupMessages(library(mda))
i=0:119
d=data.frame(temperature=i%%20,block=i%/%20)
d$observed=as.integer(d$temperature>=5&d$temperature<15)
fit=mda::fda(observed~.,data=d,method=mda::mars,penalty=1.5)
print(list(dimension=fit$dimension,basis=fit$fit$selected.terms))
