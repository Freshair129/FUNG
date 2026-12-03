use fung_lib::cli_client;
use genesis_block_native::{OpenOptions, Storage};
use std::{env, path::PathBuf, process};

fn main() {
    let mut args = env::args().skip(1);
    let command = args.next().unwrap_or_else(|| "help".to_string());

    match command.as_str() {
        "health" => {
            let db_path = args
                .next()
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("genesisdb"));
            match Storage::open(OpenOptions {
                path: db_path.display().to_string(),
                page_cache_mb: Some(16),
                read_only: Some(false),
                vector_dim: Some(384),
                retention: None,
            }) {
                Ok(storage) => {
                    println!(
                        "{{\"app\":\"FUNG\",\"databasePath\":\"{}\",\"storageAuthority\":\"GenesisBlockDB signed WAL\",\"stableFrontier\":{}}}",
                        db_path.display(),
                        storage.stable_frontier()
                    );
                }
                Err(error) => {
                    eprintln!("failed to open GenesisBlockDB: {error}");
                    process::exit(1);
                }
            }
        }
        "help" | "--help" | "-h" => {
            println!("{}", cli_client::USAGE);
        }
        "project" | "transcript" | "job" | "summary" => {
            // Read-only commands go through the loopback local API, never the
            // ledger directly; the connect URL comes from the environment.
            let rest: Vec<String> = env::args().skip(1).collect();
            let connect_url = env::var(cli_client::CONNECT_URL_ENV).ok();
            let code = cli_client::run(
                &rest,
                connect_url.as_deref(),
                &mut std::io::stdout(),
                &mut std::io::stderr(),
            );
            process::exit(code);
        }
        other => {
            eprintln!("unknown command: {other}");
            eprintln!("{}", cli_client::USAGE);
            process::exit(cli_client::EXIT_USAGE);
        }
    }
}
