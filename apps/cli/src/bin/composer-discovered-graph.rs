use composer_orchestration::{
    DiscoveredGraphRequest, HttpCompositionModel, ModelProvider,
    construct_discovered_polyglot_graph, discover_graph_component_candidates,
};
use std::{
    error::Error,
    fs,
    io::{self, Read},
};
fn main() -> Result<(), Box<dyn Error>> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    if args.len() != 3 || !matches!(args[0].as_str(), "discover" | "construct") {
        return Err(
            "usage: composer-discovered-graph <discover|construct> <ollama-model> <request.json>"
                .into(),
        );
    }
    let meta = fs::symlink_metadata(&args[2])?;
    if !meta.is_file() || meta.file_type().is_symlink() || meta.len() > 2 * 1024 * 1024 {
        return Err("invalid request file".into());
    }
    let mut bytes = vec![];
    fs::File::open(&args[2])?
        .take(2 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > 2 * 1024 * 1024 {
        return Err("request exceeds bound".into());
    }
    let r: DiscoveredGraphRequest = serde_json::from_slice(&bytes)?;
    let model = HttpCompositionModel {
        provider: ModelProvider::Ollama,
        model: args[1].clone(),
    };
    let result = if args[0] == "discover" {
        discover_graph_component_candidates(&model, &r)
    } else {
        construct_discovered_polyglot_graph(&model, &r)
    }
    .map_err(io::Error::other)?;
    println!("{}", serde_json::to_string_pretty(&result)?);
    Ok(())
}
