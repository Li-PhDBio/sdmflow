import driver,os,json,csv,io,sys,time
from pathlib import Path
driver.PORT=int(os.environ['QA_PORT']);driver.BASE='http://127.0.0.1:'+str(driver.PORT)
driver.TOKEN=Path('/work/qa-'+os.environ['QA_TAG']+'.token')
opts,a=driver.new_case("restart")
a.timeout=750
base=a.request("POST","/api/example")['project']
def compare():
 result=[]
 for steps in [600,5000,20000]:
  for restart in (False,True):
   t0=time.monotonic()
   pars=dict(base.get("parameters",{}),maxnet_iterations=steps,maxnet_restart=restart)
   p=dict(base,models=['MAXNET'],parameters=pars,workers=3,importance_reps=0)
   task=a.submit('train',p,label=f'{steps}-{restart}')
   view=a.summary(task['id'])
   assert view['records']==1234 and len(view['layers'])>0
   metrics=view['metrics']['MAXNET']
   checks=[metrics['convergence']]+[row['convergence'] for row in metrics['folds']]
   assert len(checks)==6
   assert all(c['iterations']<=steps and c['limit']==steps and c['adaptive_restart']==restart for c in checks)
   assert all((c['iterations']==steps and c['status']=='iteration_limit') if not c['converged'] else (c['iterations']>=22 and c['final_change']<1e-6) for c in checks)
   row={'budget':steps,'restart':restart,'models':len(checks),'converged':sum(c['converged'] for c in checks),'restarts':sum(c['restarts'] or 0 for c in checks),'max_change':max(c['final_change'] for c in checks),'steps':[c['iterations'] for c in checks],'time':round(time.monotonic()-t0,3),'auc':metrics['out_of_fold']['raw']['AUCroc'],'id':task['id']}
   print(row,flush=True);result.append(row)
   Path("budget-results.json").write_text(json.dumps(result,indent=2))
 return result
a.test('maxnet',compare)
a.data['status']='failed' if a.data['issues'] else 'passed'
a.save()
if a.data['issues']:print(a.data['issues']);sys.exit(1)