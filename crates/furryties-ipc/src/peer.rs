//! Unix domain socket peer credential inspection (`SO_PEERCRED`) and
//! role-based access control policy for `furrytiesd` and `furryties-compositor`.

use crate::app_types::PeerCredentials;
use crate::protocol::Request;
use chrono::{DateTime, Utc};
use std::collections::HashSet;
use tokio::net::UnixStream;

/// Effective privilege level resolved from `SO_PEERCRED` UID/GID.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum PrivilegeLevel {
    Untrusted = 0,
    ReadOnly = 1,
    SessionUser = 2,
    SuperUser = 3,
}

/// Verified identity of a connected Unix domain socket peer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerIdentity {
    pub client_id: u64,
    pub creds: PeerCredentials,
    pub privilege: PrivilegeLevel,
    pub connected_at: DateTime<Utc>,
}

impl PeerIdentity {
    /// Extracts kernel-verified `SO_PEERCRED` credentials from a connected [`UnixStream`].
    pub fn from_unix_stream(
        client_id: u64,
        stream: &UnixStream,
        policy: &AccessPolicy,
    ) -> std::io::Result<Self> {
        let ucred = stream.peer_cred()?;
        let creds = PeerCredentials {
            uid: ucred.uid(),
            gid: ucred.gid(),
            pid: ucred.pid(),
        };
        let privilege = policy.classify(creds);
        Ok(Self {
            client_id,
            creds,
            privilege,
            connected_at: Utc::now(),
        })
    }

    /// Creates a synthetic peer identity for unit tests or in-process transports.
    pub fn synthetic(client_id: u64, uid: u32, gid: u32, pid: Option<i32>, policy: &AccessPolicy) -> Self {
        let creds = PeerCredentials { uid, gid, pid };
        Self {
            client_id,
            creds,
            privilege: policy.classify(creds),
            connected_at: Utc::now(),
        }
    }
}

/// Access-control policy deciding which local UIDs/GIDs may execute mutating
/// or privileged IPC requests.
#[derive(Debug, Clone)]
pub struct AccessPolicy {
    pub owner_uid: u32,
    pub allowed_uids: HashSet<u32>,
    pub allowed_gids: HashSet<u32>,
    pub allow_same_user_elevated: bool,
    pub allow_readonly_others: bool,
    pub allow_local_session_users: bool,
}

impl AccessPolicy {
    /// Creates a default policy trusting `root` (UID 0) and the process's current UID.
    pub fn current_user() -> Self {
        let uid = current_effective_uid();
        let mut allowed_uids = HashSet::new();
        allowed_uids.insert(0);
        allowed_uids.insert(uid);
        Self {
            owner_uid: uid,
            allowed_uids,
            allowed_gids: HashSet::new(),
            allow_same_user_elevated: true,
            allow_readonly_others: true,
            allow_local_session_users: false,
        }
    }

    /// Creates a system-daemon policy for `furrytiesd` (running as root under systemd)
    /// permitting local interactive desktop session users (`uid >= 1000`) to issue desktop
    /// IPC requests (theme, wallpaper, audio, brightness, profiles) without permission errors.
    pub fn system_daemon() -> Self {
        let mut policy = Self::current_user();
        policy.allow_local_session_users = true;
        policy
    }

    /// Creates a strict policy permitting only `root` and explicitly listed UIDs.
    pub fn strict(owner_uid: u32) -> Self {
        let mut allowed_uids = HashSet::new();
        allowed_uids.insert(0);
        allowed_uids.insert(owner_uid);
        Self {
            owner_uid,
            allowed_uids,
            allowed_gids: HashSet::new(),
            allow_same_user_elevated: true,
            allow_readonly_others: false,
            allow_local_session_users: false,
        }
    }

    pub fn allow_uid(&mut self, uid: u32) {
        self.allowed_uids.insert(uid);
    }

    pub fn allow_gid(&mut self, gid: u32) {
        self.allowed_gids.insert(gid);
    }

    /// Classifies peer credentials into a [`PrivilegeLevel`].
    pub fn classify(&self, creds: PeerCredentials) -> PrivilegeLevel {
        if creds.uid == 0 {
            return PrivilegeLevel::SuperUser;
        }
        if creds.uid == self.owner_uid
            || self.allowed_uids.contains(&creds.uid)
            || self.allowed_gids.contains(&creds.gid)
            || (self.allow_local_session_users && creds.uid >= 1000)
        {
            return PrivilegeLevel::SessionUser;
        }
        if self.allow_readonly_others {
            PrivilegeLevel::ReadOnly
        } else {
            PrivilegeLevel::Untrusted
        }
    }

    /// Authorizes whether `peer` is permitted to execute `req`.
    pub fn authorize(&self, peer: &PeerIdentity, req: &Request) -> std::result::Result<(), String> {
        match peer.privilege {
            PrivilegeLevel::SuperUser => Ok(()),
            PrivilegeLevel::SessionUser => {
                if req.requires_elevated_peer() && !self.allow_same_user_elevated {
                    Err(format!(
                        "uid {} lacks elevated permission for '{}'",
                        peer.creds.uid,
                        req.method_name()
                    ))
                } else {
                    Ok(())
                }
            }
            PrivilegeLevel::ReadOnly => {
                if req.is_mutating() {
                    Err(format!(
                        "read-only uid {} cannot execute mutating method '{}'",
                        peer.creds.uid,
                        req.method_name()
                    ))
                } else {
                    Ok(())
                }
            }
            PrivilegeLevel::Untrusted => Err(format!(
                "untrusted uid {} denied method '{}'",
                peer.creds.uid,
                req.method_name()
            )),
        }
    }
}

impl Default for AccessPolicy {
    fn default() -> Self {
        Self::current_user()
    }
}

/// Structured audit entry produced for privileged or denied IPC operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditRecord {
    pub timestamp: DateTime<Utc>,
    pub client_id: u64,
    pub uid: u32,
    pub pid: Option<i32>,
    pub method: &'static str,
    pub allowed: bool,
    pub reason: Option<String>,
}

impl AuditRecord {
    pub fn new(peer: &PeerIdentity, req: &Request, allowed: bool, reason: Option<String>) -> Self {
        Self {
            timestamp: Utc::now(),
            client_id: peer.client_id,
            uid: peer.creds.uid,
            pid: peer.creds.pid,
            method: req.method_name(),
            allowed,
            reason,
        }
    }
}

/// Reads the current process effective UID from `/proc/self/status` without requiring unsafe libc calls.
fn current_effective_uid() -> u32 {
    if let Ok(status) = std::fs::read_to_string("/proc/self/status") {
        for line in status.lines() {
            if let Some(rest) = line.strip_prefix("Uid:") {
                let mut parts = rest.split_whitespace();
                let _real = parts.next();
                if let Some(euid) = parts.next() {
                    if let Ok(parsed) = euid.parse::<u32>() {
                        return parsed;
                    }
                }
            }
        }
    }
    1000
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::PerformanceProfile;

    #[test]
    fn access_policy_enforces_privilege_tiers() {
        let mut policy = AccessPolicy::strict(1000);
        policy.allow_readonly_others = true;

        let root = PeerIdentity::synthetic(1, 0, 0, Some(1), &policy);
        let owner = PeerIdentity::synthetic(2, 1000, 1000, Some(200), &policy);
        let guest = PeerIdentity::synthetic(3, 2000, 2000, Some(300), &policy);

        assert_eq!(root.privilege, PrivilegeLevel::SuperUser);
        assert_eq!(owner.privilege, PrivilegeLevel::SessionUser);
        assert_eq!(guest.privilege, PrivilegeLevel::ReadOnly);

        let set_prof = Request::SetProfile(PerformanceProfile::Gaming);
        assert!(policy.authorize(&root, &set_prof).is_ok());
        assert!(policy.authorize(&owner, &set_prof).is_ok());
        assert!(policy.authorize(&guest, &set_prof).is_err());
        assert!(policy.authorize(&guest, &Request::GetStatus).is_ok());
    }
}
