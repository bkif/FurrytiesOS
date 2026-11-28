//! Unix permission bit formatter (`rwxr-xr-x`), octal & symbolic (`u+x`, `go-w`)
//! chmod expression parser, and safe permission applier.

use anyhow::{bail, Result};
use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

/// Formats a Unix mode bitmask into a 9-character `rwxr-xr-x` string (supporting SUID/SGID/sticky).
pub fn format_unix_mode(mode: u32) -> String {
    let mut s = String::with_capacity(9);
    s.push(if mode & 0o400 != 0 { 'r' } else { '-' });
    s.push(if mode & 0o200 != 0 { 'w' } else { '-' });
    s.push(match (mode & 0o100 != 0, mode & 0o4000 != 0) {
        (true, true) => 's',
        (false, true) => 'S',
        (true, false) => 'x',
        (false, false) => '-',
    });

    s.push(if mode & 0o040 != 0 { 'r' } else { '-' });
    s.push(if mode & 0o020 != 0 { 'w' } else { '-' });
    s.push(match (mode & 0o010 != 0, mode & 0o2000 != 0) {
        (true, true) => 's',
        (false, true) => 'S',
        (true, false) => 'x',
        (false, false) => '-',
    });

    s.push(if mode & 0o004 != 0 { 'r' } else { '-' });
    s.push(if mode & 0o002 != 0 { 'w' } else { '-' });
    s.push(match (mode & 0o001 != 0, mode & 0o1000 != 0) {
        (true, true) => 't',
        (false, true) => 'T',
        (true, false) => 'x',
        (false, false) => '-',
    });
    s
}

/// Evaluates an octal (`755`, `0644`) or comma-separated symbolic (`u+x,go-w`, `a=r`)
/// chmod expression against `current_mode` and returns the resulting permission bits (`0..=0o7777`).
pub fn apply_chmod_spec(current_mode: u32, spec: &str) -> Result<u32> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        bail!("empty chmod specification");
    }

    if trimmed.chars().all(|c| ('0'..='7').contains(&c)) && trimmed.len() <= 4 {
        let octal = u32::from_str_radix(trimmed, 8)?;
        return Ok(octal & 0o7777);
    }

    let mut mode = current_mode & 0o7777;
    for clause in trimmed.split(',') {
        let clause = clause.trim();
        let op_pos = clause
            .find(['+', '-', '='])
            .ok_or_else(|| anyhow::anyhow!("invalid chmod clause '{clause}'"))?;
        let who = &clause[..op_pos];
        let op = clause.as_bytes()[op_pos] as char;
        let perms = &clause[op_pos + 1..];

        let (mut u, mut g, mut o) = (false, false, false);
        if who.is_empty() {
            u = true;
            g = true;
            o = true;
        } else {
            for c in who.chars() {
                match c {
                    'u' => u = true,
                    'g' => g = true,
                    'o' => o = true,
                    'a' => {
                        u = true;
                        g = true;
                        o = true;
                    }
                    _ => bail!("invalid chmod target '{c}' in '{clause}'"),
                }
            }
        }

        let mut rwx_bits = 0u32;
        for p in perms.chars() {
            match p {
                'r' => rwx_bits |= 0o4,
                'w' => rwx_bits |= 0o2,
                'x' => rwx_bits |= 0o1,
                _ => bail!("unsupported chmod permission '{p}' in '{clause}'"),
            }
        }

        let mut target_mask = 0u32;
        let mut applied_bits = 0u32;
        if u {
            target_mask |= 0o700;
            applied_bits |= rwx_bits << 6;
        }
        if g {
            target_mask |= 0o070;
            applied_bits |= rwx_bits << 3;
        }
        if o {
            target_mask |= 0o007;
            applied_bits |= rwx_bits;
        }

        match op {
            '+' => mode |= applied_bits,
            '-' => mode &= !applied_bits,
            '=' => mode = (mode & !target_mask) | applied_bits,
            _ => unreachable!(),
        }
    }

    Ok(mode)
}

/// Applies an octal or symbolic chmod expression directly to `path` on disk.
pub fn chmod_path(path: &Path, spec: &str) -> Result<u32> {
    let meta = fs::metadata(path)?;
    let new_mode = apply_chmod_spec(meta.permissions().mode(), spec)?;
    fs::set_permissions(path, Permissions::from_mode(new_mode))?;
    Ok(new_mode)
}

pub fn is_executable(mode: u32) -> bool {
    (mode & 0o111) != 0
}
