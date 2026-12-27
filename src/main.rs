use localworkspace::mcp::LocalWorkspaceServer;
use rmcp::{transport::stdio, ServiceExt};
use std::{error::Error, path::PathBuf};

const DEFAULT_MAX_READ_BYTES: u64 = 256 * 1024;

fn arguments() -> Result<(PathBuf, u64), Box<dyn Error>> {
    let mut root = std::env::current_dir()?;
    let mut max_read_bytes = DEFAULT_MAX_READ_BYTES;
    let mut args = std::env::args_os().skip(1);

    while let Some(arg) = args.next() {
        match arg.to_string_lossy().as_ref() {
            "--root" => {
                root = args.next().ok_or("--root requires a directory")?.into();
            }
            "--max-read-bytes" => {
                max_read_bytes = args.next()
                    .ok_or("--max-read-bytes requires an integer")?
                    .to_string_lossy().parse()?;
                if max_read_bytes == 0 {
                    return Err("--max-read-bytes must be greater than zero".into());
                }
            }
            "--version" | "-V" => {
                println!("localworkspace {}", env!("CARGO_PKG_VERSION"));
                std::process::exit(0);
            }
            "--help" | "-h" => {
                println!("LocalWorkspace MCP server\n\nUSAGE:\n  localworkspace [--root DIR] [--max-read-bytes N]\n\nThe server communicates over MCP stdio. Standard output is reserved for protocol messages.");
                std::process::exit(0);
            }
            unknown => return Err(format!("unknown argument: {unknown}").into()),
        }
    }
    Ok((root, max_read_bytes))
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let (root, max_read_bytes) = arguments()?;
    let server = LocalWorkspaceServer::new(root, max_read_bytes)?;
    let service = server.serve(stdio()).await?;
    service.waiting().await?;
    Ok(())
}
