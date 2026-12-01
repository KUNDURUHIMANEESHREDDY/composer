use composer_orchestration::{
    HttpCompositionModel, ModelProvider, discover_requirement_sources,
    discover_requirement_sources_with_apis,
};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    if !(args.len() == 2 || (args.len() == 3 && args[2] == "--api-aware")) {
        return Err(
            "usage: composer-discover-requirements <ollama-model> <natural-language requirement> [--api-aware]"
                .into(),
        );
    }
    let provider = HttpCompositionModel {
        provider: ModelProvider::Ollama,
        model: args[0].clone(),
    };
    let result = if args.len() == 3 {
        discover_requirement_sources_with_apis(&provider, &args[1])
    } else {
        discover_requirement_sources(&provider, &args[1])
    }
    .map_err(std::io::Error::other)?;
    println!("{}", serde_json::to_string_pretty(&result)?);
    Ok(())
}
