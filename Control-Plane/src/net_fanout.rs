//! Multi-socket UDP fan-out pool for deterministic shard routing and
//! zero-allocation hot-path snapshot egress.

use std::io;
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use tokio::net::UdpSocket;

#[derive(Debug, Default)]
struct ShardMetrics {
    packets_sent: AtomicU64,
    bytes_sent: AtomicU64,
    send_errors: AtomicU64,
    would_block: AtomicU64,
}

impl ShardMetrics {
    #[inline]
    fn record_sent(&self, bytes: usize) {
        self.packets_sent.fetch_add(1, Ordering::Relaxed);
        self.bytes_sent.fetch_add(bytes as u64, Ordering::Relaxed);
    }

    #[inline]
    fn record_would_block(&self) {
        self.would_block.fetch_add(1, Ordering::Relaxed);
    }

    #[inline]
    fn record_error(&self) {
        self.send_errors.fetch_add(1, Ordering::Relaxed);
    }

    fn snapshot(&self, shard_index: usize) -> ShardMetricsSnapshot {
        ShardMetricsSnapshot {
            shard_index,
            packets_sent: self.packets_sent.load(Ordering::Relaxed),
            bytes_sent: self.bytes_sent.load(Ordering::Relaxed),
            send_errors: self.send_errors.load(Ordering::Relaxed),
            would_block: self.would_block.load(Ordering::Relaxed),
        }
    }

    fn reset(&self) {
        self.packets_sent.store(0, Ordering::Relaxed);
        self.bytes_sent.store(0, Ordering::Relaxed);
        self.send_errors.store(0, Ordering::Relaxed);
        self.would_block.store(0, Ordering::Relaxed);
    }
}

/// Per-shard telemetry snapshot.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ShardMetricsSnapshot {
    pub shard_index: usize,
    pub packets_sent: u64,
    pub bytes_sent: u64,
    pub send_errors: u64,
    pub would_block: u64,
}

/// Aggregated fan-out pool telemetry snapshot.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FanoutMetricsSnapshot {
    pub shard_count: usize,
    pub total_packets_sent: u64,
    pub total_bytes_sent: u64,
    pub total_send_errors: u64,
    pub total_would_block: u64,
    pub per_shard: Vec<ShardMetricsSnapshot>,
}

/// Summary of a zero-allocation `try_send_batch` pass.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BatchDispatchResult {
    pub attempted: usize,
    pub sent: usize,
    pub bytes_sent: usize,
    pub would_block: usize,
    pub errors: usize,
}

struct ShardSocket {
    tokio_sock: Arc<UdpSocket>,
    std_sock: Option<std::net::UdpSocket>,
}

/// Pool of UDP sockets with deterministic shard routing and lock-free atomic metrics.
pub struct UdpFanoutPool {
    shards: Vec<ShardSocket>,
    metrics: Vec<ShardMetrics>,
}

impl UdpFanoutPool {
    /// Binds `shard_count` UDP sockets to `bind_addr`.
    ///
    /// When `bind_addr.port() == 0`, each shard receives a distinct ephemeral OS port.
    /// Binding multiple shards (`shard_count > 1`) to a nonzero port is rejected with
    /// [`io::ErrorKind::InvalidInput`] because `std::net::UdpSocket::bind` does not
    /// configure `SO_REUSEPORT`; use port `0` or [`Self::from_tokio_sockets`] with
    /// pre-configured sockets instead.
    pub async fn bind(bind_addr: SocketAddr, shard_count: usize) -> io::Result<Self> {
        if shard_count == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "shard_count must be at least 1",
            ));
        }
        if bind_addr.port() != 0 && shard_count > 1 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "binding multiple shards to a nonzero port is not supported; use port 0 or from_tokio_sockets",
            ));
        }

        let mut shards = Vec::with_capacity(shard_count);
        let mut metrics = Vec::with_capacity(shard_count);
        for _ in 0..shard_count {
            let std_sock = std::net::UdpSocket::bind(bind_addr)?;
            std_sock.set_nonblocking(true)?;
            let std_clone = std_sock.try_clone()?;
            let tokio_sock = Arc::new(UdpSocket::from_std(std_sock)?);
            shards.push(ShardSocket {
                tokio_sock,
                std_sock: Some(std_clone),
            });
            metrics.push(ShardMetrics::default());
        }
        Ok(Self { shards, metrics })
    }

    /// Binds `shard_count` loopback sockets on `127.0.0.1:0`.
    pub async fn bind_ephemeral(shard_count: usize) -> io::Result<Self> {
        let addr: SocketAddr = ([127, 0, 0, 1], 0).into();
        Self::bind(addr, shard_count).await
    }

    /// Wraps an existing non-empty list of Tokio `UdpSocket`s.
    pub fn from_tokio_sockets(sockets: Vec<Arc<UdpSocket>>) -> io::Result<Self> {
        if sockets.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "sockets must not be empty",
            ));
        }

        let mut shards = Vec::with_capacity(sockets.len());
        let mut metrics = Vec::with_capacity(sockets.len());
        for tokio_sock in sockets {
            shards.push(ShardSocket {
                tokio_sock,
                std_sock: None,
            });
            metrics.push(ShardMetrics::default());
        }

        Ok(Self { shards, metrics })
    }

    #[inline]
    pub fn shard_count(&self) -> usize {
        self.shards.len()
    }

    pub fn local_addrs(&self) -> io::Result<Vec<SocketAddr>> {
        self.shards
            .iter()
            .map(|s| s.tokio_sock.local_addr())
            .collect()
    }

    #[inline]
    pub fn shard(&self, index: usize) -> Option<&Arc<UdpSocket>> {
        self.shards.get(index).map(|s| &s.tokio_sock)
    }

    /// Deterministically maps a `player_id` to a shard index in `0..shard_count()`.
    #[inline]
    pub fn route_player(&self, player_id: u32) -> usize {
        (mix_u32(player_id) as usize) % self.shards.len()
    }

    /// Deterministically maps a `SocketAddr` to a shard index in `0..shard_count()`.
    #[inline]
    pub fn route_addr(&self, addr: SocketAddr) -> usize {
        (hash_socket_addr(addr) as usize) % self.shards.len()
    }

    /// Zero-allocation non-blocking send routed deterministically by `player_id`.
    #[inline]
    pub fn try_send_to_player(
        &self,
        player_id: u32,
        payload: &[u8],
        target: SocketAddr,
    ) -> io::Result<usize> {
        let shard_idx = self.route_player(player_id);
        self.try_send_on_shard(shard_idx, payload, target)
    }

    /// Zero-allocation non-blocking send routed deterministically by `target` address.
    #[inline]
    pub fn try_send_to_addr(&self, payload: &[u8], target: SocketAddr) -> io::Result<usize> {
        let shard_idx = self.route_addr(target);
        self.try_send_on_shard(shard_idx, payload, target)
    }

    /// Async send routed deterministically by `player_id`.
    pub async fn send_to_player(
        &self,
        player_id: u32,
        payload: &[u8],
        target: SocketAddr,
    ) -> io::Result<usize> {
        let shard_idx = self.route_player(player_id);
        self.send_on_shard(shard_idx, payload, target).await
    }

    /// Async send routed deterministically by `target` address.
    pub async fn send_to_addr(&self, payload: &[u8], target: SocketAddr) -> io::Result<usize> {
        let shard_idx = self.route_addr(target);
        self.send_on_shard(shard_idx, payload, target).await
    }

    /// Zero-allocation batch dispatch over `(player_id, target, payload)` items.
    pub fn try_send_batch<'a, I>(&self, packets: I) -> BatchDispatchResult
    where
        I: IntoIterator<Item = (u32, SocketAddr, &'a [u8])>,
    {
        let mut result = BatchDispatchResult::default();
        for (player_id, target, payload) in packets {
            result.attempted += 1;
            match self.try_send_to_player(player_id, payload, target) {
                Ok(n) => {
                    result.sent += 1;
                    result.bytes_sent += n;
                }
                Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                    result.would_block += 1;
                }
                Err(_) => {
                    result.errors += 1;
                }
            }
        }
        result
    }

    /// Returns a point-in-time telemetry snapshot across all shards.
    pub fn metrics_snapshot(&self) -> FanoutMetricsSnapshot {
        let mut per_shard = Vec::with_capacity(self.metrics.len());
        let mut total_packets_sent = 0_u64;
        let mut total_bytes_sent = 0_u64;
        let mut total_send_errors = 0_u64;
        let mut total_would_block = 0_u64;

        for (idx, m) in self.metrics.iter().enumerate() {
            let snap = m.snapshot(idx);
            total_packets_sent += snap.packets_sent;
            total_bytes_sent += snap.bytes_sent;
            total_send_errors += snap.send_errors;
            total_would_block += snap.would_block;
            per_shard.push(snap);
        }

        FanoutMetricsSnapshot {
            shard_count: self.shards.len(),
            total_packets_sent,
            total_bytes_sent,
            total_send_errors,
            total_would_block,
            per_shard,
        }
    }

    /// Resets all atomic shard counters to zero.
    pub fn reset_metrics(&self) {
        for m in &self.metrics {
            m.reset();
        }
    }

    #[inline]
    fn try_send_on_shard(
        &self,
        shard_idx: usize,
        payload: &[u8],
        target: SocketAddr,
    ) -> io::Result<usize> {
        let shard = &self.shards[shard_idx];
        let res = match &shard.std_sock {
            Some(std_sock) => std_sock.send_to(payload, target),
            None => shard.tokio_sock.try_send_to(payload, target),
        };
        match &res {
            Ok(bytes) => self.metrics[shard_idx].record_sent(*bytes),
            Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                self.metrics[shard_idx].record_would_block();
            }
            Err(_) => self.metrics[shard_idx].record_error(),
        }
        res
    }

    async fn send_on_shard(
        &self,
        shard_idx: usize,
        payload: &[u8],
        target: SocketAddr,
    ) -> io::Result<usize> {
        let res = self.shards[shard_idx]
            .tokio_sock
            .send_to(payload, target)
            .await;
        match &res {
            Ok(bytes) => self.metrics[shard_idx].record_sent(*bytes),
            Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                self.metrics[shard_idx].record_would_block();
            }
            Err(_) => self.metrics[shard_idx].record_error(),
        }
        res
    }
}

#[inline]
fn mix_u32(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x85eb_ca6b);
    x ^= x >> 13;
    x = x.wrapping_mul(0xc2b2_ae35);
    x ^= x >> 16;
    x
}

#[inline]
fn mix_u64(mut x: u64) -> u64 {
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

#[inline]
fn fnv1a_64_step(mut hash: u64, bytes: &[u8]) -> u64 {
    const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash
}

#[inline]
fn hash_socket_addr(addr: SocketAddr) -> u64 {
    const FNV_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
    let hash = match addr.ip() {
        IpAddr::V4(v4) => fnv1a_64_step(FNV_OFFSET_BASIS, &v4.octets()),
        IpAddr::V6(v6) => fnv1a_64_step(FNV_OFFSET_BASIS, &v6.octets()),
    };
    mix_u64(fnv1a_64_step(hash, &addr.port().to_le_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

    #[tokio::test]
    async fn test_zero_shards_rejected() {
        let err = UdpFanoutPool::bind_ephemeral(0)
            .await
            .err()
            .expect("zero shard bind should fail");
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);

        let err2 = UdpFanoutPool::from_tokio_sockets(Vec::new())
            .err()
            .expect("empty socket list should fail");
        assert_eq!(err2.kind(), io::ErrorKind::InvalidInput);
    }

    #[tokio::test]
    async fn test_nonzero_port_multi_shard_rejected() {
        let addr: SocketAddr = ([127, 0, 0, 1], 40_000).into();
        let err = UdpFanoutPool::bind(addr, 2)
            .await
            .err()
            .expect("nonzero port with multiple shards should fail");
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
    }

    #[tokio::test]
    async fn test_deterministic_player_routing() {
        let pool = UdpFanoutPool::bind_ephemeral(4)
            .await
            .expect("bind_ephemeral(4) should succeed");
        assert_eq!(pool.shard_count(), 4);

        let mut seen_shards = HashSet::new();
        for player_id in 1..=64_u32 {
            let s1 = pool.route_player(player_id);
            let s2 = pool.route_player(player_id);
            assert_eq!(s1, s2, "routing must be deterministic for player_id");
            assert!(s1 < 4);
            seen_shards.insert(s1);
        }
        assert_eq!(
            seen_shards.len(),
            4,
            "64 player IDs should hit all 4 shards"
        );
    }

    #[tokio::test]
    async fn test_deterministic_addr_routing() {
        let pool = UdpFanoutPool::bind_ephemeral(4)
            .await
            .expect("bind_ephemeral(4) should succeed");

        let mut seen_shards = HashSet::new();
        for port in 10_000..10_064_u16 {
            let addr = SocketAddr::new(
                IpAddr::V4(Ipv4Addr::new(10, 0, 1, (port % 250) as u8)),
                port,
            );
            let s1 = pool.route_addr(addr);
            let s2 = pool.route_addr(addr);
            assert_eq!(s1, s2, "routing must be deterministic for SocketAddr");
            assert!(s1 < 4);
            seen_shards.insert(s1);
        }
        assert_eq!(seen_shards.len(), 4, "64 addresses should hit all 4 shards");

        let v6 = SocketAddr::new(IpAddr::V6(Ipv6Addr::LOCALHOST), 7777);
        assert_eq!(pool.route_addr(v6), pool.route_addr(v6));
        assert!(pool.route_addr(v6) < 4);
    }

    #[tokio::test]
    async fn test_multi_shard_loopback_send_recv_delivery() {
        let pool = UdpFanoutPool::bind_ephemeral(4)
            .await
            .expect("bind_ephemeral(4) should succeed");
        let shard_addrs: HashSet<SocketAddr> = pool
            .local_addrs()
            .expect("local_addrs should succeed")
            .into_iter()
            .collect();
        assert_eq!(shard_addrs.len(), 4);

        let recv_sock = UdpSocket::bind("127.0.0.1:0")
            .await
            .expect("receiver bind should succeed");
        let recv_addr = recv_sock.local_addr().unwrap();

        let mut observed_sources = HashSet::new();
        let mut received_payloads = Vec::new();
        let mut buf = [0u8; 256];

        for player_id in 1..=24_u32 {
            let msg = format!("snap:{player_id}");
            let sent = pool
                .send_to_player(player_id, msg.as_bytes(), recv_addr)
                .await
                .expect("send_to_player should succeed");
            assert_eq!(sent, msg.len());

            let (n, src) = recv_sock.recv_from(&mut buf).await.expect("recv_from ok");
            assert!(
                shard_addrs.contains(&src),
                "source {src} should belong to pool shards"
            );
            observed_sources.insert(src);
            received_payloads.push(String::from_utf8(buf[..n].to_vec()).unwrap());
        }

        assert_eq!(received_payloads.len(), 24);
        assert_eq!(
            observed_sources.len(),
            4,
            "24 players should fan out across all 4 shard sockets"
        );

        let addr_msg = b"addr-routed-packet";
        let sent = pool
            .try_send_to_addr(addr_msg, recv_addr)
            .expect("try_send_to_addr should succeed");
        assert_eq!(sent, addr_msg.len());
        let (n, src) = recv_sock.recv_from(&mut buf).await.expect("recv_from ok");
        assert_eq!(&buf[..n], addr_msg);
        assert!(shard_addrs.contains(&src));
    }

    #[tokio::test]
    async fn test_batch_dispatch_and_metrics_tracking() {
        let pool = UdpFanoutPool::bind_ephemeral(3)
            .await
            .expect("bind_ephemeral(3) should succeed");

        let recv_sock = UdpSocket::bind("127.0.0.1:0")
            .await
            .expect("receiver bind should succeed");
        let recv_addr = recv_sock.local_addr().unwrap();

        let payloads: Vec<(u32, SocketAddr, Vec<u8>)> = (1..=15_u32)
            .map(|id| (id, recv_addr, format!("tick-snapshot-{id}").into_bytes()))
            .collect();

        let expected_bytes: usize = payloads.iter().map(|(_, _, p)| p.len()).sum();
        let batch_res = pool.try_send_batch(
            payloads
                .iter()
                .map(|(id, addr, p)| (*id, *addr, p.as_slice())),
        );

        assert_eq!(batch_res.attempted, 15);
        assert_eq!(batch_res.sent, 15);
        assert_eq!(batch_res.bytes_sent, expected_bytes);
        assert_eq!(batch_res.would_block, 0);
        assert_eq!(batch_res.errors, 0);

        let snap = pool.metrics_snapshot();
        assert_eq!(snap.shard_count, 3);
        assert_eq!(snap.total_packets_sent, 15);
        assert_eq!(snap.total_bytes_sent, expected_bytes as u64);
        assert_eq!(snap.total_send_errors, 0);
        assert_eq!(snap.total_would_block, 0);

        let sum_pkts: u64 = snap.per_shard.iter().map(|s| s.packets_sent).sum();
        let sum_bytes: u64 = snap.per_shard.iter().map(|s| s.bytes_sent).sum();
        assert_eq!(sum_pkts, 15);
        assert_eq!(sum_bytes, expected_bytes as u64);

        pool.reset_metrics();
        let cleared = pool.metrics_snapshot();
        assert_eq!(cleared.total_packets_sent, 0);
        assert_eq!(cleared.total_bytes_sent, 0);
    }
}
