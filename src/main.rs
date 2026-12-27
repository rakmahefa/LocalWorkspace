use localworkspace::{WorkspacePolicy};
use localworkspace::mcp::{serve_http, LocalWorkspaceServer};
use rmcp::{transport::stdio, ServiceExt};
use std::{error::Error, net::IpAddr, path::PathBuf};

const DEFAULT_MAX_READ_BYTES: u64 = 256 * 1024;

struct Arguments {
    root: PathBuf,
    max_read_bytes: u64,
    transport: String,
    host: IpAddr,
    port: u16,
    policy: WorkspacePolicy,
}

fn arguments() -> Result<Arguments, Box<dyn Error>> {
    let mut root = std::env::current_dir()?;
    let mut max_read_bytes = DEFAULT_MAX_READ_BYTES;
    let mut transport = "stdio".to_owned();
    let mut host: IpAddr = "127.0.0.1".parse()?;
    let mut port = 8765;
    let mut policy = WorkspacePolicy::read_only();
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
            "--transport" => {
                transport = args.next().ok_or("--transport requires stdio or http")?
                    .to_string_lossy().into_owned();
                if transport != "stdio" && transport != "http" {
                    return Err("--transport must be stdio or http".into());
                }
            }
            "--host" => {
                host = args.next().ok_or("--host requires an IP address")?
                    .to_string_lossy().parse()?;
            }
            "--port" => {
                port = args.next().ok_or("--port requires a port number")?
                    .to_string_lossy().parse()?;
                if port == 0 {
                    return Err("--port must be between 1 and 65535".into());
                }
            }
            "--allow-write" => policy.write = true,
            "--allow-delete" => policy.delete = true,
            "--allow-exec" => policy.execute = true,
            "--allow-git" => policy.git = true,
            "--allow-remote-git" => { policy.git = true; policy.remote_git = true; },
            "--version" | "-V" => {
                println!("localworkspace {}", env!("CARGO_PKG_VERSION"));
                std::process::exit(0);
            }
            "--help" | "-h" => {
                println!("LocalWorkspace MCP server\n\nUSAGE:\n  localworkspace [--root DIR] [--max-read-bytes N] [--transport stdio|http] [--host IP] [--port N] [permissions]\n\nPERMISSIONS (independent opt-ins):\n  --allow-write       Enable workspace write capability\n  --allow-delete      Enable workspace delete capability\n  --allow-exec        Enable controlled execution capability\n  --allow-git         Enable Git capability\n  --allow-remote-git  Enable Git and remote Git capability\n\nHTTP mode requires LOCALWORKSPACE_TOKEN (at least 32 bytes). Standard output is reserved for MCP stdio protocol messages.");
                std::process::exit(0);
            }
            unknown => return Err(format!("unknown argument: {unknown}").into()),
        }
    }
    Ok(Arguments { root, max_read_bytes, transport, host, port, policy })
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let args = arguments()?;
    let server = LocalWorkspaceServer::with_policy(args.root, args.max_read_bytes, args.policy)?;
    match args.transport.as_str() {
        "stdio" => {
            let service = server.serve(stdio()).await?;
            service.waiting().await?;
        }
        "http" => {
            let token = std::env::var("LOCALWORKSPACE_TOKEN")
                .map_err(|_| "HTTP mode requires LOCALWORKSPACE_TOKEN")?;
            if token.len() < 32 {
                return Err("LOCALWORKSPACE_TOKEN must contain at least 32 bytes".into());
            }
            serve_http(server, args.host, args.port, token).await?;
        }
        _ => unreachable!("transport is validated by arguments()"),
    }
    Ok(())
}
