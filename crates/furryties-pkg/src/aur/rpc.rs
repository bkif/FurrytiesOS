//! AUR RPC v5 JSON client, query builder, popularity ranking, and pure-Tokio HTTP/1.1 reader.

use anyhow::{Context, Result};
use furryties_ipc::app_types::{PackageRecord, PackageSource};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

/// AUR RPC v5 top-level response envelope.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AurRpcResponse {
    pub version: u32,
    #[serde(rename = "type")]
    pub response_type: String,
    pub resultcount: usize,
    pub results: Vec<AurPackageInfo>,
    #[serde(default)]
    pub error: Option<String>,
}

/// Single package metadata entry returned by AUR RPC v5.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AurPackageInfo {
    #[serde(rename = "ID")]
    pub id: u64,
    #[serde(rename = "Name")]
    pub name: String,
    #[serde(rename = "PackageBase")]
    pub package_base: String,
    #[serde(rename = "Version")]
    pub version: String,
    #[serde(rename = "Description", default)]
    pub description: Option<String>,
    #[serde(rename = "URL", default)]
    pub url: Option<String>,
    #[serde(rename = "NumVotes", default)]
    pub num_votes: u64,
    #[serde(rename = "Popularity", default)]
    pub popularity: f64,
    #[serde(rename = "OutOfDate", default)]
    pub out_of_date: Option<i64>,
    #[serde(rename = "Maintainer", default)]
    pub maintainer: Option<String>,
    #[serde(rename = "Depends", default)]
    pub depends: Vec<String>,
    #[serde(rename = "MakeDepends", default)]
    pub make_depends: Vec<String>,
}

impl AurPackageInfo {
    pub fn is_out_of_date(&self) -> bool {
        self.out_of_date.is_some()
    }

    pub fn is_orphan(&self) -> bool {
        self.maintainer.is_none()
    }

    pub fn to_ipc_record(&self, installed: bool) -> PackageRecord {
        PackageRecord {
            name: self.name.clone(),
            version: self.version.clone(),
            available_version: None,
            description: self.description.clone().unwrap_or_default(),
            source: PackageSource::Aur,
            installed,
            installed_size_bytes: 0,
            depends: self.depends.clone(),
            groups: vec!["aur".into()],
        }
    }
}

/// Builds a URL-encoded AUR RPC v5 search path (`/rpc/v5/search/<query>`).
pub fn build_aur_search_path(query: &str, by_name_only: bool) -> String {
    let encoded = percent_encode(query.trim());
    if by_name_only {
        format!("/rpc/v5/search/{encoded}?by=name")
    } else {
        format!("/rpc/v5/search/{encoded}")
    }
}

/// Builds an AUR RPC v5 batch info path (`/rpc/v5/info?arg[]=foo&arg[]=bar`).
pub fn build_aur_info_path(packages: &[&str]) -> String {
    let params: Vec<String> = packages
        .iter()
        .map(|p| format!("arg[]={}", percent_encode(p)))
        .collect();
    format!("/rpc/v5/info?{}", params.join("&"))
}

/// Parses an AUR RPC v5 JSON payload and ranks results by popularity & votes (penalizing out-of-date/orphan).
pub fn parse_and_rank_aur_json(json_str: &str) -> Result<Vec<AurPackageInfo>> {
    let resp: AurRpcResponse =
        serde_json::from_str(json_str).context("failed to parse AUR RPC v5 JSON")?;
    if let Some(err) = resp.error {
        anyhow::bail!("AUR RPC error: {err}");
    }
    let mut results = resp.results;
    results.sort_by(|a, b| {
        let score = |p: &AurPackageInfo| -> f64 {
            let mut s = p.popularity * 100.0 + (p.num_votes as f64).ln_1p() * 5.0;
            if p.is_out_of_date() {
                s -= 40.0;
            }
            if p.is_orphan() {
                s -= 25.0;
            }
            s
        };
        score(b).total_cmp(&score(a)).then_with(|| a.name.cmp(&b.name))
    });
    Ok(results)
}

/// Fetches an AUR RPC v5 JSON endpoint over plain HTTP/1.1 (used against local AUR mirrors/proxies or test servers).
pub async fn fetch_aur_http(host: &str, port: u16, path: &str) -> Result<Vec<AurPackageInfo>> {
    let mut stream = TcpStream::connect((host, port))
        .await
        .with_context(|| format!("failed to connect to AUR endpoint {host}:{port}"))?;
    let req = format!(
        "GET {path} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: furryties-pkg/0.1\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(req.as_bytes()).await?;
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).await?;
    let text = String::from_utf8_lossy(&raw);
    let (_, body) = text
        .split_once("\r\n\r\n")
        .ok_or_else(|| anyhow::anyhow!("malformed HTTP response from AUR endpoint"))?;
    parse_and_rank_aur_json(body)
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}
