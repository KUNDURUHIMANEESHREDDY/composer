use composer_orchestration::{HttpCompositionModel,ModelProvider,UnifiedStage,StageCandidate,construct_verified_unified,construct_verified_auto,construct_verified_http,construct_verified_repair,construct_verified_restructure,construct_verified_expand};
use serde::Deserialize;
use std::{error::Error,fs,io::{self,Read},path::PathBuf};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request{requirement:String,stages:Option<Vec<UnifiedStage>>,catalog:Option<Vec<StageCandidate>>,http_pipeline:Option<serde_json::Value>,#[serde(default)] repair_attempts:usize,#[serde(default)] restructure_architecture:bool,#[serde(default)] expand_architecture:bool,destination:PathBuf}
fn main()->Result<(),Box<dyn Error>>{
    let args=std::env::args().skip(1).collect::<Vec<_>>();
    if args.len()!=2{return Err("usage: composer-construct-unified <ollama-model> <request.json>".into());}
    let m=fs::symlink_metadata(&args[1])?;
    if !m.is_file() || m.file_type().is_symlink() || m.len()>2*1024*1024{return Err("invalid request file".into());}
    let mut bytes=Vec::new();
    fs::File::open(&args[1])?.take(2*1024*1024+1).read_to_end(&mut bytes)?;
    if bytes.len()>2*1024*1024{return Err("request exceeds bound".into());}
    let r:Request=serde_json::from_slice(&bytes)?;
    let model=HttpCompositionModel{provider:ModelProvider::Ollama,model:args[0].clone()};
    let proof=match (r.stages,r.catalog,r.http_pipeline,r.repair_attempts,r.restructure_architecture,r.expand_architecture){
        (Some(stages),None,None,0,false,false)=>construct_verified_unified(&model,&r.requirement,&stages,&r.destination),
        (None,Some(catalog),None,0,false,false)=>construct_verified_auto(&model,&r.requirement,&catalog,&r.destination),
        (None,Some(catalog),Some(oracle),0,false,false)=>construct_verified_http(&model,&r.requirement,&catalog,&oracle,&r.destination),
        (None,Some(catalog),Some(oracle),limit,false,false)=>construct_verified_repair(&model,&r.requirement,&catalog,&oracle,&r.destination,limit),
        (None,Some(catalog),Some(oracle),limit,true,false)=>construct_verified_restructure(&model,&r.requirement,&catalog,&oracle,&r.destination,limit),
        (None,Some(catalog),Some(oracle),limit,true,true)=>construct_verified_expand(&model,&r.requirement,&catalog,&oracle,&r.destination,limit),
        _=>Err("provide exactly one of stages or catalog; repair requires catalog and HTTP acceptance".into())
    }.map_err(io::Error::other)?;
    println!("{}",serde_json::to_string_pretty(&proof)?);
    Ok(())
}
