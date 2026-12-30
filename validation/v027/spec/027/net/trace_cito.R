# In-process QA hook only, no package source or benchmark files are changed.
options(digits=17,warn=1)
args=commandArgs(TRUE)
sp=if(length(args)>=1L)args[1] else "TenrecEcaudatus"
seed=if(length(args)>=2L)as.integer(args[2]) else 314L
k=if(length(args)>=3L)as.integer(args[3]) else 5L
short=length(args)>=4L && args[4]=="stream"
folder=file.path("checks",paste(sp,seed,k,sep="_"))
dir.create(folder,recursive=TRUE,showWarnings=FALSE)
suppressPackageStartupMessages(library(cito))
torch::torch_set_num_threads(1L)
input=read.csv(file.path("/work/spec/027/matrix_raw",paste0(sp,".csv")))
tr=input$fold!=k
x=as.matrix(input[,c("bio3","bio4","bio7","bio11","bio12")])
middle=sweep(x,2,colMeans(x[tr,,drop=FALSE]),"-")
sd=sqrt(colSums(middle[tr,,drop=FALSE]^2)/(sum(tr)-1))
z=as.data.frame(sweep(middle,2,sd,"/"))
train=data.frame(y=as.numeric(input$observed[tr]),z[tr,,drop=FALSE])
valid=z[!tr,,drop=FALSE]
reference=read.csv(file.path("outputs/DNN/matched",sp,paste0(seed,"-",k,".csv")))
stopifnot(all(reference$source_row==input$source_row[!tr]))
held=torch::torch_tensor(as.matrix(valid),dtype=torch::torch_float32())
snapshots=new.env()
snapshots$planned=vector('list',80L)
snapshots$observed=rep(FALSE,80L)
snapshot=function()as.integer(torch::as_array(torch::torch_get_rng_state()))
peek=function(model){
    params=model$net$parameters
    stopifnot(length(params)==6)
    pieces=lapply(1:3,function(j) {
        W=torch::as_array(params[[2L*j-1L]]$detach())
        b=torch::as_array(params[[2L*j]]$detach())
        values=c(as.numeric(t(W)),as.numeric(b))
        data.frame(layer=j,position=seq_along(values),weight=values)
    })
    write.csv(do.call(rbind,pieces),file.path(folder,"r_stream.csv"),row.names=FALSE)
    state=torch::torch_get_rng_state()
    order=t(vapply(seq_len(80),function(i){
      v=as.integer(torch::as_array(torch::torch_randperm(sum(tr))$to(dtype=torch::torch_int())))
      stopifnot(all(sort(v)==0:(sum(tr)-1L)))
      snapshots$planned[[i]]=snapshot()
      v+1L
    },integer(sum(tr))))
    torch::torch_set_rng_state(state)
    write.table(order,file.path(folder,"r_permutations.csv"),sep=",",row.names=FALSE,col.names=FALSE)
}
capture_epoch=function(epoch,network){
    snapshots$observed[epoch]=identical(snapshot(),snapshots$planned[[epoch]])
    if(epoch %in% c(1L,2L,5L,10L,20L,40L,60L,80L)) {
       v=torch::with_no_grad({torch::as_array(torch::torch_sigmoid(network(held)))})
       p=data.frame(source_row=reference$source_row,epoch=epoch,prediction=as.numeric(v))
       write.csv(p,file.path(folder,paste0("r_epoch_",epoch,".csv")),row.names=FALSE)
    }
    invisible(NULL)
}
trace("train_model",where=asNamespace("cito"),tracer=quote(.GlobalEnv$peek(model)),print=FALSE)
set.seed(seed+k)
torch::torch_manual_seed(seed+k)
run=cito::dnn(y~.,data=train,hidden=c(16L,8L),loss="binomial",activation="tanh",optimizer="adam",
             lr=.01,batchsize=32L,epochs=if(short)1L else 80L,device="cpu",plot=FALSE,verbose=FALSE,ce=FALSE,
             hooks=list(function(){ .GlobalEnv$capture_epoch(epoch,model$net);NULL }))
untrace("train_model",where=asNamespace("cito"))
idx=seq_len(if(short)1L else 80L)
write.csv(data.frame(epoch=idx,same_rng=snapshots$observed[idx]),file.path(folder,"r_rng_replay.csv"),row.names=FALSE)
if(!short){
  p=as.numeric(predict(run,newdata=valid,type="response"))
  err=max(abs(p-reference$r_prediction))
  stopifnot(err<1e-7)
  cat("80-epoch direct cito max replay error",err,"\\n")
} else cat("first-epoch trace recorded\\n")
