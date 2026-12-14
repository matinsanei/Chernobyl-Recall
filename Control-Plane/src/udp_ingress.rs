use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};

/// Default maximum number of UDP datagrams drained per tick.
pub const MAX_INGRESS_BATCH: usize = 64;

/// Maximum un-truncated payload size (in bytes) per inbound UDP datagram.
pub const MAX_INGRESS_PACKET_BYTES: usize = 1200;

/// Borrowed view of a single received UDP datagram inside [`UdpIngressBatch`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IngressDatagram<'a> {
    pub payload: &'a [u8],
    pub peer: SocketAddr,
    pub truncated: bool,
}

/// Summary of a single non-blocking batch drain call.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DrainOutcome {
    /// Number of datagrams captured during this drain call.
    pub received: usize,
    /// Number of captured datagrams that exceeded [`MAX_INGRESS_PACKET_BYTES`].
    pub truncated: usize,
    /// True if the batch reached `capacity()` before `WouldBlock` was observed.
    pub batch_full: bool,
}

#[derive(Clone)]
struct IngressSlot {
    // One extra sentinel byte lets us detect datagrams larger than MAX_INGRESS_PACKET_BYTES
    // without OS-specific MSG_TRUNC flags or extra syscalls.
    buf: [u8; MAX_INGRESS_PACKET_BYTES + 1],
    len: usize,
    peer: SocketAddr,
    truncated: bool,
}

impl Default for IngressSlot {
    fn default() -> Self {
        Self {
            buf: [0u8; MAX_INGRESS_PACKET_BYTES + 1],
            len: 0,
            peer: SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0),
            truncated: false,
        }
    }
}

/// Pre-allocated, zero-allocation-per-tick inbound UDP datagram batch buffer.
pub struct UdpIngressBatch {
    slots: Vec<IngressSlot>,
    count: usize,
}

impl Default for UdpIngressBatch {
    fn default() -> Self {
        Self::new()
    }
}

impl UdpIngressBatch {
    /// Allocates a batch buffer with the default capacity [`MAX_INGRESS_BATCH`].
    pub fn new() -> Self {
        Self::with_capacity(MAX_INGRESS_BATCH)
    }

    /// Allocates a batch buffer with `capacity` pre-allocated datagram slots.
    ///
    /// # Panics
    /// Panics if `capacity == 0`.
    pub fn with_capacity(capacity: usize) -> Self {
        assert!(capacity > 0, "UdpIngressBatch capacity must be > 0");
        Self {
            slots: vec![IngressSlot::default(); capacity],
            count: 0,
        }
    }

    /// Maximum number of datagrams this batch can hold per drain cycle.
    pub fn capacity(&self) -> usize {
        self.slots.len()
    }

    /// Number of datagrams currently populated in the batch.
    pub fn len(&self) -> usize {
        self.count
    }

    /// Returns `true` if no datagrams are currently stored in the batch.
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// Resets the active datagram count to zero without deallocating backing storage.
    pub fn clear(&mut self) {
        self.count = 0;
    }

    /// Iterates over all populated datagrams in arrival order.
    pub fn iter(&self) -> impl Iterator<Item = IngressDatagram<'_>> {
        self.slots[..self.count].iter().map(|slot| IngressDatagram {
            payload: &slot.buf[..slot.len],
            peer: slot.peer,
            truncated: slot.truncated,
        })
    }

    /// Returns the datagram at `index`, or `None` if out of bounds.
    pub fn get(&self, index: usize) -> Option<IngressDatagram<'_>> {
        if index >= self.count {
            return None;
        }
        let slot = &self.slots[index];
        Some(IngressDatagram {
            payload: &slot.buf[..slot.len],
            peer: slot.peer,
            truncated: slot.truncated,
        })
    }

    /// Returns the raw pointer to slot `index`'s backing buffer (useful for pointer-stability checks).
    pub fn slot_buffer_ptr(&self, index: usize) -> Option<*const u8> {
        self.slots.get(index).map(|slot| slot.buf.as_ptr())
    }

    /// Drains up to `capacity() - len()` datagrams from a non-blocking `std::net::UdpSocket`.
    pub fn drain_nonblocking(&mut self, socket: &std::net::UdpSocket) -> io::Result<DrainOutcome> {
        self.drain_with(|buf| socket.recv_from(buf))
    }

    /// Drains up to `capacity() - len()` datagrams from a `tokio::net::UdpSocket` using `try_recv_from`.
    pub fn drain_tokio_nonblocking(
        &mut self,
        socket: &tokio::net::UdpSocket,
    ) -> io::Result<DrainOutcome> {
        self.drain_with(|buf| socket.try_recv_from(buf))
    }

    fn drain_with<F>(&mut self, mut recv_fn: F) -> io::Result<DrainOutcome>
    where
        F: FnMut(&mut [u8]) -> io::Result<(usize, SocketAddr)>,
    {
        let mut outcome = DrainOutcome::default();

        while self.count < self.slots.len() {
            let slot = &mut self.slots[self.count];
            match recv_fn(&mut slot.buf) {
                Ok((n, peer)) => {
                    if n > MAX_INGRESS_PACKET_BYTES {
                        slot.len = MAX_INGRESS_PACKET_BYTES;
                        slot.truncated = true;
                        outcome.truncated += 1;
                    } else {
                        slot.len = n;
                        slot.truncated = false;
                    }
                    slot.peer = peer;
                    self.count += 1;
                    outcome.received += 1;
                }
                Err(err) if err.kind() == io::ErrorKind::WouldBlock => break,
                Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                Err(err) => return Err(err),
            }
        }

        outcome.batch_full = self.count == self.slots.len();
        Ok(outcome)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::UdpSocket;

    fn bind_nonblocking_loopback() -> UdpSocket {
        let sock = UdpSocket::bind("127.0.0.1:0").expect("bind loopback");
        sock.set_nonblocking(true).expect("set nonblocking");
        sock
    }

    #[test]
    fn test_empty_drain_wouldblock() {
        let rx = bind_nonblocking_loopback();
        let mut batch = UdpIngressBatch::new();

        let outcome = batch.drain_nonblocking(&rx).expect("drain empty socket");
        assert_eq!(
            outcome,
            DrainOutcome {
                received: 0,
                truncated: 0,
                batch_full: false,
            }
        );
        assert!(batch.is_empty());
        assert_eq!(batch.len(), 0);
        assert_eq!(batch.capacity(), MAX_INGRESS_BATCH);
    }

    #[test]
    fn test_loopback_batch_drain_and_clear() {
        let rx = bind_nonblocking_loopback();
        let rx_addr = rx.local_addr().expect("rx local addr");

        let tx = UdpSocket::bind("127.0.0.1:0").expect("bind tx");
        let tx_addr = tx.local_addr().expect("tx local addr");

        let payloads: Vec<Vec<u8>> = (0..5)
            .map(|i| format!("pkt-{i}-payload").into_bytes())
            .collect();
        for pkt in &payloads {
            tx.send_to(pkt, rx_addr).expect("send_to loopback");
        }

        let mut batch = UdpIngressBatch::new();
        let outcome = batch.drain_nonblocking(&rx).expect("drain batch");
        assert_eq!(
            outcome,
            DrainOutcome {
                received: 5,
                truncated: 0,
                batch_full: false,
            }
        );
        assert_eq!(batch.len(), 5);

        let drained: Vec<_> = batch.iter().collect();
        assert_eq!(drained.len(), 5);
        for (idx, dgram) in drained.iter().enumerate() {
            assert_eq!(dgram.payload, payloads[idx].as_slice());
            assert_eq!(dgram.peer, tx_addr);
            assert!(!dgram.truncated);
        }

        batch.clear();
        assert_eq!(batch.len(), 0);
        assert!(batch.is_empty());
        assert_eq!(batch.capacity(), MAX_INGRESS_BATCH);
    }

    #[test]
    fn test_batch_capacity_limit_leaves_remaining_for_next_tick() {
        let rx = bind_nonblocking_loopback();
        let rx_addr = rx.local_addr().expect("rx local addr");
        let tx = UdpSocket::bind("127.0.0.1:0").expect("bind tx");

        for i in 0..6u8 {
            tx.send_to(&[i; 16], rx_addr).expect("send");
        }

        let mut batch = UdpIngressBatch::with_capacity(4);
        let tick1 = batch.drain_nonblocking(&rx).expect("tick 1 drain");
        assert_eq!(
            tick1,
            DrainOutcome {
                received: 4,
                truncated: 0,
                batch_full: true,
            }
        );
        assert_eq!(batch.len(), 4);

        batch.clear();
        let tick2 = batch.drain_nonblocking(&rx).expect("tick 2 drain");
        assert_eq!(
            tick2,
            DrainOutcome {
                received: 2,
                truncated: 0,
                batch_full: false,
            }
        );
        assert_eq!(batch.len(), 2);
    }

    #[test]
    fn test_oversized_and_zero_length_datagram_handling() {
        let rx = bind_nonblocking_loopback();
        let rx_addr = rx.local_addr().expect("rx local addr");
        let tx = UdpSocket::bind("127.0.0.1:0").expect("bind tx");

        // 0-byte datagram
        tx.send_to(&[], rx_addr).expect("send empty");
        // Exact max size datagram
        let exact = vec![0xABu8; MAX_INGRESS_PACKET_BYTES];
        tx.send_to(&exact, rx_addr).expect("send exact");
        // Oversized datagram
        let oversized = vec![0xCDu8; MAX_INGRESS_PACKET_BYTES + 128];
        tx.send_to(&oversized, rx_addr).expect("send oversized");

        let mut batch = UdpIngressBatch::new();
        let outcome = batch.drain_nonblocking(&rx).expect("drain");
        assert_eq!(
            outcome,
            DrainOutcome {
                received: 3,
                truncated: 1,
                batch_full: false,
            }
        );

        let d0 = batch.get(0).expect("d0");
        assert!(d0.payload.is_empty());
        assert!(!d0.truncated);

        let d1 = batch.get(1).expect("d1");
        assert_eq!(d1.payload.len(), MAX_INGRESS_PACKET_BYTES);
        assert!(!d1.truncated);

        let d2 = batch.get(2).expect("d2");
        assert_eq!(d2.payload.len(), MAX_INGRESS_PACKET_BYTES);
        assert!(d2.truncated);
    }

    #[test]
    fn test_pointer_and_capacity_stability_across_ticks() {
        let rx = bind_nonblocking_loopback();
        let rx_addr = rx.local_addr().expect("rx local addr");
        let tx = UdpSocket::bind("127.0.0.1:0").expect("bind tx");

        let mut batch = UdpIngressBatch::with_capacity(8);
        let initial_cap = batch.capacity();
        let initial_ptr = batch.slot_buffer_ptr(0).expect("slot 0 ptr");

        for tick in 0..100u8 {
            batch.clear();
            tx.send_to(&[tick; 32], rx_addr).expect("send");
            let outcome = batch.drain_nonblocking(&rx).expect("drain");
            assert_eq!(outcome.received, 1);
            assert_eq!(batch.capacity(), initial_cap);
            assert_eq!(batch.slot_buffer_ptr(0).expect("slot 0 ptr"), initial_ptr);
        }
    }

    #[tokio::test]
    async fn test_tokio_udp_socket_try_recv_from_drain() {
        let rx = tokio::net::UdpSocket::bind("127.0.0.1:0")
            .await
            .expect("bind tokio rx");
        let rx_addr = rx.local_addr().expect("rx addr");
        let tx = tokio::net::UdpSocket::bind("127.0.0.1:0")
            .await
            .expect("bind tokio tx");

        tx.send_to(b"hello-tokio", rx_addr)
            .await
            .expect("send tokio");
        // Ensure packet is queued in loopback before nonblocking drain
        tokio::task::yield_now().await;

        let mut batch = UdpIngressBatch::new();
        let outcome = batch
            .drain_tokio_nonblocking(&rx)
            .expect("drain tokio socket");
        assert_eq!(outcome.received, 1);
        assert_eq!(batch.get(0).expect("dgram").payload, b"hello-tokio");
    }
}
