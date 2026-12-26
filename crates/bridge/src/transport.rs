use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use snow::TransportState;
use std::{
    io::{Error, ErrorKind, Read, Result, Write},
    net::{Ipv4Addr, SocketAddrV4, TcpStream},
    time::{Duration, Instant},
};

const MAX: usize = 16 << 20;
const FRAME: usize = 32768;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Direct,
    Account,
}

#[derive(Clone)]
pub struct Endpoint {
    pub address: SocketAddrV4,
    pub mode: Mode,
    key: [u8; 32],
}

fn invalid<T>(_: T) -> Error {
    ErrorKind::InvalidData.into()
}

impl Endpoint {
    pub fn new(address: SocketAddrV4, mode: Mode) -> Result<Self> {
        let mut key = [0; 32];
        getrandom::fill(&mut key).map_err(invalid)?;
        Ok(Self { address, mode, key })
    }
    pub fn encode(&self) -> String {
        let mode = if self.mode == Mode::Direct {
            "pair"
        } else {
            "account"
        };
        format!(
            "rm1/{mode}/{}/{}",
            self.address,
            URL_SAFE_NO_PAD.encode(self.key)
        )
    }
    pub fn parse(raw: &str) -> Result<Self> {
        if raw.len() > 128 {
            return Err(invalid(()));
        }
        let parts: Vec<_> = raw.trim().split('/').collect();
        let ["rm1", mode, addr, key] = parts.as_slice() else {
            return Err(invalid(()));
        };
        let mode = match *mode {
            "pair" => Mode::Direct,
            "account" => Mode::Account,
            _ => return Err(invalid(())),
        };
        let address: SocketAddrV4 = addr.parse().map_err(invalid)?;
        let ip = address.ip();
        if !(ip.is_private() || *ip == Ipv4Addr::LOCALHOST) || address.port() < 1024 {
            return Err(invalid(()));
        }
        let key = URL_SAFE_NO_PAD
            .decode(key)
            .map_err(invalid)?
            .try_into()
            .map_err(invalid)?;
        Ok(Self { address, mode, key })
    }
    pub fn connect(&self) -> Result<Channel> {
        let socket = TcpStream::connect_timeout(&self.address.into(), Duration::from_secs(4))?;
        self.handshake(socket, true)
    }
    pub fn accept(&self, socket: TcpStream) -> Result<Channel> {
        self.handshake(socket, false)
    }
    fn handshake(&self, mut stream: TcpStream, client: bool) -> Result<Channel> {
        let timeout = Some(Duration::from_secs(5));
        stream.set_read_timeout(timeout)?;
        stream.set_write_timeout(timeout)?;
        let builder = snow::Builder::new(
            "Noise_NNpsk0_25519_ChaChaPoly_BLAKE2s"
                .parse()
                .map_err(invalid)?,
        )
        .psk(0, &self.key)
        .map_err(invalid)?
        .prologue(match self.mode {
            Mode::Direct => b"rm1-pair",
            Mode::Account => b"rm1-account",
        })
        .map_err(invalid)?;
        let mut state = if client {
            builder.build_initiator()
        } else {
            builder.build_responder()
        }
        .map_err(invalid)?;
        let mut buffer = [0; 256];
        for write in [client, !client] {
            if write {
                let n = state.write_message(&[], &mut buffer).map_err(invalid)?;
                write_frame(&mut stream, &buffer[..n])?;
            } else {
                let packet = read_frame(&mut stream, &mut buffer)?;
                if state.read_message(packet, &mut [0; 256]).map_err(invalid)? != 0 {
                    return Err(invalid(()));
                }
            }
        }
        Ok(Channel {
            stream,
            noise: state.into_transport_mode().map_err(invalid)?,
            deadline: Instant::now() + Duration::from_secs(30),
        })
    }
}

fn write_frame(stream: &mut TcpStream, packet: &[u8]) -> Result<()> {
    stream.write_all(&(packet.len() as u16).to_be_bytes())?;
    stream.write_all(packet)
}
fn read_frame<'a>(stream: &mut TcpStream, buffer: &'a mut [u8]) -> Result<&'a [u8]> {
    let mut size = [0; 2];
    stream.read_exact(&mut size)?;
    let data = buffer
        .get_mut(..u16::from_be_bytes(size) as usize)
        .ok_or_else(|| invalid(()))?;
    stream.read_exact(data)?;
    Ok(data)
}

pub struct Channel {
    stream: TcpStream,
    noise: TransportState,
    deadline: Instant,
}
impl Channel {
    pub fn send(&mut self, data: &[u8]) -> Result<()> {
        if data.is_empty() || data.len() > MAX {
            return Err(invalid(()));
        }
        let mut buffer = vec![0; FRAME + 16];
        for part in
            std::iter::once((data.len() as u32).to_be_bytes().as_slice()).chain(data.chunks(FRAME))
        {
            if Instant::now() > self.deadline {
                return Err(ErrorKind::TimedOut.into());
            }
            let n = self
                .noise
                .write_message(part, &mut buffer)
                .map_err(invalid)?;
            write_frame(&mut self.stream, &buffer[..n])?;
        }
        Ok(())
    }
    pub fn receive(&mut self) -> Result<Vec<u8>> {
        let mut buffer = vec![0; FRAME + 16];
        let mut decoded = vec![0; FRAME + 16];
        let mut output = Vec::new();
        let mut remaining = 0;
        loop {
            if Instant::now() > self.deadline {
                return Err(ErrorKind::TimedOut.into());
            }
            let frame = read_frame(&mut self.stream, &mut buffer)?;
            let n = self
                .noise
                .read_message(frame, &mut decoded)
                .map_err(invalid)?;
            if remaining == 0 {
                remaining = u32::from_be_bytes(decoded[..n].try_into().map_err(invalid)?) as usize;
                if !(1..=MAX).contains(&remaining) {
                    return Err(invalid(()));
                }
            } else {
                if n != remaining.min(FRAME) {
                    return Err(invalid(()));
                }
                output.extend_from_slice(&decoded[..n]);
                remaining -= n;
                if remaining == 0 {
                    return Ok(output);
                }
            }
        }
    }
}
