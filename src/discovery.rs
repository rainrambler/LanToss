//! UDP multicast beacon used to find other LanToss instances on the LAN.

use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use socket2::{Domain, Protocol, Socket, Type};
use tokio::net::UdpSocket;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::model::{DiscoveryPacket, DISCOVERY_GROUP, DISCOVERY_PORT};
use crate::state::AppState;

pub fn spawn(state: Arc<AppState>, shutdown: CancellationToken) -> Option<JoinHandle<()>> {
    let socket = match create_socket(state.local_ip) {
        Ok(socket) => socket,
        Err(err) => {
            tracing::warn!("局域网发现不可用: {err}（仍可通过 IP 手动添加设备）");
            return None;
        }
    };
    Some(tokio::spawn(run(state, socket, shutdown)))
}

fn create_socket(local_ip: IpAddr) -> Result<UdpSocket> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))
        .context("创建 UDP 发现套接字失败")?;
    socket.set_reuse_address(true)?;
    socket
        .bind(&SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, DISCOVERY_PORT)).into())
        .context("绑定 UDP 发现端口失败")?;
    let group = Ipv4Addr::from(DISCOVERY_GROUP);
    let interface = match local_ip {
        IpAddr::V4(ip) if !ip.is_loopback() && !ip.is_unspecified() => ip,
        _ => Ipv4Addr::UNSPECIFIED,
    };
    if !interface.is_unspecified() {
        // Windows otherwise may pick an unrelated virtual adapter for
        // multicast egress. Pinning the primary LAN address fixes discovery on
        // machines with Hyper-V, VPN or WSL adapters.
        let _ = socket.set_multicast_if_v4(&interface);
    }
    socket
        .join_multicast_v4(&group, &interface)
        .context("加入组播组失败")?;
    socket.set_multicast_loop_v4(true)?;
    socket.set_multicast_ttl_v4(1)?;
    socket.set_nonblocking(true)?;
    let std_socket: std::net::UdpSocket = socket.into();
    UdpSocket::from_std(std_socket).context("注册 UDP 套接字失败")
}

async fn run(state: Arc<AppState>, socket: UdpSocket, shutdown: CancellationToken) {
    let group = SocketAddrV4::new(Ipv4Addr::from(DISCOVERY_GROUP), DISCOVERY_PORT);
    let mut interval = tokio::time::interval(Duration::from_secs(2));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut buf = vec![0u8; 8192];
    tracing::info!("局域网发现已启动（{group}）");

    loop {
        tokio::select! {
            _ = shutdown.cancelled() => break,
            _ = interval.tick() => {
                let packet = DiscoveryPacket::new(state.local_info());
                match serde_json::to_vec(&packet) {
                    Ok(data) if data.len() <= 4096 => {
                        match socket.send_to(&data, group).await {
                            Ok(sent) => tracing::trace!("发现广播已发送 {sent} 字节"),
                            Err(err) => tracing::debug!("发送发现广播失败: {err}"),
                        }
                    }
                    Ok(_) => tracing::warn!("发现广播数据过大，已跳过"),
                    Err(err) => tracing::warn!("序列化发现广播失败: {err}"),
                }
            }
            received = socket.recv_from(&mut buf) => {
                match received {
                    Ok((len, from)) => {
                        if let Ok(packet) = serde_json::from_slice::<DiscoveryPacket>(&buf[..len]) {
                            if packet.magic == crate::model::PROTOCOL {
                                state.note_discovered(packet.device, from.ip());
                            }
                        }
                    }
                    Err(err) => {
                        tracing::debug!("接收发现广播失败: {err}");
                        tokio::time::sleep(Duration::from_millis(200)).await;
                    }
                }
            }
        }
    }
    tracing::debug!("局域网发现已停止");
}
