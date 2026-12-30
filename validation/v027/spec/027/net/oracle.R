options(warn=1,digits=17)
args <- commandArgs(TRUE)
algorithm <- args[[1]]
profile <- args[[2]]
species <- args[[3]]
seeds <- if(length(args)>=4L) as.integer(args[-(1:3)]) else c(42L,314L,2718L)
folds <- as.integer(strsplit(Sys.getenv("ORACLE_FOLDS","1,2,3,4,5"),",",fixed=TRUE)[[1]])
stopifnot(algorithm %in% c("ANN","DNN"), profile %in% c("raw","matched","population","sample","cito_default","cito_lower"))
input <- read.csv(file.path("/work/spec/027/matrix_raw",paste0(species,".csv")))
observations <- read.csv(file.path("/work/spec/next/public6_r2",species,"observations.csv"))
stopifnot(nrow(input)==2488L,identical(input$source_row,2:2489),all(input$fold==observations$fold),all(input$observed==observations$presence))
variables <- c("bio3","bio4","bio7","bio11","bio12")
x0 <- as.matrix(input[,variables])
y <- input$observed
stopifnot(all(is.finite(x0)),all(y %in% 0:1))
standard <- if (profile=="raw") "raw" else if (profile=="population" || (profile=="matched" && algorithm=="ANN")) "population" else "sample"
if (algorithm=="ANN") {
  stopifnot(packageVersion("nnet")==package_version("7.3-17"))
} else {
  stopifnot(packageVersion("cito")==package_version("1.2.1"),packageVersion("torch")==package_version("0.17.0"),torch::torch_is_installed())
  torch::torch_set_num_threads(1L)
}
dest <- file.path("outputs",algorithm,profile,species)
dir.create(dest,recursive=TRUE,showWarnings=FALSE)
preprocess <- function(train) {
  if(standard=="raw") return(x0)
  tr <- x0[train,,drop=FALSE]
  centered <- sweep(x0,2,colMeans(tr),"-")
  denom <- if(standard=="sample") nrow(tr)-1 else nrow(tr)
  deviation <- sqrt(colSums(centered[train,,drop=FALSE]^2)/denom)
  stopifnot(all(deviation>0))
  sweep(centered,2,deviation,"/")
}
fit_single <- function(seed,k) {
  tr <- input$fold!=k
  z <- as.data.frame(preprocess(tr))
  train <- data.frame(y=as.numeric(y[tr]),z[tr,,drop=FALSE])
  valid <- z[!tr,,drop=FALSE]
  set.seed(seed+k)
  elapsed <- proc.time()[[3]]
  if(algorithm=="ANN") {
    obj <- nnet::nnet(y ~ .,data=train,size=6L,maxit=300L,decay=.05,trace=FALSE,entropy=FALSE)
    p <- as.numeric(predict(obj,newdata=valid,type="raw"))
    status <- paste("BFGS",obj$convergence)
    diagnostic <- obj$value
    stopifnot(!obj$entropy,!obj$softmax,all(obj$n==c(5,6,1)))
  } else {
    torch::torch_manual_seed(seed+k)
    classic <- profile %in% c("cito_default","cito_lower")
    hidden <- if(classic)c(50L,50L) else c(16L,8L)
    rate <- if(profile=="cito_lower") .001 else .01
    batch <- if(classic)NULL else 32L
    epochs <- if(classic)100L else 80L
    opt <- if(classic)"sgd" else "adam"
    activation <- if(classic)"selu" else "tanh"
    obj <- cito::dnn(y ~ .,data=train,hidden=hidden,loss="binomial",activation=activation,optimizer=opt,
                     lr=rate,batchsize=batch,epochs=epochs,device="cpu",plot=FALSE,verbose=FALSE,ce=FALSE)
    params <- obj$training_properties
    stopifnot(all(obj$model_properties$hidden==hidden),obj$model_properties$activation==activation,
              params$optimizer[[1]]==opt,params$epochs==epochs,params$lr==rate,
              params$batchsize==if(classic)round(sum(tr)*.1) else batch)
    p <- as.numeric(predict(obj,newdata=valid,type="response"))
    status <- paste(opt,params$epochs)
    diagnostic <- params$batchsize
  }
  stopifnot(length(p)==sum(!tr),all(is.finite(p)),all(p>=0 & p<=1))
  table <- data.frame(algorithm=algorithm,species=species,seed=seed,source_row=input$source_row[!tr],
         fold=k,observed=y[!tr],r_prediction=p,profile=profile,scale=standard)
  target <- file.path(dest,paste0(seed,"-",k,".csv"))
  write.csv(table,paste0(target,".partial"),row.names=FALSE,quote=FALSE)
  stopifnot(file.rename(paste0(target,".partial"),target))
  cat("OK",algorithm,profile,species,seed,k,proc.time()[[3]]-elapsed,status,diagnostic,range(p),"\n")
}
for(seed in seeds) for(k in folds) {
   if(file.exists(file.path(dest,paste0(seed,"-",k,".csv"))))next
   fit_single(seed,k)
}
