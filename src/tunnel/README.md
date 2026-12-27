# Cloudflare tunnel module

The optional localworkspace::tunnel::CloudflareQuickTunnel module starts the
external cloudflared executable and owns its process lifetime. It is not
coupled to MCP transport setup or to the workspace engine.

```rust,no_run
use localworkspace::tunnel::CloudflareQuickTunnel;
use std::time::Duration;

let tunnel = CloudflareQuickTunnel::start(
    "http://127.0.0.1:8765",
    Duration::from_secs(30),
)?;
println!("Public endpoint: {}", tunnel.public_url());
// The tunnel is stopped automatically when the handle is dropped.
# Ok::<(), Box<dyn std::error::Error>>(())
```

Requirements and limits:

- Install cloudflared separately and make it available on PATH.
- The local HTTP server must already be listening on the supplied origin.
- Quick Tunnels use a temporary trycloudflare.com hostname; it changes on
  restart and is intended for development/testing, not production uptime.
- Keep LocalWorkspace's LOCALWORKSPACE_TOKEN enabled. A tunnel is transport,
  not application authentication. For durable deployments, use a named tunnel
  and Cloudflare Access service authentication.
- The module never accepts or logs account credentials or tunnel tokens.
