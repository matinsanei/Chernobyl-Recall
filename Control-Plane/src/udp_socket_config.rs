use std::fmt;
use std::net::{SocketAddr, UdpSocket};

/// Maximum `sendmmsg` / `recvmmsg` batch size supported per syscall.
pub const MAX_BATCH_CEILING: usize = 64;

/// Minimum supported IP/UDP MTU in bytes (RFC 791 minimum internetwork MTU).
pub const MIN_UDP_MTU_BYTES: usize = 576;

/// Maximum IPv4 UDP datagram payload/MTU bound in bytes.
pub const MAX_UDP_MTU_BYTES: usize = 65_507;

/// Production-oriented UDP socket tuning profile for multi-shard NIC throughput.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UdpSocketProfile {
    pub bind_addr: SocketAddr,
    pub shard_count: usize,
    pub reuse_port: bool,
    pub send_buf_bytes: usize,
    pub recv_buf_bytes: usize,
    pub max_batch_size: usize,
    pub mtu_bytes: usize,
}

/// Deterministic bind specification for a single UDP worker shard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UdpShardPlan {
    pub shard_index: usize,
    pub bind_addr: SocketAddr,
    pub reuse_port: bool,
    pub send_buf_bytes: usize,
    pub recv_buf_bytes: usize,
    pub max_batch_size: usize,
    pub mtu_bytes: usize,
    pub nonblocking: bool,
}

/// Validated, deterministic per-shard UDP bind plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UdpBindPlan {
    pub shards: Vec<UdpShardPlan>,
}

/// Result of binding non-blocking `std::net::UdpSocket` instances from a [`UdpSocketProfile`].
///
/// Safe `std::net::UdpSocket` cannot configure `SO_SNDBUF` or `SO_RCVBUF` without
/// `socket2`/`libc`, so `buffers_applied` is always `false` and the planned buffer
/// sizes are surfaced explicitly for callers or downstream OS/socket2 tuning.
#[derive(Debug)]
pub struct StdUdpBindResult {
    pub sockets: Vec<UdpSocket>,
    pub planned_send_buf_bytes: usize,
    pub planned_recv_buf_bytes: usize,
    pub buffers_applied: bool,
}

/// Validation and socket binding errors for [`UdpSocketProfile`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UdpTuningError {
    ZeroShards,
    ZeroSendBuffer,
    ZeroRecvBuffer,
    ReusePortRequiresNonZeroPort,
    MultiShardRequiresReusePort,
    ReusePortUnsupportedInStd,
    BatchSizeOutOfBounds {
        requested: usize,
        max: usize,
    },
    MtuOutOfBounds {
        requested: usize,
        min: usize,
        max: usize,
    },
    BindFailed {
        shard_index: usize,
        message: String,
    },
}

impl fmt::Display for UdpTuningError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ZeroShards => write!(f, "shard_count must be at least 1"),
            Self::ZeroSendBuffer => write!(f, "send_buf_bytes must be non-zero"),
            Self::ZeroRecvBuffer => write!(f, "recv_buf_bytes must be non-zero"),
            Self::ReusePortRequiresNonZeroPort => {
                write!(f, "multi-shard SO_REUSEPORT requires a non-zero bind port")
            }
            Self::MultiShardRequiresReusePort => {
                write!(f, "shard_count > 1 requires reuse_port = true")
            }
            Self::ReusePortUnsupportedInStd => write!(
                f,
                "std::net::UdpSocket cannot configure SO_REUSEPORT without socket2; \
                 multi-shard shared-port bind is unsupported in bind_nonblocking_std"
            ),
            Self::BatchSizeOutOfBounds { requested, max } => {
                write!(f, "max_batch_size {requested} must be within 1..={max}")
            }
            Self::MtuOutOfBounds {
                requested,
                min,
                max,
            } => {
                write!(f, "mtu_bytes {requested} must be within {min}..={max}")
            }
            Self::BindFailed {
                shard_index,
                message,
            } => write!(f, "failed to bind UDP shard {shard_index}: {message}"),
        }
    }
}

impl std::error::Error for UdpTuningError {}

impl UdpSocketProfile {
    /// Creates a production NIC throughput profile with tuned 4 MiB buffers,
    /// 64-packet `sendmmsg`/`recvmmsg` batch ceiling, and 1472-byte Ethernet UDP MTU.
    #[must_use]
    pub const fn production_nic(bind_addr: SocketAddr, shard_count: usize) -> Self {
        Self {
            bind_addr,
            shard_count,
            reuse_port: shard_count > 1,
            send_buf_bytes: 4 * 1024 * 1024,
            recv_buf_bytes: 4 * 1024 * 1024,
            max_batch_size: MAX_BATCH_CEILING,
            mtu_bytes: 1472,
        }
    }

    /// Validates the tuning profile without allocating or binding sockets.
    pub fn validate(&self) -> Result<(), UdpTuningError> {
        if self.shard_count == 0 {
            return Err(UdpTuningError::ZeroShards);
        }
        if self.send_buf_bytes == 0 {
            return Err(UdpTuningError::ZeroSendBuffer);
        }
        if self.recv_buf_bytes == 0 {
            return Err(UdpTuningError::ZeroRecvBuffer);
        }
        if self.shard_count > 1 {
            if !self.reuse_port {
                return Err(UdpTuningError::MultiShardRequiresReusePort);
            }
            if self.bind_addr.port() == 0 {
                return Err(UdpTuningError::ReusePortRequiresNonZeroPort);
            }
        }
        if self.max_batch_size == 0 || self.max_batch_size > MAX_BATCH_CEILING {
            return Err(UdpTuningError::BatchSizeOutOfBounds {
                requested: self.max_batch_size,
                max: MAX_BATCH_CEILING,
            });
        }
        if self.mtu_bytes < MIN_UDP_MTU_BYTES || self.mtu_bytes > MAX_UDP_MTU_BYTES {
            return Err(UdpTuningError::MtuOutOfBounds {
                requested: self.mtu_bytes,
                min: MIN_UDP_MTU_BYTES,
                max: MAX_UDP_MTU_BYTES,
            });
        }
        Ok(())
    }

    /// Computes a deterministic per-shard bind plan.
    pub fn build_bind_plan(&self) -> Result<UdpBindPlan, UdpTuningError> {
        self.validate()?;
        let shards = (0..self.shard_count)
            .map(|shard_index| UdpShardPlan {
                shard_index,
                bind_addr: self.bind_addr,
                reuse_port: self.reuse_port,
                send_buf_bytes: self.send_buf_bytes,
                recv_buf_bytes: self.recv_buf_bytes,
                max_batch_size: self.max_batch_size,
                mtu_bytes: self.mtu_bytes,
                nonblocking: true,
            })
            .collect();
        Ok(UdpBindPlan { shards })
    }

    /// Validates the profile and binds a non-blocking `std::net::UdpSocket`
    /// for a single-shard plan.
    ///
    /// Safe `std::net::UdpSocket` cannot set `SO_REUSEPORT`, `SO_SNDBUF`, or
    /// `SO_RCVBUF` without `socket2`/`libc`:
    /// - Profiles with `shard_count > 1` or `reuse_port = true` are rejected
    ///   upfront with [`UdpTuningError::ReusePortUnsupportedInStd`] before any
    ///   socket is bound.
    /// - Single-shard profiles bind with `nonblocking = true` and return
    ///   [`StdUdpBindResult`] with `buffers_applied = false` and the planned
    ///   `send_buf_bytes` / `recv_buf_bytes` preserved for caller inspection.
    pub fn bind_nonblocking_std(&self) -> Result<StdUdpBindResult, UdpTuningError> {
        let plan = self.build_bind_plan()?;
        if plan.shards.len() > 1 || plan.shards.iter().any(|shard| shard.reuse_port) {
            return Err(UdpTuningError::ReusePortUnsupportedInStd);
        }

        let mut sockets = Vec::with_capacity(plan.shards.len());
        for shard in &plan.shards {
            let socket =
                UdpSocket::bind(shard.bind_addr).map_err(|err| UdpTuningError::BindFailed {
                    shard_index: shard.shard_index,
                    message: err.to_string(),
                })?;
            socket.set_nonblocking(shard.nonblocking).map_err(|err| {
                UdpTuningError::BindFailed {
                    shard_index: shard.shard_index,
                    message: err.to_string(),
                }
            })?;
            sockets.push(socket);
        }

        Ok(StdUdpBindResult {
            sockets,
            planned_send_buf_bytes: self.send_buf_bytes,
            planned_recv_buf_bytes: self.recv_buf_bytes,
            buffers_applied: false,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{IpAddr, Ipv4Addr};

    fn loopback_addr(port: u16) -> SocketAddr {
        SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port)
    }

    #[test]
    fn rejects_zero_shard_count() {
        let profile = UdpSocketProfile::production_nic(loopback_addr(7777), 0);
        assert_eq!(profile.validate(), Err(UdpTuningError::ZeroShards));
    }

    #[test]
    fn rejects_zero_send_and_recv_buffers() {
        let mut no_send = UdpSocketProfile::production_nic(loopback_addr(7777), 1);
        no_send.send_buf_bytes = 0;
        assert_eq!(no_send.validate(), Err(UdpTuningError::ZeroSendBuffer));

        let mut no_recv = UdpSocketProfile::production_nic(loopback_addr(7777), 1);
        no_recv.recv_buf_bytes = 0;
        assert_eq!(no_recv.validate(), Err(UdpTuningError::ZeroRecvBuffer));
    }

    #[test]
    fn validates_reuse_port_multi_shard_non_zero_port() {
        let mut ephemeral_multi = UdpSocketProfile::production_nic(loopback_addr(0), 4);
        ephemeral_multi.reuse_port = true;
        assert_eq!(
            ephemeral_multi.validate(),
            Err(UdpTuningError::ReusePortRequiresNonZeroPort)
        );

        let mut no_reuse_multi = UdpSocketProfile::production_nic(loopback_addr(7777), 4);
        no_reuse_multi.reuse_port = false;
        assert_eq!(
            no_reuse_multi.validate(),
            Err(UdpTuningError::MultiShardRequiresReusePort)
        );

        let valid_multi = UdpSocketProfile::production_nic(loopback_addr(7777), 4);
        assert_eq!(valid_multi.validate(), Ok(()));

        let valid_single_ephemeral = UdpSocketProfile::production_nic(loopback_addr(0), 1);
        assert_eq!(valid_single_ephemeral.validate(), Ok(()));
    }

    #[test]
    fn validates_batch_ceiling_and_mtu_bounds() {
        let mut zero_batch = UdpSocketProfile::production_nic(loopback_addr(7777), 1);
        zero_batch.max_batch_size = 0;
        assert_eq!(
            zero_batch.validate(),
            Err(UdpTuningError::BatchSizeOutOfBounds {
                requested: 0,
                max: MAX_BATCH_CEILING,
            })
        );

        let mut over_batch = UdpSocketProfile::production_nic(loopback_addr(7777), 1);
        over_batch.max_batch_size = MAX_BATCH_CEILING + 1;
        assert_eq!(
            over_batch.validate(),
            Err(UdpTuningError::BatchSizeOutOfBounds {
                requested: 65,
                max: MAX_BATCH_CEILING,
            })
        );

        let mut max_batch = UdpSocketProfile::production_nic(loopback_addr(7777), 1);
        max_batch.max_batch_size = MAX_BATCH_CEILING;
        assert_eq!(max_batch.validate(), Ok(()));

        let mut small_mtu = UdpSocketProfile::production_nic(loopback_addr(7777), 1);
        small_mtu.mtu_bytes = MIN_UDP_MTU_BYTES - 1;
        assert_eq!(
            small_mtu.validate(),
            Err(UdpTuningError::MtuOutOfBounds {
                requested: MIN_UDP_MTU_BYTES - 1,
                min: MIN_UDP_MTU_BYTES,
                max: MAX_UDP_MTU_BYTES,
            })
        );

        let mut huge_mtu = UdpSocketProfile::production_nic(loopback_addr(7777), 1);
        huge_mtu.mtu_bytes = MAX_UDP_MTU_BYTES + 1;
        assert_eq!(
            huge_mtu.validate(),
            Err(UdpTuningError::MtuOutOfBounds {
                requested: MAX_UDP_MTU_BYTES + 1,
                min: MIN_UDP_MTU_BYTES,
                max: MAX_UDP_MTU_BYTES,
            })
        );
    }

    #[test]
    fn builds_deterministic_per_shard_bind_plan() {
        let profile = UdpSocketProfile::production_nic(loopback_addr(7777), 3);
        let plan_a = profile.build_bind_plan().expect("plan_a");
        let plan_b = profile.build_bind_plan().expect("plan_b");

        assert_eq!(plan_a, plan_b);
        assert_eq!(plan_a.shards.len(), 3);
        for (idx, shard) in plan_a.shards.iter().enumerate() {
            assert_eq!(shard.shard_index, idx);
            assert_eq!(shard.bind_addr, loopback_addr(7777));
            assert!(shard.reuse_port);
            assert_eq!(shard.max_batch_size, MAX_BATCH_CEILING);
            assert_eq!(shard.mtu_bytes, 1472);
            assert!(shard.nonblocking);
        }
    }

    #[test]
    fn binds_nonblocking_std_socket_on_loopback_ephemeral() {
        let profile = UdpSocketProfile::production_nic(loopback_addr(0), 1);
        let result = profile
            .bind_nonblocking_std()
            .expect("bind on 127.0.0.1:0 should succeed");

        assert_eq!(result.sockets.len(), 1);
        assert!(!result.buffers_applied);
        assert_eq!(result.planned_send_buf_bytes, 4 * 1024 * 1024);
        assert_eq!(result.planned_recv_buf_bytes, 4 * 1024 * 1024);

        let local_addr = result.sockets[0].local_addr().expect("local_addr");
        assert_eq!(local_addr.ip(), IpAddr::V4(Ipv4Addr::LOCALHOST));
        assert_ne!(local_addr.port(), 0);

        let mut buf = [0_u8; 16];
        let err = result.sockets[0]
            .recv_from(&mut buf)
            .expect_err("non-blocking empty socket must return WouldBlock");
        assert_eq!(err.kind(), std::io::ErrorKind::WouldBlock);
    }

    #[test]
    fn rejects_multi_shard_and_reuse_port_in_bind_nonblocking_std() {
        let multi = UdpSocketProfile::production_nic(loopback_addr(7777), 2);
        assert_eq!(
            multi
                .bind_nonblocking_std()
                .expect_err("multi-shard std bind must be rejected upfront"),
            UdpTuningError::ReusePortUnsupportedInStd
        );

        let mut single_reuse_port = UdpSocketProfile::production_nic(loopback_addr(0), 1);
        single_reuse_port.reuse_port = true;
        assert_eq!(
            single_reuse_port
                .bind_nonblocking_std()
                .expect_err("reuse_port std bind must be rejected upfront"),
            UdpTuningError::ReusePortUnsupportedInStd
        );
    }

    #[test]
    fn preserves_custom_buffer_plan_metadata_in_std_bind_result() {
        let mut profile = UdpSocketProfile::production_nic(loopback_addr(0), 1);
        profile.send_buf_bytes = 512 * 1024;
        profile.recv_buf_bytes = 1024 * 1024;

        let result = profile
            .bind_nonblocking_std()
            .expect("single-shard bind should succeed");
        assert_eq!(result.sockets.len(), 1);
        assert!(!result.buffers_applied);
        assert_eq!(result.planned_send_buf_bytes, 512 * 1024);
        assert_eq!(result.planned_recv_buf_bytes, 1024 * 1024);
    }
}
