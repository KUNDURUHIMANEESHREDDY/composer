use std::{fs,io::{self,Read}};
fn main()->Result<(),Box<dyn std::error::Error>>{
    let a=std::env::args().skip(1).collect::<Vec<_>>();
    if a.len()!=3{return Err("usage: composer-pg-pool <model.json> <replicas:1-4> <loopback-port:0 for automatic>".into());}
    let m=fs::symlink_metadata(&a[0])?;
    if !m.is_file()||m.file_type().is_symlink()||m.len()>1048576{return Err("invalid model file".into());}
    let mut data=Vec::new();fs::File::open(&a[0])?.take(1048577).read_to_end(&mut data)?;
    if data.len()>1048576{return Err("model exceeds bound".into());}
    composer_orchestration::run_postgres_pool(&serde_json::from_slice(&data)?,a[1].parse()?,a[2].parse()?).map_err(io::Error::other)?;
    Ok(())
}
