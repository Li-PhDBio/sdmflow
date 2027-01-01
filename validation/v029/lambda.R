options(digits=17, warn=1)
suppressPackageStartupMessages(library(ENMeval))
root=normalizePath(".")
out=commandArgs(TRUE)[1];stopifnot(dir.create(out))
files=list.files("partition/verification_optimized/rjar1",pattern="[.]lambdas$",full.names=TRUE)
stopifnot(length(files)==12L)
for(file in files){
  r=ENMeval::parse_lambdas(file)
  jsonlite::write_json(unclass(r),file.path(out,paste0(basename(file),".json")),auto_unbox=TRUE,digits=NA,na="null")
}
cat(length(files),"lambda files parsed\n")
suppressPackageStartupMessages(library(biomod2))
x=read.csv("pipeline/r2/raw.csv",stringsAsFactors=FALSE)
labels=x$presence
data=x[,c("a","b")]
curves=bm_SRE(resp.var=data.frame(example=labels),expl.var=data,new.env=data,quant=.025,do.extrem=TRUE)
pred=bm_SRE(resp.var=data.frame(example=labels),expl.var=data,new.env=data,quant=.025)
write.csv(data.frame(id=1:length(labels),score=pred[,1]),file.path(out,'sre-pred.csv'),row.names=FALSE)
write.csv(data.frame(variable=rownames(curves),lower=curves[,1],upper=curves[,2]),file.path(out,'sre-range.csv'),row.names=FALSE)
s=bm_SampleBinaryVector(labels,.7,as.logical=TRUE,seedval=42)
write.csv(data.frame(calibration=s$calibration,validation=s$validation),file.path(out,'sample.csv'),row.names=FALSE)
cat("reference",as.character(packageVersion("biomod2")),nrow(data),"SRE predictions and roles\n")
