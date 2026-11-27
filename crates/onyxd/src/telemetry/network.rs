//! Per-interface `/proc/net/dev` delta throughput sampler.

use std::collections::HashMap;
use std::fs;
use std::time::Instant;

/// Computed Rx/Tx bytes per second for a network interface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetThroughput {
    pub interface: String,
    pub rx_bytes_s: u64,
    pub tx_bytes_s: u64,
}

/// Stateful network throughput sampler.
pub struct NetworkSampler {
    prev: HashMap<String, (u64, u64)>,
    prev_instant: Option<Instant>,
}

impl NetworkSampler {
    pub fn new() -> Self {
        Self {
            prev: HashMap::new(),
            prev_instant: None,
        }
    }

    pub fn sample(&mut self) -> Vec<NetThroughput> {
        let raw = fs::read_to_string("/proc/net/dev").unwrap_or_default();
        self.parse_net_dev(&raw)
    }

    pub fn parse_net_dev(&mut self, content: &str) -> Vec<NetThroughput> {
        let now = Instant::now();
        let dt = self
            .prev_instant
            .map(|t| now.duration_since(t).as_secs_f64().max(0.001))
            .unwrap_or(1.0);
        let mut out = Vec::new();
        let mut current = HashMap::new();

        for line in content.lines().skip(2) {
            let Some((iface, rest)) = line.split_once(':') else {
                continue;
            };
            let iface = iface.trim();
            if iface == "lo" {
                continue;
            }
            let cols: Vec<u64> = rest
                .split_whitespace()
                .filter_map(|s| s.parse().ok())
                .collect();
            if cols.len() < 9 {
                continue;
            }
            let rx = cols[0];
            let tx = cols[8];
            let (rx_s, tx_s) = if let Some(&(prx, ptx)) = self.prev.get(iface) {
                (
                    (rx.saturating_sub(prx) as f64 / dt) as u64,
                    (tx.saturating_sub(ptx) as f64 / dt) as u64,
                )
            } else {
                (0, 0)
            };
            out.push(NetThroughput {
                interface: iface.to_string(),
                rx_bytes_s: rx_s,
                tx_bytes_s: tx_s,
            });
            current.insert(iface.to_string(), (rx, tx));
        }

        self.prev = current;
        self.prev_instant = Some(now);
        out
    }
}

impl Default for NetworkSampler {
    fn default() -> Self {
        Self::new()
    }
}
