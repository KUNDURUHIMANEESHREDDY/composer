use composer_orchestration::{DiscoveredPipelineRequest, construct_discovered_pipeline};
use std::{
    fs,
    io::{self, Read},
    path::Path,
};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    if args.len() != 1 {
        return Err(
            "usage: composer-construct-discovered <independently-reviewed-request.json>".into(),
        );
    }
    let path = Path::new(&args[0]);
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() || meta.file_type().is_symlink() || meta.len() > 2 * 1024 * 1024 {
        return Err("invalid reviewed request file".into());
    }
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(2 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > 2 * 1024 * 1024 {
        return Err("review request too large".into());
    }
    let request: DiscoveredPipelineRequest = serde_json::from_slice(&bytes)?;
    let proof = construct_discovered_pipeline(&request).map_err(io::Error::other)?;
    println!("{}", serde_json::to_string_pretty(&proof)?);
    Ok(())
}
