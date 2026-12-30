"""Create isolated HTTP cases and retain their summaries for cross-method QA."""
from driver import *
import sys
fixtures=Path(sys.argv.pop(1)).resolve()
assert fixtures.parent==ROOT
source=json.loads((fixtures/"checks.json").read_text())
assert source["status"]=="passed" and source["base"]==BASE
meta=source["steps"]["fixture"]
cfg,a=new_case("feature-runs")
p=a.request("POST","/api/example")["project"]
p.update(importance_reps=0)
warm=[meta["warm"],*p["layers"][1:]]
tests=[
    ("screen",p|dict(screen=dict(max_correlation=.6,max_vif=4,protect=["bio01"]))),
    ("thin",p|dict(env_filter=[dict(variable="bio01",width=.1,origin=0)])),
    ("bias",p|dict(bias_layer=meta["intensity"])),
    ("aoa",p|dict(aoa=True,aoa_options=dict(density=True,pair_sample=10000,encode_factors=False))),
    ("climate",p|dict(scenarios={"BaseCase":p["layers"],"WarmCase":warm},climate_groups=[
       dict(name="QA",period="2041-2060",pathway="test-only",scenarios={"A":"BaseCase","B":"WarmCase"},models=["GLM","SRE"])])),
    ("maxnet",p|dict(models=["MAXNET"],tune=True,parameters={"maxnet_iterations":75},
      search={"MAXNET":dict(axes={"maxnet_features":["L","LQ"],"maxnet_penalty":[1,2]},budget=4,folds=3,
          selection=dict(order=["or10","auc","ncoef"],max_or10=1,require_convergence=False,retain_candidates=True))})),
    ("vif",dict(observations=meta["vif"],models=["GLM"],cv="user",response="binary",table_columns=["x","y","z"],importance_reps=0,
        screen=dict(max_correlation=None,max_vif=5,protect=["x","y"]))),
]
for key,config in tests:
    def case():
        Path(key+"-request.json").write_text(json.dumps(config,ensure_ascii=False,indent=2))
        row=a.submit("train",config,label=key)
        rid=row["id"]
        s=a.summary(rid)
        cfg=a.get("/api/runs/"+rid+"/config")["project"]
        for flag in ("screen","bias_layer","env_filter","climate_groups","aoa_options"):
            if config.get(flag):
                expected=config[flag]
                if flag=="aoa_options" and expected.get("density") and os.environ["QA_TAG"]!="026-rc1":
                    expected={"lpd_boundary":"inclusive",**expected}
                assert cfg.get(flag)==expected,(flag,cfg.get(flag),expected)
        paths=[v["path"] for v in s["files"]]
        Path(key+"-summary.json").write_text(json.dumps(s,ensure_ascii=False,indent=2))
        records=[v for v in paths if any(t in v.lower() for t in ["bias","variable_selection","uncertainty","aoa","density","lpd","candidate","env_filter","exclusion"])]
        return dict(id=rid,n=s["records"],pos=s["presences"],special_files=records)
    a.test(key,case)
sys.exit(a.finish())
