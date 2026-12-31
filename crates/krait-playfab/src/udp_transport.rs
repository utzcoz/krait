// SPDX-License-Identifier: GPL-3.0-only

use std::io;
use std::net::{SocketAddr, UdpSocket};

pub const KPF_MAGIC: [u8; 4] = *b"KPF1";
pub const KPF_VERSION: u16 = 1;
pub const KPF_HEADER_LEN: usize = 16;
pub const KPF_CHANNEL_PARTY: u16 = 1;
pub const KPF_CHANNEL_GAMECHAT2: u16 = 2;
pub const KPF_MAX_PAYLOAD: usize = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KpfFrame {
    pub version: u16,
    pub channel: u16,
    pub sender_id: u32,
    pub payload: Vec<u8>,
}

/// Encodes a 16-byte `KPF1` header followed by payload bytes.
pub fn encode_kpf_frame(channel: u16, sender_id: u32, payload: &[u8]) -> Result<Vec<u8>, String> {
    if payload.len() > KPF_MAX_PAYLOAD {
        return Err(format!(
            "KPF1 payload exceeds maximum size: {} > {KPF_MAX_PAYLOAD}",
            payload.len()
        ));
    }
    let mut out = Vec::with_capacity(KPF_HEADER_LEN + payload.len());
    out.extend_from_slice(&KPF_MAGIC);
    out.extend_from_slice(&KPF_VERSION.to_le_bytes());
    out.extend_from_slice(&channel.to_le_bytes());
    out.extend_from_slice(&sender_id.to_le_bytes());
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out.extend_from_slice(payload);
    Ok(out)
}

/// Decodes and validates a 16-byte `KPF1` framed datagram.
pub fn decode_kpf_frame(datagram: &[u8]) -> Result<KpfFrame, String> {
    if datagram.len() < KPF_HEADER_LEN {
        return Err("truncated KPF1 header".to_owned());
    }
    if datagram[0..4] != KPF_MAGIC {
        return Err("invalid KPF1 magic".to_owned());
    }
    let version = u16::from_le_bytes([datagram[4], datagram[5]]);
    if version != KPF_VERSION {
        return Err(format!("unsupported KPF1 version: {version}"));
    }
    let channel = u16::from_le_bytes([datagram[6], datagram[7]]);
    if channel != KPF_CHANNEL_PARTY && channel != KPF_CHANNEL_GAMECHAT2 {
        return Err(format!("unknown KPF1 channel: {channel}"));
    }
    let sender_id = u32::from_le_bytes([datagram[8], datagram[9], datagram[10], datagram[11]]);
    let payload_len =
        u32::from_le_bytes([datagram[12], datagram[13], datagram[14], datagram[15]]) as usize;
    if payload_len > KPF_MAX_PAYLOAD {
        return Err(format!("KPF1 payload length exceeds limit: {payload_len}"));
    }
    if datagram.len() < KPF_HEADER_LEN + payload_len {
        return Err("truncated KPF1 payload".to_owned());
    }
    Ok(KpfFrame {
        version,
        channel,
        sender_id,
        payload: datagram[KPF_HEADER_LEN..KPF_HEADER_LEN + payload_len].to_vec(),
    })
}

/// Lightweight loopback/LAN UDP transport for framed Party and GameChat2 packets.
pub struct KraitUdpMesh {
    socket: UdpSocket,
}

impl KraitUdpMesh {
    pub fn bind(addr: &str) -> io::Result<Self> {
        let socket = UdpSocket::bind(addr)?;
        socket.set_nonblocking(true)?;
        Ok(Self { socket })
    }

    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        self.socket.local_addr()
    }

    pub fn send_frame(
        &self,
        dest: SocketAddr,
        channel: u16,
        sender_id: u32,
        payload: &[u8],
    ) -> io::Result<usize> {
        let raw = encode_kpf_frame(channel, sender_id, payload)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
        self.socket.send_to(&raw, dest)
    }

    pub fn try_recv_frame(&self) -> io::Result<Option<(KpfFrame, SocketAddr)>> {
        let mut buf = vec![0u8; KPF_HEADER_LEN + KPF_MAX_PAYLOAD];
        match self.socket.recv_from(&mut buf) {
            Ok((n, src)) => {
                let frame = decode_kpf_frame(&buf[..n])
                    .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
                Ok(Some((frame, src)))
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => Ok(None),
            Err(e) => Err(e),
        }
    }
}
