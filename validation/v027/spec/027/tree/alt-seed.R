# Isolated binary classification references. Predictions remain on the native probability scale.
options(digits=17,warn=1,stringsAsFactors=FALSE)
args <- commandArgs(TRUE)
stopifnot(length(args)==3L)
algo <- args[1]; profile <- args[2]; dest <- args[3]
stopifnot(algo %in% c("CTA","RFd","GBM","XGBOOST"),profile %in% c("matched","reference","native_seed","biomod_seed","leaf1","gbm_full","xgb_hist","rf_vote100","unpruned","xgb_full","xgb_child1"))
stopifnot(dir.exists(dest),length(list.files(dest,all.files=TRUE,no..=TRUE))==0L)
pkg <- switch(algo,CTA="rpart",RFd="randomForest",GBM="gbm",XGBOOST="xgboost")
stopifnot(requireNamespace(pkg,quietly=TRUE))
setwd(dest)
RNGkind("Mersenne-Twister","Inversion","Rejection")
version <- as.character(packageVersion(pkg))
capture.output(sessionInfo(),file="session.txt")
info <- function(msg){cat(msg,"\n");flush.console()}
seeds <- c(42L,314L,2718L)
species_list <- c("GuloGulo","ConnochaetesGnou","PantheraOnca","PteropusGiganteus","TenrecEcaudatus","VulpesVulpes")
vars <- c("bio3","bio4","bio7","bio11","bio12")
params <- function(model,profile) {
  classic <- profile=="native_seed"
  switch(model,
    CTA=list(method="class",minsplit=20L,minbucket=7L,cp=0.01,maxdepth=30L,xval=10L,
             pruning=if(profile=="unpruned")"disabled" else "min(xerror+xstd), nsplit>0, last tied"),
    RFd=list(ntree=if(classic)500L else 100L,mtry=if(classic)1L else 2L,
             nodesize=if(classic||profile=="leaf1")1L else 3L,replace=TRUE,balanced=TRUE,
             maxnodes=NULL,unmatched="No depth limit in R; R uses class votes"),
    GBM=list(distribution="bernoulli",n.trees=100L,interaction.depth=1L,n.minobsinnode=10L,
             shrinkage=0.1,bag.fraction=if(profile=="gbm_full")1.0 else 0.5,cv.folds=0L),
    XGBOOST=list(objective="binary:logistic",nrounds=if(classic)4L else 100L,
        max_depth=if(classic)6L else 8L,eta=if(classic)0.3 else 0.08,
        subsample=if(classic||profile=="xgb_full")1.0 else 0.8,
        tree_method=if(classic||profile=="xgb_hist")"hist" else "exact",
        min_child_weight=if(classic||profile=="xgb_hist"||profile=="xgb_child1")1.0 else 0.,
        lambda=1.0,gamma=0.0,nthread=1L)
  )
}
opt <- params(algo,profile)
dput(opt,file="options.R")
fit_predict <- function(train,test,y,w,s) {
    set.seed(s)
    extras <- ""
    if (algo=="CTA"){
        tab <- data.frame(obs=factor(y,levels=c(0,1)),train)
        fit <- rpart::rpart(obs~.,data=tab,method="class",weights=w,
              control=rpart::rpart.control(minsplit=opt$minsplit,minbucket=opt$minbucket,cp=opt$cp,maxdepth=opt$maxdepth,xval=opt$xval))
        cp <- fit$cptable
        chosen <- NA_real_
        keep <- which(cp[,"nsplit"]>0)
        if(length(keep)&&profile!="unpruned"){
            score <- cp[keep,"xerror"]+cp[keep,"xstd"]
            pos <- tail(keep[score==min(score)],1)
            chosen <- cp[pos,"CP"]
            fit <- rpart::prune(fit,cp=chosen)
        }
        pred <- as.numeric(predict(fit,test,type="prob")[,"1"])
        extras <- paste("cp",format(chosen,digits=16),"splits",sum(fit$frame$var!="<leaf>"))
        attr(pred,"tree")<-fit
        attr(pred,"cpdata")<-cp
    } else if(algo=="RFd"){
        yf <- factor(y,levels=c(0,1)); ns <- min(table(yf))
        fit <- randomForest::randomForest(x=train,y=yf,weights=w,ntree=opt$ntree,mtry=opt$mtry,
                    nodesize=opt$nodesize,replace=TRUE,strata=yf,sampsize=c("0"=ns,"1"=ns),keep.forest=TRUE,importance=FALSE)
        pred <- as.numeric(predict(fit,test,type="prob")[,"1"])
        extras <- paste("n_each_class",ns,"ntree",fit$ntree)
    } else if(algo=="GBM"){
        tab <- data.frame(obs=y,train)
        fit <- gbm::gbm(obs~.,data=tab,distribution=opt$distribution,weights=w,n.trees=opt$n.trees,
          interaction.depth=opt$interaction.depth,n.minobsinnode=opt$n.minobsinnode,shrinkage=opt$shrinkage,
          bag.fraction=opt$bag.fraction,train.fraction=1,cv.folds=0,n.cores=1,keep.data=FALSE,verbose=FALSE)
        pred <- as.numeric(predict(fit,test,n.trees=opt$n.trees,type="response"))
        extras <- paste("trees",fit$n.trees)
    } else {
        dm <- xgboost::xgb.DMatrix(data=as.matrix(train),label=y,weight=w,nthread=1L)
        pars <- opt;pars$nrounds <- NULL
        pars$seed <- as.integer(s);pars$base_score <- weighted.mean(y,w);pars$verbosity <- 0L
        fit <- xgboost::xgb.train(params=pars,data=dm,nrounds=opt$nrounds,verbose=0)
        pred <- as.numeric(predict(fit,as.matrix(test)))
        extras <- paste("rounds",opt$nrounds,"base_score",format(pars$base_score,digits=16))
    }
    attr(pred,"details") <- extras
    pred
}
rasterdir <- "/work/public-reference/biomod2/current"
grid <- terra::rast(file.path(rasterdir,paste0(vars,".tif")))
names(grid) <- vars
raster_values <- terra::values(grid,mat=TRUE)
ledger <- list()
for (species in species_list) {
    input<-file.path("/work/spec/027/matrix_raw",paste0(species,".csv"))
    data<-read.csv(input,check.names=FALSE)
    stopifnot(nrow(data)==2488,identical(data$source_row,2:2489),all(is.finite(as.matrix(data[,vars]))),length(unique(data$pixel_id))==2488)
    real <- raster_values[data$pixel_id+1L,,drop=FALSE]
    delta <- max(abs(real-as.matrix(data[,vars])))
    stopifnot(is.finite(delta),delta<1e-8)
    info(paste("REREAD_TIFF",species,"matrix_roundtrip_delta",format(delta,digits=17)))
    data[,vars]<-real
    for(seed in seeds) {
        started<-Sys.time()
        job<-paste(algo,species,seed,sep="-"); info(paste("BEGIN",job,profile))
        result<-rep(NA_real_,nrow(data))
        for(k in 1:5){
            held <- data$fold==k
            rows <- which(!held)
            s <- if(algo=="CTA"||profile %in% c("reference","biomod_seed","rf_vote100"))seed else seed+k
            warnings <- character(0); details <- ""; failure <- ""
            fit <- tryCatch(withCallingHandlers({
              stopifnot(all(table(data$observed[held])>0),all(table(data$observed[rows])>0))
              v<-fit_predict(data[rows,vars],data[held,vars],data$observed[rows],rep(1,length(rows)),s)
              stopifnot(length(v)==sum(held),all(is.finite(v)),min(v)>=0,max(v)<=1)
              v
            },warning=function(w){warnings<<-unique(c(warnings,conditionMessage(w)));invokeRestart("muffleWarning")}),
            error=function(e){failure<<-conditionMessage(e);NULL})
            if(!is.null(fit)){
                result[held] <- as.numeric(fit);details<-attr(fit,"details")
                if(algo=="CTA"){
                    saveRDS(attr(fit,"tree"),paste0(job,"-",k,".rds"))
                    write.csv(attr(fit,"cpdata"),paste0(job,"-",k,"-cp.csv"),row.names=FALSE)
                }
            }
            state<-data.frame(algorithm=algo,species=species,seed=seed,fold=k,fit_seed=s,n_train=sum(!held),n_held=sum(held),
                n_pos_train=sum(data$observed[rows]),n_pos_held=sum(data$observed[held]),profile=profile,
                status=if(is.null(fit))"failed" else "ok",failure=failure,warning=paste(warnings,collapse=" | "),details=details,
                package=pkg,version=version)
            write.table(state,"fold_log.csv",sep=",",row.names=FALSE,append=length(ledger)>0,col.names=length(ledger)==0,qmethod="double")
            ledger[[length(ledger)+1L]]<-state
        }
        if (all(is.finite(result))){
            output<-data.frame(algorithm=algo,species=species,seed=seed,source_row=data$source_row,
               fold=data$fold,observed=data$observed,r_prediction=sprintf("%.17g",result),profile=profile,pixel_id=data$pixel_id)
            write.csv(output,paste0(job,"-oof.csv"),row.names=FALSE)
            info(paste("COMPLETE",job,as.numeric(difftime(Sys.time(),started,units="secs"))))
        } else info(paste("FAILED",job,"missing",sum(!is.finite(result))))
    }
}
joined<-do.call(rbind,ledger)
stopifnot(nrow(joined)==90)
if (any(joined$status!="ok"))quit(status=2)
info("ALL OOF COMPLETE")
