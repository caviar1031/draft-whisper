mod args;
mod commands;
mod output;

use dw_core::{DraftWhisperEngine, StoragePaths};

fn main() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("Failed to create Tokio runtime for dw");

    let raw_args: Vec<String> = std::env::args().skip(1).collect();
    let exit_code = runtime.block_on(async move {
        if raw_args.first().map(String::as_str) == Some("mcp")
            && !raw_args.iter().any(|arg| arg == "--help" || arg == "-h")
        {
            if raw_args.len() > 1 {
                eprintln!("error: `draft-whisper mcp` does not accept extra arguments");
                return 1;
            }
            match StoragePaths::resolve_default() {
                Ok(paths) => {
                    let engine = DraftWhisperEngine::new(paths).with_external_app_sync(true);
                    if let Err(err) = dw_mcp::run_stdio(engine).await {
                        eprintln!("draft-whisper mcp error: {err}");
                        return 1;
                    }
                    return 0;
                }
                Err(err) => {
                    eprintln!("draft-whisper mcp error: {err}");
                    return 1;
                }
            }
        }

        let format = args::detect_output_format(&raw_args);
        match StoragePaths::resolve_default() {
            Ok(paths) => {
                let engine = DraftWhisperEngine::new(paths).with_external_app_sync(true);
                commands::run(&engine, &raw_args, format).await
            }
            Err(err) => {
                output::print_error(format, &err);
                1
            }
        }
    });

    std::process::exit(exit_code);
}
