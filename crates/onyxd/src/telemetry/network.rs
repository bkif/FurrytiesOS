//! Per-interface `/proc/net/dev` throughput, packet rate, error/drop deltas,
//! and `/sys/class/net/<iface>/{speed,operstate}` link status sampler.

use std::collections::HashMap;
use std::fs;
use std::time::Instant;

/// Live network throughput and health metrics for a single network interface.
#[derive(Debug, Clone, PartialEq)]
pub struct NetThroughput {
    pub interface: String,
    pub rx_bytes_s: u64,
    pub tx_bytes_s: u64,
    pub rx_packets_s: u64,
    pub tx_packets_s: u64,
    pub rx_errors_delta: u64,
    pub rx_drops_delta: u64,
    pub tx_errors_delta: u64,
    pub tx_drops_delta: u64,
    pub link_speed_mbps: Option<u32>,
    pub oper_up: bool,
}

#[derive(Debug, Clone, Copy)]
struct NetRawCounters {
    rx_bytes: u64,
    rx_packets: u64,
    rx_errs: u64,
    rx_drop: u64,
    tx_bytes: u64,
    tx_packets: u64,
    tx_errs: u64,
    tx_drop: u64,
    at: Instant,
}

/// Stateful per-interface network throughput sampler.
pub struct NetworkSampler {
    prev: HashMap<String, NetRawCounters>,
}

impl NetworkSampler {
    pub fn new() -> Self {
        Self {
            prev: HashMap::new(),
        }
    }

    pub fn sample(&mut self) -> Vec<NetThroughput> {
        let raw = fs::read_to_string("/proc/net/dev").unwrap_or_default();
        self.parse_net_dev_at(&raw, Instant::now())
    }

    pub fn parse_net_dev(&mut self, content: &str) -> Vec<NetThroughput> {
        self.parse_net_dev_at(content, Instant::now())
    }

    pub fn parse_net_dev_at(&mut self, content: &str, now: Instant) -> Vec<NetThroughput> {
        let mut results = Vec::new();
        for line in content.lines().skip(2) {
            let Some((iface, rest)) = line.split_once(':') else {
                continue;
            };
            let iface = iface.trim();
            if iface.is_empty() || iface == "lo" {
                continue;
            }
            let cols: Vec<u64> = rest
                .split_whitespace()
                .filter_map(|s| s.parse().ok())
                .collect();
            if cols.len() < 12 {
                continue;
            }

            let curr = NetRawCounters {
                rx_bytes: cols[0],
                rx_packets: cols[1],
                rx_errs: cols[2],
                rx_drop: cols[3],
                tx_bytes: cols[8],
                tx_packets: cols[9],
                tx_errs: cols[10],
                tx_drop: cols[11],
                at: now,
            };

            let (rx_bs, tx_bs, rx_ps, tx_ps, rx_err_d, rx_drp_d, tx_err_d, tx_drp_d) =
                if let Some(prev) = self.prev.get(iface) {
                    let dt = now.duration_since(prev.at).as_secs_f64().max(0.001);
                    (
                        (curr.rx_bytes.saturating_sub(prev.rx_bytes) as f64 / dt) as u64,
                        (curr.tx_bytes.saturating_sub(prev.tx_bytes) as f64 / dt) as u64,
                        (curr.rx_packets.saturating_sub(prev.rx_packets) as f64 / dt) as u64,
                        (curr.tx_packets.saturating_sub(prev.tx_packets) as f64 / dt) as u64,
                        curr.rx_errs.saturating_sub(prev.rx_errs),
                        curr.rx_drop.saturating_sub(prev.rx_drop),
                        curr.tx_errs.saturating_sub(prev.tx_errs),
                        curr.tx_drop.saturating_sub(prev.tx_drop),
                    )
                } else {
                    (0, 0, 0, 0, 0, 0, 0, 0)
                };

            self.prev.insert(iface.to_string(), curr);

            results.push(NetThroughput {
                interface: iface.to_string(),
                rx_bytes_s: rx_bs,
                tx_bytes_s: tx_bs,
                rx_packets_s: rx_ps,
                tx_packets_s: tx_ps,
                rx_errors_delta: rx_err_d,
                rx_drops_delta: rx_drp_d,
                tx_errors_delta: tx_err_d,
                tx_drops_delta: tx_drp_d,
                link_speed_mbps: read_link_speed(iface),
                oper_up: read_oper_up(iface),
            });
        }
        results.sort_by(|a, b| a.interface.cmp(&b.interface));
        results
    }
}

impl Default for NetworkSampler {
    fn default() -> Self {
        Self::new()
    }
}

fn read_link_speed(iface: &str) -> Option<u32> {
    let raw = fs::read_to_string(format!("/sys/class/net/{iface}/speed")).ok()?;
    let val = raw.trim().parse::<i32>().ok()?;
    if val > 0 {
        Some(val as u32)
    } else {
        None
    }
}

fn read_oper_up(iface: &str) -> bool {
    fs::read_to_string(format!("/sys/class/net/{iface}/operstate"))
        .map(|s| s.trim().eq_ignore_ascii_case("up"))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn computes_interface_rates_and_drops() {
        let mut sampler = NetworkSampler::new();
        let t0 = Instant::now();
        let s1 = "Inter-|   Receive |  Transmit\n face |bytes packets errs drop fifo frame compressed multicast|bytes packets errs drop fifo colls carrier compressed\n  enp5s0: 10000 100 1 2 0 0 0 0 5000 50 0 1 0 0 0 0\n";
        let s2 = "Inter-|   Receive |  Transmit\n face |bytes packets errs drop fifo frame compressed multicast|bytes packets errs drop fifo colls carrier compressed\n  enp5s0: 30000 200 1 5 0 0 0 0 15000 100 2 1 0 0 0 0\n";
        let _ = sampler.parse_net_dev_at(s1, t0);
        let out = sampler.parse_net_dev_at(s2, t0 + Duration::from_secs(2));
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].rx_bytes_s, 10_000);
        assert_eq!(out[0].tx_bytes_s, 5_000);
        assert_eq!(out[0].rx_drops_delta, 3);
        assert_eq!(out[0].tx_errors_delta, 2);
    }
}
