use std::collections::{BTreeSet, HashSet};

pub const MAX_BATCH_PORTS: usize = 500;

pub fn parse_port_spec(spec: &str) -> Result<Vec<u16>, String> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return Err("Port specification cannot be empty".to_string());
    }

    let mut set = BTreeSet::new();
    for raw_tok in trimmed.split(',') {
        let tok = raw_tok.trim();
        if tok.is_empty() {
            return Err(format!("Invalid empty segment in '{spec}'"));
        }
        if let Some((start_s, end_s)) = tok.split_once('-') {
            let start: u16 = start_s
                .trim()
                .parse()
                .map_err(|_| format!("Invalid start port in '{tok}'"))?;
            let end: u16 = end_s
                .trim()
                .parse()
                .map_err(|_| format!("Invalid end port in '{tok}'"))?;
            if start == 0 || end == 0 {
                return Err("Ports must be between 1 and 65535".to_string());
            }
            if start > end {
                return Err(format!("Range start {start} exceeds end {end}"));
            }
            if (end - start) as usize + 1 + set.len() > MAX_BATCH_PORTS * 4 {
                return Err(format!("Port range '{tok}' is too large"));
            }
            for p in start..=end {
                set.insert(p);
            }
        } else {
            let port: u16 = tok
                .parse()
                .map_err(|_| format!("Invalid port '{tok}'"))?;
            if port == 0 {
                return Err("Ports must be between 1 and 65535".to_string());
            }
            set.insert(port);
        }
    }

    Ok(set.into_iter().collect())
}

pub fn expand_port_pairs(
    listen_spec: &str,
    connect_spec: &str,
    max_count: usize,
) -> Result<Vec<(u16, u16)>, String> {
    let listen_ports = parse_port_spec(listen_spec)?;
    if listen_ports.len() > max_count {
        return Err(format!(
            "Batch size {} exceeds maximum allowed ({max_count})",
            listen_ports.len()
        ));
    }

    let connect_trimmed = connect_spec.trim();
    if connect_trimmed.is_empty() {
        return Ok(listen_ports.into_iter().map(|p| (p, p)).collect());
    }

    let connect_ports = parse_port_spec(connect_trimmed)?;
    if connect_ports.len() == listen_ports.len() {
        return Ok(listen_ports.into_iter().zip(connect_ports).collect());
    }

    // Allow specifying only the starting target port for a contiguous range offset
    // e.g. listen: "5000-5050", connect: "6000" -> 5000->6000, ..., 5050->6050
    if connect_ports.len() == 1 && !connect_trimmed.contains('-') && !connect_trimmed.contains(',') {
        let base_connect = connect_ports[0] as u32;
        let base_listen = listen_ports[0] as u32;
        let mut pairs = Vec::with_capacity(listen_ports.len());
        for lp in listen_ports {
            let offset = (lp as u32) - base_listen;
            let cp = base_connect + offset;
            if cp == 0 || cp > 65535 {
                return Err(format!("Mapped target port {cp} exceeds 65535"));
            }
            pairs.push((lp, cp as u16));
        }
        return Ok(pairs);
    }

    Err(format!(
        "Listen ports ({}) and target ports ({}) count mismatch",
        listen_ports.len(),
        connect_ports.len()
    ))
}

pub fn format_compact_port_spec(ports: &[u16]) -> String {
    if ports.is_empty() {
        return String::new();
    }
    let mut sorted: Vec<u16> = ports.to_vec();
    sorted.sort_unstable();
    sorted.dedup();

    let mut segments = Vec::new();
    let mut start = sorted[0];
    let mut end = sorted[0];

    for &p in &sorted[1..] {
        if p == end + 1 {
            end = p;
        } else {
            segments.push(if start == end {
                start.to_string()
            } else {
                format!("{start}-{end}")
            });
            start = p;
            end = p;
        }
    }
    segments.push(if start == end {
        start.to_string()
    } else {
        format!("{start}-{end}")
    });

    segments.join(",")
}

pub fn subtract_port_sets(existing: &[u16], remove: &HashSet<u16>) -> Vec<u16> {
    existing
        .iter()
        .copied()
        .filter(|p| !remove.contains(p))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_single_range_and_comma_specs() {
        assert_eq!(parse_port_spec("8080").unwrap(), vec![8080]);
        assert_eq!(parse_port_spec("5000-5003").unwrap(), vec![5000, 5001, 5002, 5003]);
        assert_eq!(
            parse_port_spec("3000, 5000-5002, 3000").unwrap(),
            vec![3000, 5000, 5001, 5002]
        );
        assert!(parse_port_spec("0").is_err());
        assert!(parse_port_spec("5010-5000").is_err());
    }

    #[test]
    fn expands_offset_and_enforces_limit() {
        let pairs = expand_port_pairs("5000-5002", "6000", MAX_BATCH_PORTS).unwrap();
        assert_eq!(pairs, vec![(5000, 6000), (5001, 6001), (5002, 6002)]);

        let mirrored = expand_port_pairs("5000-5002", "", MAX_BATCH_PORTS).unwrap();
        assert_eq!(mirrored, vec![(5000, 5000), (5001, 5001), (5002, 5002)]);

        let over = expand_port_pairs("5000-5505", "", MAX_BATCH_PORTS);
        assert!(over.is_err());
    }

    #[test]
    fn formats_compact_ranges_and_subtracts() {
        let ports: Vec<u16> = (5000..=5010).collect();
        let remove: HashSet<u16> = [5005, 5006].into_iter().collect();
        let remaining = subtract_port_sets(&ports, &remove);
        assert_eq!(format_compact_port_spec(&remaining), "5000-5004,5007-5010");
    }
}
