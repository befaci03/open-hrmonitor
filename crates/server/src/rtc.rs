//! Just enough WebRTC to put readings on data channels: no video, no audio, no servers in between.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Instant;

use serde_json::Value;
use str0m::change::SdpOffer;
use str0m::channel::ChannelId;
use str0m::net::{Protocol, Receive};
use str0m::{Candidate, Event, IceConnectionState, Input, Output, Rtc, RtcConfig, RtcError};
use tokio::net::UdpSocket;
use tokio::sync::mpsc;
use tokio::time::{Duration, sleep_until, timeout};

use crate::network::reachable_addresses;
use crate::packed;

const MAX_OFFER: usize = 20_000;
const MAX_CHANNELS: usize = 8;
/// No packet of a data channel is larger.
const PACKET: usize = 2000;
const CONNECT_WITHIN: Duration = Duration::from_secs(20);

/// How messages look on the way.
#[derive(Clone, Copy)]
pub struct Wire {
    is_binary: bool,
    encode: fn(&Value) -> Option<Vec<u8>>,
    decode: fn(&[u8]) -> Option<Value>,
}

pub const JSON: Wire = Wire {
    is_binary: false,
    encode: |message| Some(message.to_string().into_bytes()),
    decode: |bytes| serde_json::from_slice(bytes).ok(),
};
pub const PACKED: Wire = Wire { is_binary: true, encode: packed::pack, decode: packed::unpack };

struct Peer {
    rtc: Rtc,
    wire: Wire,
    sockets: Vec<Arc<UdpSocket>>,
    packets: mpsc::Receiver<(SocketAddr, SocketAddr, Vec<u8>)>,
    channels: Vec<ChannelId>,
    /// Readings from before the first channel opened.
    waiting: Vec<Value>,
}

/// Answer an offer and carry messages between the app and us until it leaves.
pub async fn accept(
    offer: &str,
    listen: SocketAddr,
    wire: Wire,
    outgoing: mpsc::Receiver<Value>,
    incoming: mpsc::Sender<Value>,
) -> Result<String, &'static str> {
    const BAD_OFFER: &str = "That is not a WebRTC offer with a data channel.";
    if offer.len() > MAX_OFFER {
        return Err(BAD_OFFER);
    }
    let offer = SdpOffer::from_sdp_string(offer).map_err(|_| BAD_OFFER)?;
    let mut rtc = RtcConfig::new()
        .set_crypto_provider(Arc::new(str0m::crypto::from_feature_flags()))
        .set_ice_lite(true)
        .build(Instant::now());

    // Reachable from wherever the server itself is, and from nowhere else.
    let nearby = reachable_addresses(listen).into_iter().map(|address| address.ip());
    let addresses = nearby.chain([IpAddr::V4(Ipv4Addr::LOCALHOST)]);
    let (sender, packets) = mpsc::channel(256);
    let mut sockets = Vec::new();
    for address in addresses {
        let Ok(socket) = UdpSocket::bind((address, 0)).await else { continue };
        let Ok(local) = socket.local_addr() else { continue };
        let Ok(candidate) = Candidate::host(local, "udp") else { continue };
        rtc.add_local_candidate(candidate);
        let socket = Arc::new(socket);
        sockets.push(socket.clone());
        let sender = sender.clone();
        tokio::spawn(async move {
            let mut buffer = vec![0; PACKET];
            loop {
                tokio::select! {
                    received = socket.recv_from(&mut buffer) => {
                        // Windows reports it here when an earlier packet did not arrive.
                        let Ok((size, source)) = received else { continue };
                        if sender.send((source, local, buffer[..size].to_vec())).await.is_err() {
                            return;
                        }
                    }
                    () = sender.closed() => return,
                }
            }
        });
    }
    if sockets.is_empty() {
        return Err("This computer has no network address to offer.");
    }
    let answer = rtc.sdp_api().accept_offer(offer).map_err(|_| BAD_OFFER)?.to_sdp_string();
    let peer = Peer { rtc, wire, sockets, packets, channels: Vec::new(), waiting: Vec::new() };
    tokio::spawn(async move {
        if let Err(error) = peer.run(outgoing, incoming).await {
            tracing::debug!("a WebRTC connection ended: {error}");
        }
    });
    Ok(answer)
}

impl Peer {
    async fn run(mut self, mut outgoing: mpsc::Receiver<Value>, incoming: mpsc::Sender<Value>) -> Result<(), RtcError> {
        let deadline = tokio::time::Instant::now() + CONNECT_WITHIN;
        let mut is_connected = false;
        while self.rtc.is_alive() {
            let until = loop {
                match self.rtc.poll_output()? {
                    Output::Timeout(until) => break until,
                    Output::Transmit(packet) => {
                        let from = |socket: &&Arc<UdpSocket>| socket.local_addr().is_ok_and(|at| at == packet.source);
                        if let Some(socket) = self.sockets.iter().find(from) {
                            // Lost packets are sent again, so there is nothing to do about errors.
                            let send = socket.send_to(&packet.contents, packet.destination);
                            let _ = timeout(Duration::from_millis(100), send).await;
                        }
                    }
                    Output::Event(Event::ChannelOpen(id, _)) if self.channels.len() < MAX_CHANNELS => {
                        self.channels.push(id);
                        for message in std::mem::take(&mut self.waiting) {
                            self.send(&message);
                        }
                    }
                    Output::Event(Event::ChannelData(data)) => {
                        let message = (self.wire.decode)(&data.data).unwrap_or_default();
                        if incoming.try_send(message).is_err() {
                            return Ok(());
                        }
                    }
                    Output::Event(Event::ChannelClose(id)) => self.channels.retain(|open| *open != id),
                    Output::Event(Event::Connected) => is_connected = true,
                    Output::Event(Event::IceConnectionStateChange(IceConnectionState::Disconnected)) => return Ok(()),
                    Output::Event(_) => {}
                }
            };
            tokio::select! {
                packet = self.packets.recv() => {
                    let Some((source, destination, bytes)) = packet else { return Ok(()) };
                    // Anybody can send us packets, so whatever makes no sense is skipped.
                    let Ok(contents) = bytes.as_slice().try_into() else { continue };
                    let received = Receive { proto: Protocol::Udp, source, destination, contents };
                    let input = Input::Receive(Instant::now(), received);
                    if self.rtc.accepts(&input) {
                        self.rtc.handle_input(input)?;
                    }
                }
                message = outgoing.recv() => match message {
                    Some(message) if self.channels.is_empty() => {
                        self.waiting.push(message);
                        // The greeting and the latest reading are all that matters.
                        if self.waiting.len() > 2 {
                            self.waiting.remove(1);
                        }
                    }
                    Some(message) => self.send(&message),
                    None => return Ok(()),
                },
                () = sleep_until(until.into()) => self.rtc.handle_input(Input::Timeout(Instant::now()))?,
                () = sleep_until(deadline), if !is_connected => return Ok(()),
            }
        }
        Ok(())
    }

    fn send(&mut self, message: &Value) {
        let Some(bytes) = (self.wire.encode)(message) else { return };
        for id in &self.channels {
            if let Some(mut channel) = self.rtc.channel(*id) {
                let _ = channel.write(self.wire.is_binary, &bytes);
            }
        }
    }
}
