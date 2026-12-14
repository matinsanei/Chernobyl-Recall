use std::fmt;
use std::io;
use std::net::SocketAddr;
use tokio::net::UdpSocket;

/// Default number of datagram slots pre-allocated in [`SnapshotBatchBuffer`].
pub const DEFAULT_BATCH_CAPACITY: usize = 256;

/// Maximum payload size per queued UDP datagram (safe IPv4/IPv6 MTU ceiling).
pub const MAX_DATAGRAM_BYTES: usize = 1200;

/// Requested kernel socket send/receive buffer size (1 MiB) for UDP egress.
const TUNED_SOCKET_BUF_BYTES: i32 = 1024 * 1024;

/// Error returned when pushing a datagram into [`SnapshotBatchBuffer`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BatchPushError {
    /// The pre-allocated queue has reached its fixed capacity.
    Full { capacity: usize },
    /// The datagram payload exceeds [`MAX_DATAGRAM_BYTES`].
    PayloadTooLarge { len: usize, max: usize },
}

impl fmt::Display for BatchPushError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Full { capacity } => {
                write!(f, "snapshot batch buffer is full (capacity: {capacity})")
            }
            Self::PayloadTooLarge { len, max } => {
                write!(
                    f,
                    "datagram payload ({len} bytes) exceeds max ({max} bytes)"
                )
            }
        }
    }
}

impl std::error::Error for BatchPushError {}

#[derive(Clone, Debug)]
struct QueuedDatagram {
    addr: SocketAddr,
    len: usize,
    buf: [u8; MAX_DATAGRAM_BYTES],
}

impl QueuedDatagram {
    fn empty() -> Self {
        Self {
            addr: SocketAddr::from(([0, 0, 0, 0], 0)),
            len: 0,
            buf: [0u8; MAX_DATAGRAM_BYTES],
        }
    }
}

/// Fixed-capacity, pre-allocated UDP datagram batch buffer.
///
/// All slot storage is allocated once on construction. Subsequent
/// [`push_datagram`](Self::push_datagram), [`clear`](Self::clear),
/// [`as_slices`](Self::as_slices), and [`flush_to_socket`](Self::flush_to_socket)
/// calls perform zero heap allocations.
#[derive(Clone, Debug)]
pub struct SnapshotBatchBuffer {
    slots: Vec<QueuedDatagram>,
    count: usize,
}

impl Default for SnapshotBatchBuffer {
    fn default() -> Self {
        Self::new(DEFAULT_BATCH_CAPACITY)
    }
}

impl SnapshotBatchBuffer {
    /// Allocates a batch buffer with `capacity` fixed datagram slots.
    pub fn new(capacity: usize) -> Self {
        let mut slots = Vec::with_capacity(capacity);
        slots.resize_with(capacity, QueuedDatagram::empty);
        Self { slots, count: 0 }
    }

    /// Returns the fixed maximum number of datagrams this buffer can hold.
    pub fn capacity(&self) -> usize {
        self.slots.len()
    }

    /// Returns the number of currently queued datagrams.
    pub fn len(&self) -> usize {
        self.count
    }

    /// Returns `true` if no datagrams are queued.
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// Resets the active datagram count to zero without releasing backing memory.
    pub fn clear(&mut self) {
        self.count = 0;
    }

    /// Copies `payload` into the next pre-allocated slot targeted at `addr`.
    pub fn push_datagram(
        &mut self,
        addr: SocketAddr,
        payload: &[u8],
    ) -> Result<(), BatchPushError> {
        if payload.len() > MAX_DATAGRAM_BYTES {
            return Err(BatchPushError::PayloadTooLarge {
                len: payload.len(),
                max: MAX_DATAGRAM_BYTES,
            });
        }
        if self.count >= self.slots.len() {
            return Err(BatchPushError::Full {
                capacity: self.slots.len(),
            });
        }

        let slot = &mut self.slots[self.count];
        slot.addr = addr;
        slot.len = payload.len();
        slot.buf[..payload.len()].copy_from_slice(payload);
        self.count += 1;
        Ok(())
    }

    /// Iterates over queued `(target_addr, payload_slice)` pairs without allocating.
    pub fn as_slices(&self) -> impl ExactSizeIterator<Item = (SocketAddr, &[u8])> + '_ {
        self.slots[..self.count]
            .iter()
            .map(|slot| (slot.addr, &slot.buf[..slot.len]))
    }

    /// Flushes all queued datagrams to `socket` and clears the buffer.
    ///
    /// If sending fails partway through, already-sent datagrams are removed
    /// in-place without allocating so only the unsent suffix remains queued.
    ///
    /// Returns the number of datagrams sent.
    pub async fn flush_to_socket(&mut self, socket: &UdpSocket) -> io::Result<usize> {
        let total = self.count;
        let mut sent = 0;
        while sent < total {
            let slot = &self.slots[sent];
            match socket.send_to(&slot.buf[..slot.len], slot.addr).await {
                Ok(_) => {
                    sent += 1;
                }
                Err(err) => {
                    if sent > 0 {
                        self.slots[..total].rotate_left(sent);
                    }
                    self.count = total - sent;
                    return Err(err);
                }
            }
        }
        self.clear();
        Ok(total)
    }

    #[cfg(test)]
    fn backing_ptr(&self) -> *const QueuedDatagram {
        self.slots.as_ptr()
    }
}

/// Binds a non-blocking Tokio [`UdpSocket`] tuned for high-rate snapshot egress.
///
/// On Linux, `SO_REUSEADDR`, `SO_REUSEPORT`, and larger `SO_SNDBUF`/`SO_RCVBUF`
/// socket options are applied prior to `bind(2)`.
pub fn bind_tuned_udp_socket(addr: SocketAddr) -> io::Result<UdpSocket> {
    let std_sock = bind_std_tuned_udp_socket(addr)?;
    std_sock.set_nonblocking(true)?;
    UdpSocket::from_std(std_sock)
}

#[cfg(target_os = "linux")]
fn bind_std_tuned_udp_socket(addr: SocketAddr) -> io::Result<std::net::UdpSocket> {
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::os::fd::{FromRawFd, RawFd};

    const AF_INET: i32 = 2;
    const AF_INET6: i32 = 10;
    const SOCK_DGRAM: i32 = 2;
    const SOCK_CLOEXEC: i32 = 0o2000000;
    const SOL_SOCKET: i32 = 1;
    const SO_REUSEADDR: i32 = 2;
    const SO_SNDBUF: i32 = 7;
    const SO_RCVBUF: i32 = 8;
    const SO_REUSEPORT: i32 = 15;

    #[repr(C)]
    struct SockAddrIn {
        sin_family: u16,
        sin_port: u16,
        sin_addr: u32,
        sin_zero: [u8; 8],
    }

    #[repr(C)]
    struct SockAddrIn6 {
        sin6_family: u16,
        sin6_port: u16,
        sin6_flowinfo: u32,
        sin6_addr: [u8; 16],
        sin6_scope_id: u32,
    }

    extern "C" {
        fn socket(domain: i32, ty: i32, protocol: i32) -> i32;
        fn setsockopt(
            sockfd: i32,
            level: i32,
            optname: i32,
            optval: *const c_void,
            optlen: u32,
        ) -> i32;
        fn bind(sockfd: i32, addr: *const c_void, addrlen: u32) -> i32;
        fn close(fd: i32) -> i32;
    }

    struct FdGuard(RawFd);
    impl Drop for FdGuard {
        fn drop(&mut self) {
            if self.0 >= 0 {
                // SAFETY: `self.0` is an owned file descriptor not yet transferred to `UdpSocket`.
                unsafe {
                    close(self.0);
                }
            }
        }
    }

    let domain = match addr {
        SocketAddr::V4(_) => AF_INET,
        SocketAddr::V6(_) => AF_INET6,
    };

    // SAFETY: Standard POSIX `socket(2)` call with valid domain and `SOCK_DGRAM | SOCK_CLOEXEC`.
    let raw_fd = unsafe { socket(domain, SOCK_DGRAM | SOCK_CLOEXEC, 0) };
    if raw_fd < 0 {
        return Err(io::Error::last_os_error());
    }
    let mut guard = FdGuard(raw_fd);

    let enable: i32 = 1;
    // SAFETY: `raw_fd` is a valid open socket fd and `enable` is a valid 4-byte `i32`.
    if unsafe {
        setsockopt(
            raw_fd,
            SOL_SOCKET,
            SO_REUSEADDR,
            (&raw const enable).cast::<c_void>(),
            size_of::<i32>() as u32,
        )
    } != 0
    {
        return Err(io::Error::last_os_error());
    }

    // SAFETY: `raw_fd` is a valid open socket fd and `enable` is a valid 4-byte `i32`.
    if unsafe {
        setsockopt(
            raw_fd,
            SOL_SOCKET,
            SO_REUSEPORT,
            (&raw const enable).cast::<c_void>(),
            size_of::<i32>() as u32,
        )
    } != 0
    {
        return Err(io::Error::last_os_error());
    }

    let buf_size = TUNED_SOCKET_BUF_BYTES;
    // Best-effort buffer tuning; kernel `rmem_max`/`wmem_max` clamps larger values cleanly.
    // SAFETY: `raw_fd` is a valid open socket fd and `buf_size` is a valid 4-byte `i32`.
    unsafe {
        let _ = setsockopt(
            raw_fd,
            SOL_SOCKET,
            SO_SNDBUF,
            (&raw const buf_size).cast::<c_void>(),
            size_of::<i32>() as u32,
        );
        let _ = setsockopt(
            raw_fd,
            SOL_SOCKET,
            SO_RCVBUF,
            (&raw const buf_size).cast::<c_void>(),
            size_of::<i32>() as u32,
        );
    }

    let bind_res = match addr {
        SocketAddr::V4(v4) => {
            let sa = SockAddrIn {
                sin_family: AF_INET as u16,
                sin_port: v4.port().to_be(),
                sin_addr: u32::from_ne_bytes(v4.ip().octets()),
                sin_zero: [0u8; 8],
            };
            // SAFETY: `sa` is a properly initialized `sockaddr_in` for `AF_INET`.
            unsafe {
                bind(
                    raw_fd,
                    (&raw const sa).cast::<c_void>(),
                    size_of::<SockAddrIn>() as u32,
                )
            }
        }
        SocketAddr::V6(v6) => {
            let sa = SockAddrIn6 {
                sin6_family: AF_INET6 as u16,
                sin6_port: v6.port().to_be(),
                sin6_flowinfo: v6.flowinfo(),
                sin6_addr: v6.ip().octets(),
                sin6_scope_id: v6.scope_id(),
            };
            // SAFETY: `sa` is a properly initialized `sockaddr_in6` for `AF_INET6`.
            unsafe {
                bind(
                    raw_fd,
                    (&raw const sa).cast::<c_void>(),
                    size_of::<SockAddrIn6>() as u32,
                )
            }
        }
    };

    if bind_res != 0 {
        return Err(io::Error::last_os_error());
    }

    let owned_fd = guard.0;
    guard.0 = -1;
    // SAFETY: `owned_fd` is a valid, bound UDP socket fd whose ownership transfers to `UdpSocket`.
    Ok(unsafe { std::net::UdpSocket::from_raw_fd(owned_fd) })
}

#[cfg(not(target_os = "linux"))]
fn bind_std_tuned_udp_socket(addr: SocketAddr) -> io::Result<std::net::UdpSocket> {
    let _ = TUNED_SOCKET_BUF_BYTES;
    std::net::UdpSocket::bind(addr)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batch_push_and_as_slices_preserves_order_and_payloads() {
        let mut batch = SnapshotBatchBuffer::new(4);
        assert!(batch.is_empty());
        assert_eq!(batch.len(), 0);
        assert_eq!(batch.capacity(), 4);

        let a1: SocketAddr = "127.0.0.1:40001".parse().unwrap();
        let a2: SocketAddr = "127.0.0.1:40002".parse().unwrap();

        batch.push_datagram(a1, b"snap-1").unwrap();
        batch.push_datagram(a2, b"snap-22").unwrap();

        assert!(!batch.is_empty());
        assert_eq!(batch.len(), 2);

        let items: Vec<(SocketAddr, &[u8])> = batch.as_slices().collect();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0], (a1, b"snap-1".as_slice()));
        assert_eq!(items[1], (a2, b"snap-22".as_slice()));
    }

    #[test]
    fn capacity_overflow_and_oversized_payload_are_rejected() {
        let mut batch = SnapshotBatchBuffer::new(2);
        let addr: SocketAddr = "127.0.0.1:41000".parse().unwrap();

        batch.push_datagram(addr, b"one").unwrap();
        batch.push_datagram(addr, b"two").unwrap();
        assert_eq!(
            batch.push_datagram(addr, b"three"),
            Err(BatchPushError::Full { capacity: 2 })
        );
        assert_eq!(batch.len(), 2);

        let oversized = vec![0xAAu8; MAX_DATAGRAM_BYTES + 1];
        assert_eq!(
            batch.push_datagram(addr, &oversized),
            Err(BatchPushError::PayloadTooLarge {
                len: MAX_DATAGRAM_BYTES + 1,
                max: MAX_DATAGRAM_BYTES,
            })
        );
    }

    #[test]
    fn clear_and_reuse_keeps_backing_allocation_unchanged() {
        let mut batch = SnapshotBatchBuffer::new(3);
        let addr: SocketAddr = "127.0.0.1:42000".parse().unwrap();
        let initial_ptr = batch.backing_ptr();
        let initial_cap = batch.capacity();

        for i in 0..3u8 {
            batch.push_datagram(addr, &[i; 16]).unwrap();
        }
        assert_eq!(batch.len(), 3);

        batch.clear();
        assert!(batch.is_empty());
        assert_eq!(batch.len(), 0);
        assert_eq!(batch.capacity(), initial_cap);
        assert_eq!(batch.backing_ptr(), initial_ptr);

        for i in 10..13u8 {
            batch.push_datagram(addr, &[i; 32]).unwrap();
        }
        assert_eq!(batch.len(), 3);
        assert_eq!(batch.capacity(), initial_cap);
        assert_eq!(batch.backing_ptr(), initial_ptr);
    }

    #[tokio::test]
    async fn loopback_udp_flush_delivers_all_batched_datagrams() {
        let sender = bind_tuned_udp_socket("127.0.0.1:0".parse().unwrap()).unwrap();
        let receiver = bind_tuned_udp_socket("127.0.0.1:0".parse().unwrap()).unwrap();
        let recv_addr = receiver.local_addr().unwrap();

        let mut batch = SnapshotBatchBuffer::new(8);
        batch.push_datagram(recv_addr, b"alpha").unwrap();
        batch.push_datagram(recv_addr, b"bravo").unwrap();
        batch.push_datagram(recv_addr, b"charlie").unwrap();

        let sent = batch.flush_to_socket(&sender).await.unwrap();
        assert_eq!(sent, 3);
        assert!(batch.is_empty());

        let mut received = Vec::with_capacity(3);
        let mut buf = [0u8; 64];
        for _ in 0..3 {
            let (n, _from) = tokio::time::timeout(
                std::time::Duration::from_secs(2),
                receiver.recv_from(&mut buf),
            )
            .await
            .expect("timed out waiting for loopback datagram")
            .unwrap();
            received.push(buf[..n].to_vec());
        }

        assert_eq!(
            received,
            vec![b"alpha".to_vec(), b"bravo".to_vec(), b"charlie".to_vec()]
        );
    }

    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn tuned_socket_allows_so_reuseport_on_same_addr() {
        let sock_a = bind_tuned_udp_socket("127.0.0.1:0".parse().unwrap()).unwrap();
        let shared_addr = sock_a.local_addr().unwrap();
        let sock_b = bind_tuned_udp_socket(shared_addr).unwrap();
        assert_eq!(sock_b.local_addr().unwrap(), shared_addr);
    }

    #[test]
    fn max_datagram_bytes_is_ipv6_safe_and_rejects_over_1200() {
        const { assert!(MAX_DATAGRAM_BYTES <= 1200) };
        let mut batch = SnapshotBatchBuffer::new(2);
        let addr: SocketAddr = "127.0.0.1:41001".parse().unwrap();

        let ok_payload = vec![0x55u8; 1200];
        assert!(batch.push_datagram(addr, &ok_payload).is_ok());

        let too_large = vec![0x55u8; 1201];
        assert_eq!(
            batch.push_datagram(addr, &too_large),
            Err(BatchPushError::PayloadTooLarge {
                len: 1201,
                max: MAX_DATAGRAM_BYTES,
            })
        );
    }

    #[tokio::test]
    async fn partial_flush_failure_retains_only_unsent_suffix_without_allocating() {
        let sender = bind_tuned_udp_socket("127.0.0.1:0".parse().unwrap()).unwrap();
        let receiver = bind_tuned_udp_socket("127.0.0.1:0".parse().unwrap()).unwrap();
        let recv_addr = receiver.local_addr().unwrap();
        let bad_v6_addr: SocketAddr = "[::1]:9".parse().unwrap();

        let mut batch = SnapshotBatchBuffer::new(4);
        let initial_ptr = batch.backing_ptr();
        let initial_cap = batch.capacity();

        batch.push_datagram(recv_addr, b"first-ok").unwrap();
        batch.push_datagram(bad_v6_addr, b"second-fail").unwrap();
        batch.push_datagram(recv_addr, b"third-ok").unwrap();

        let res = batch.flush_to_socket(&sender).await;
        assert!(
            res.is_err(),
            "expected IPv4 socket send to IPv6 addr to fail"
        );

        let mut buf = [0u8; 64];
        let (n, _) = tokio::time::timeout(
            std::time::Duration::from_secs(2),
            receiver.recv_from(&mut buf),
        )
        .await
        .expect("timed out waiting for first datagram")
        .unwrap();
        assert_eq!(&buf[..n], b"first-ok");

        assert_eq!(batch.backing_ptr(), initial_ptr);
        assert_eq!(batch.capacity(), initial_cap);
        assert_eq!(batch.len(), 2);

        let remaining: Vec<(SocketAddr, &[u8])> = batch.as_slices().collect();
        assert_eq!(
            remaining,
            vec![
                (bad_v6_addr, b"second-fail".as_slice()),
                (recv_addr, b"third-ok".as_slice()),
            ]
        );
    }
}
