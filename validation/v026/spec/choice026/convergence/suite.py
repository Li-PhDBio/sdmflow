from trial import *
species=['ConnochaetesGnou','TenrecEcaudatus','PteropusGiganteus','PantheraOnca','VulpesVulpes']
for name in species:
    run(name,600,False)
    run(name,600,True)
    run(name,5000,True)
print("DONE")