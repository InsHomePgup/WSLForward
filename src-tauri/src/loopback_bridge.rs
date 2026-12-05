use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::net::SocketAddr;
use tokio::io::copy_bidirectional_with_sizes;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{watch, Mutex};

const RELAY_BUF_SIZE: usize = 65_536;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ActiveBridgeInfo {
    pub listen_port: u16,
    pub target_port: u16,
    pub bound_ips: Vec<String>,
}

struct BridgeEntry {
    target_port: u16,
    bound_ips: Vec<String>,
    shutdown_tx: watch::Sender<bool>,
}

pub struct LoopbackBridgeManager {
    entries: Mutex<HashMap<u16, BridgeEntry>>,
}

impl Default for LoopbackBridgeManager {
    fn default() -> Self {
        Self::new()
    }
}

impl LoopbackBridgeManager {
    pub fn new() -> Self {
        Self {
            entries: Mutex::new(HashMap::new()),
        }
    }

    pub async fn start_bridge(
        &self,
        listen_port: u16,
        target_port: u16,
        lan_ips: &[String],
    ) -> Result<(), String> {
        // Bind strictly on non-loopback LAN IPv4 addresses (never 0.0.0.0 or 127.0.0.1)
        // so forwarding upstream to 127.0.0.1:<target_port> cannot self-loop.
        let filtered_ips: Vec<String> = lan_ips
            .iter()
            .filter(|ip| !ip.starts_with("127.") && *ip != "0.0.0.0")
            .cloned()
            .collect();

        if filtered_ips.is_empty() {
            return Err("No non-loopback LAN IPv4 address available for loopback bridge".to_string());
        }

        {
            let guard = self.entries.lock().await;
            if let Some(existing) = guard.get(&listen_port) {
                if existing.target_port == target_port && existing.bound_ips == filtered_ips {
                    return Ok(());
                }
            }
        }

        self.stop_bridge(listen_port).await;

        let mut listeners = Vec::with_capacity(filtered_ips.len());
        let mut bound_ips = Vec::with_capacity(filtered_ips.len());
        for ip in &filtered_ips {
            let addr: SocketAddr = format!("{ip}:{listen_port}")
                .parse()
                .map_err(|e| format!("Invalid bind address {ip}:{listen_port}: {e}"))?;
            let listener = TcpListener::bind(addr)
                .await
                .map_err(|e| format!("Failed to bind {addr}: {e}"))?;
            listeners.push(listener);
            bound_ips.push(ip.clone());
        }

        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        for listener in listeners {
            let mut rx = shutdown_rx.clone();
            tokio::spawn(async move {
                loop {
                    tokio::select! {
                        biased;
                        changed = rx.changed() => {
                            if changed.is_err() || *rx.borrow() {
                                break;
                            }
                        }
                        accepted = listener.accept() => {
                            let Ok((mut client, _)) = accepted else {
                                break;
                            };
                            tokio::spawn(async move {
                                let _ = client.set_nodelay(true);
                                let upstream_addr = format!("127.0.0.1:{target_port}");
                                if let Ok(mut upstream) = TcpStream::connect(&upstream_addr).await {
                                    let _ = upstream.set_nodelay(true);
                                    let _ = copy_bidirectional_with_sizes(
                                        &mut client,
                                        &mut upstream,
                                        RELAY_BUF_SIZE,
                                        RELAY_BUF_SIZE,
                                    )
                                    .await;
                                }
                            });
                        }
                    }
                }
            });
        }

        let mut guard = self.entries.lock().await;
        guard.insert(
            listen_port,
            BridgeEntry {
                target_port,
                bound_ips,
                shutdown_tx,
            },
        );
        Ok(())
    }

    pub async fn stop_bridge(&self, listen_port: u16) {
        let entry = {
            let mut guard = self.entries.lock().await;
            guard.remove(&listen_port)
        };
        if let Some(e) = entry {
            let _ = e.shutdown_tx.send(true);
        }
    }

    pub async fn stop_all(&self) {
        let entries: Vec<BridgeEntry> = {
            let mut guard = self.entries.lock().await;
            guard.drain().map(|(_, v)| v).collect()
        };
        for e in entries {
            let _ = e.shutdown_tx.send(true);
        }
    }

    pub async fn active_bridges(&self) -> Vec<ActiveBridgeInfo> {
        let guard = self.entries.lock().await;
        guard
            .iter()
            .map(|(&listen_port, entry)| ActiveBridgeInfo {
                listen_port,
                target_port: entry.target_port,
                bound_ips: entry.bound_ips.clone(),
            })
            .collect()
    }
}
