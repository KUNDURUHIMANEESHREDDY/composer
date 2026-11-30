use composer_orchestration::{HttpCompositionModel,ModelProvider,UnifiedStage,StageCandidate,construct_verified_unified,construct_verified_auto,construct_verified_http};
use serde::Deserialize;
use std::{error::Error,fs,io::{self,Read},path::PathBuf};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request{requirement:String,stages:Option<Vec<UnifiedStage>>,catalog:Option<Vec<StageCandidate>>,http_pipeline:Option<serde_json::Value>,destination:PathBuf}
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
    let proof=match (r.stages,r.catalog,r.http_pipeline){
        (Some(stages),None,None)=>construct_verified_unified(&model,&r.requirement,&stages,&r.destination),
        (None,Some(catalog),None)=>construct_verified_auto(&model,&r.requirement,&catalog,&r.destination),
        (None,Some(catalog),Some(oracle))=>construct_verified_http(&model,&r.requirement,&catalog,&oracle,&r.destination),
        _=>Err("provide exactly one of stages or catalog; HTTP integration requires catalog".into())
    }.map_err(io::Error::other)?;
    println!("{}",serde_json::to_string_pretty(&proof)?);
    Ok(())
}
