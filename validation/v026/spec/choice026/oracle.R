# Independent dense Euclidean distances and rank-based CV score oracle.
# Uses only synthetic QA fixtures, base R and the preinstalled JSON reader.
stopifnot(getwd()=="/work/spec/choice026")
options(stringsAsFactors=FALSE, digits=16, warn=1)
cases <- c("main","denom0","denom1","changed_hold","changed_external","within","flipped")
meta <- list()
scores <- list()
read <- function(p) read.csv(p,check.names=FALSE,stringsAsFactors=FALSE)
for (case in c(cases,"boundary")) {
  where <- file.path(case,"out")
  inf <- jsonlite::fromJSON(file.path(where,"aoa.json"))
  stopifnot(identical(inf$normalization$method,"all_pairs"), inf$density, inf$lpd_boundary=="inclusive")
  d <- read(file.path(case,"input.csv"))
  cols <- if(case=="boundary") "a" else c("a","z")
  stopifnot(identical(inf$retained_variables,cols))
  # Standardize only retained fields. The deliberately redundant duplicate never enters distances.
  x <- as.matrix(d[,cols,drop=FALSE])
  avg <- colMeans(x); sigma <- apply(x,2,sd)
  std <- scale(x,center=avg,scale=sigma)
  n <- nrow(std)
  ds <- as.matrix(dist(std))
  mean_d <- mean(ds[upper.tri(ds)])
  cross <- ds
  cross[outer(d$fold,d$fold,"==")] <- Inf
  nn <- apply(cross,1,min)
  trainDI <- nn/mean_d
  q <- unname(quantile(trainDI,c(0.25,0.75),type=7))
  th <- min(max(trainDI),q[2]+1.5*(q[2]-q[1]))
  training_error <- max(abs(inf$training_di_in_samples_csv_order-trainDI))
  for (scenario in c("current","novel")) {
    newdata <- if(scenario=="current")d else read(file.path(case,"new.csv"))
    z <- scale(as.matrix(newdata[,cols,drop=FALSE]),center=avg,scale=sigma)
    distances <- as.matrix(dist(rbind(std,z)))[n+seq_len(nrow(z)),seq_len(n),drop=FALSE]
    refDI <- apply(distances,1,min)/mean_d
    area <- as.integer(refDI<=th)
    closed <- rowSums(distances<=mean_d*th)
    strict <- rowSums(distances/mean_d<th)
    actual <- read(file.path(where,scenario,"predictions.csv"))
    stopifnot(nrow(actual)==nrow(z))
    meta[[length(meta)+1]] <- data.frame(case,scenario,n_training=n,n_prediction=nrow(actual),
        scale_error=max(abs(inf$sample_sd-sigma)),mean_distance_error=abs(mean_d-inf$mean_pairwise_distance),
        nearest_error=max(abs(nn-inf$training_di_in_samples_csv_order*inf$mean_pairwise_distance)),
        train_di_error=training_error,threshold_error=abs(th-inf$threshold),prediction_di_error=max(abs(actual$DI-refDI)),
        support_mismatch=sum(actual$AOA!=area),lpd_mismatch=sum(actual$LPD!=closed),
        strict_lpd_mismatch=sum(actual$LPD!=strict), boundary_ties=sum(closed-strict))
  }
  if (case=="boundary") next
  for (path in list.dirs(file.path(where,"folds/selection/MAXNET"),recursive=FALSE)) {
    id <- basename(path)
    trial <- read(file.path(path,"candidates.csv"))
    p <- read(file.path(path,"predictions.csv"))
    beta <- read(file.path(path,"coefficients.csv"))
    for (i in seq_len(nrow(trial))) {
      rows <- p[p$candidate==i,]
      refit <- rows[rows$partition=="refit",]
      b <- beta$coefficient[beta$candidate==i]
      k <- sum(b!=0)
      v <- exp(refit$log_raw)
      w <- refit$response==1
      nocc <- sum(w)
      nbg <- sum(!w)
      ll <- sum(log(v[w]/sum(v[!w])))
      ic <- if(nocc>k+1) 2*k-2*ll+2*k*(k+1)/(nocc-k-1) else NA_real_
      stat <- sapply(sort(unique(rows$inner_fold[rows$inner_fold>0])),function(f) {
        q <- rows[rows$inner_fold==f,]
        vp <- q$partition=="validation"
        pt <- q$score[q$partition=="training" & q$response==1]
        y <- q$response[vp]==1
        npos <- sum(y); nneg <- sum(!y)
        train_cutoff <- as.numeric(quantile(pt,.1,type=7))
        prob <- q$score[vp]
        auc <- (sum(rank(prob,ties.method="average")[y])-npos*(npos+1)/2)/(npos*nneg)
        c(auc,mean(prob[y]<train_cutoff),mean(prob[y]<min(pt)))
      })
      stopifnot(identical(is.na(ic),is.na(trial$aicc[i])))
      scores[[length(scores)+1]] <- data.frame(case,id,candidate=i,k,denominator=nocc-k-1,
        k_mismatch=as.integer(k!=trial$ncoef[i]),n_mismatch=as.integer(nocc!=trial$presence_n[i]||nbg!=trial$background_n[i]),
        aicc_error=abs(ic-trial$aicc[i]),auc_error=abs(mean(stat[1,])-trial$auc[i]),
        or10_error=abs(mean(stat[2,])-trial$or10[i]),or_mtp_error=abs(mean(stat[3,])-trial$or_mtp[i]))
    }
  }
}
meta <- do.call(rbind,meta)
scores <- do.call(rbind,scores)
write.csv(meta,"r-support.csv",row.names=FALSE)
write.csv(scores,"r-choice.csv",row.names=FALSE)
print(sessionInfo())
print(meta)
print(sapply(scores[6:ncol(scores)],max,na.rm=TRUE))
stopifnot(nrow(scores)==104,nrow(meta)==16,sum(meta$support_mismatch)==0,
          sum(meta$lpd_mismatch)==0,max(unlist(meta[,5:10]))<1e-9,
          max(unlist(scores[,6:ncol(scores)]),na.rm=TRUE)<1e-9)
cat("INDEPENDENT DENSE R ORACLE PASSED\n")
