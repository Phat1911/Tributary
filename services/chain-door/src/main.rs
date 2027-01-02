fn main() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("tokio runtime");
    runtime.block_on(async {
        let config = chain_door::config::from_env().unwrap_or_else(|error| {
            eprintln!("chain-door startup refused: {}", error.name);
            std::process::exit(1);
        });
        println!(
            "chain-door cluster={} listen=127.0.0.1:{}",
            config.cluster, config.port
        );
        if let Err(error) = chain_door::http::serve(config).await {
            eprintln!("chain-door stopped: {}", error.name);
            std::process::exit(1);
        }
    });
}
