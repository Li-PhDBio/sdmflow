use std::env;
use std::fs;
use std::io::Write;
use std::path::Path;
use sdmflow_engine::{model_trait::TrainingData,models::Fitted,trees::TreeOptions};
fn main() {
 let args:Vec<_>=env::args().collect();
 let table=fs::read_to_string(&args[1]).unwrap();
 let rows:Vec<_>=table.lines().skip(1).map(|s|s.split(',').map(|t|t.parse::<f64>().unwrap()).collect::<Vec<_>>()).collect();
 let out=Path::new(&args[2]);
 fs::create_dir(out).unwrap();
 let seed=args[3].parse::<u64>().unwrap();
 let algo=&args[4];
 let profile=&args[5];
 let opt=serde_json::from_str::<TreeOptions>(&args[6]).unwrap();
 let mut csv=fs::File::create(out.join("samples.csv")).unwrap();
 writeln!(csv,"source_row,pixel_id,fold,response,oof_{algo}").unwrap();
 for fold in 1..=5u64 {
  let held=|r:&&Vec<f64>|r[2] as u64==fold;
  let train=TrainingData{
    features:rows.iter().filter(|r|!held(r)).map(|r|r[4..].to_vec()).collect(),
    labels:rows.iter().filter(|r|!held(r)).map(|r|r[3]).collect(),
    variable_names:["bio3","bio4","bio7","bio11","bio12"].into_iter().map(|s|s.into()).collect(),
    weights:None,fold_ids:None};
  let s=if profile=="reference"||algo=="CTA"{seed}else{seed+fold};
  let m=Fitted::configured(algo,&train,0.0,0.025,&opt,s).unwrap();
  if seed==42 && fold==5 || args.len()>7 {fs::write(out.join(format!("fit-{fold}.json")),serde_json::to_vec(&m).unwrap()).unwrap();}
  for r in rows.iter().filter(held) {
   writeln!(csv,"{},{},{},{},{}",r[0],r[1],r[2],r[3],m.predict(&r[4..])).unwrap();
  }
 }
}
