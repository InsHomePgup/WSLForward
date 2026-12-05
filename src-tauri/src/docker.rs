use serde::{Deserialize, Serialize};
use crate::proc_exec::exec_debug;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct DockerPort {
    pub host_ip: String,
    pub host_port: u16,
    pub container_port: Option<u16>,
    pub proto: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct DockerContainer {
    pub id: String,
    pub name: String,
    pub compose_project: Option<String>,
    pub ports: Vec<DockerPort>,
}

pub fn parse_docker_output(raw: &str) -> Vec<DockerContainer> {
    raw.lines()
        .filter(|l| !l.trim().is_empty())
        .filter_map(|line| {
            let parts: Vec<&str> = line.splitn(4, '\t').collect();
            if parts.len() < 2 {
                return None;
            }
            let id = parts[0].trim().to_string();
            let name = parts[1].trim().to_string();
            let compose_project = parts
                .get(2)
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string());
            let ports_str = parts.get(3).copied().unwrap_or("");

            let ports = ports_str
                .split(',')
                .filter_map(|p| {
                    let p = p.trim();
                    if p.is_empty() {
                        return None;
                    }
                    let (host_part, rest) = p.split_once("->")?;
                    let (container_part, proto) = rest
                        .split_once('/')
                        .map(|(c, pr)| (c, pr.to_string()))
                        .unwrap_or((rest, "tcp".to_string()));

                    let (host_ip, host_port_str) = host_part
                        .rfind(':')
                        .map(|pos| (&host_part[..pos], &host_part[pos + 1..]))
                        .unwrap_or(("", host_part));

                    let host_port = host_port_str.parse::<u16>().ok()?;
                    Some(DockerPort {
                        host_ip: host_ip.to_string(),
                        host_port,
                        container_port: container_part.parse().ok(),
                        proto,
                    })
                })
                .collect();

            Some(DockerContainer {
                id,
                name,
                compose_project,
                ports,
            })
        })
        .collect()
}

pub fn gather_docker_containers() -> (Vec<DockerContainer>, Vec<String>) {
    let fmt = "{{.ID}}\t{{.Names}}\t{{.Label \"com.docker.compose.project\"}}\t{{.Ports}}";
    let fallbacks: &[&[&str]] = &[
        &["docker", "ps", "--format", fmt],
        &["wsl", "docker", "ps", "--format", fmt],
        &["wsl", "-u", "root", "docker", "ps", "--format", fmt],
    ];
    let mut log = Vec::new();
    for cmd in fallbacks {
        let label = cmd.join(" ");
        let (out, detail) = exec_debug(cmd);
        match out {
            Some(out) => {
                let containers = parse_docker_output(&out);
                log.push(format!(
                    "[docker] `{label}` -> {detail}, {} containers found",
                    containers.len()
                ));
                if !containers.is_empty() {
                    return (containers, log);
                }
            }
            None => {
                log.push(format!("[docker] `{label}` -> failed: {detail}"));
            }
        }
    }
    (Vec::new(), log)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_compose_project_and_ports() {
        let raw = "\
abc123def456\tweb-frontend\tshop-app\t0.0.0.0:5173->5173/tcp, :::5173->5173/tcp
9876543210ab\tstandalone-redis\t\t127.0.0.1:6379->6379/tcp
";
        let containers = parse_docker_output(raw);
        assert_eq!(containers.len(), 2);
        assert_eq!(containers[0].compose_project.as_deref(), Some("shop-app"));
        assert_eq!(containers[0].ports.len(), 2);
        assert_eq!(containers[0].ports[0].host_port, 5173);
        assert_eq!(containers[1].compose_project, None);
        assert_eq!(containers[1].ports[0].host_ip, "127.0.0.1");
    }
}
