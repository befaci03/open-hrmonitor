import { fromBase91, toBase91 } from "./protocol.js";

export interface Line {
  send(frame: Uint8Array): void;
  close(): void;
}

export interface Ears {
  opened(): void;
  heard(frame: Uint8Array): void;
  /** Called at most once. */
  closed(): void;
}

function readBase91(text: string): Uint8Array {
  try {
    return fromBase91(text);
  } catch {
    return new Uint8Array();
  }
}

export function overWebSocket(link: string, text: boolean, ears: Ears): Line {
  const url = new URL(link);
  if (text) url.searchParams.set("text", "");
  const socket = new WebSocket(url);
  socket.binaryType = "arraybuffer";
  socket.onopen = () => ears.opened();
  socket.onmessage = ({ data }) => ears.heard(typeof data === "string" ? readBase91(data) : new Uint8Array(data as ArrayBuffer));
  let isOver = false;
  const end = () => {
    if (isOver) return;
    isOver = true;
    ears.closed();
  };
  socket.onclose = end;
  return {
    send: (frame) => { if (socket.readyState === WebSocket.OPEN) socket.send(text ? toBase91(frame) : frame as Uint8Array<ArrayBuffer>); },
    // A dead line can take minutes to close, so do not wait for it.
    close: () => { socket.close(); end(); },
  };
}

export function overWebRtc(link: string, Peer: typeof RTCPeerConnection, ears: Ears): Line {
  const peer = new Peer();
  const channel = peer.createDataChannel("heart");
  channel.binaryType = "arraybuffer";
  const controller = new AbortController();
  let isOver = false;
  const end = () => {
    if (isOver) return;
    isOver = true;
    controller.abort();
    peer.close();
    ears.closed();
  };
  channel.onopen = () => ears.opened();
  channel.onmessage = ({ data }) => ears.heard(new Uint8Array(data as ArrayBuffer));
  channel.onclose = end;
  peer.onconnectionstatechange = () => { if (peer.connectionState === "failed") end(); };

  const connect = async () => {
    await peer.setLocalDescription(await peer.createOffer());
    // The server wants to hear about all addresses at once.
    await new Promise<void>((done) => {
      const check = () => { if (peer.iceGatheringState === "complete") done(); };
      peer.addEventListener("icegatheringstatechange", check);
      setTimeout(done, 2000);
      check();
    });
    const response = await fetch(link, { method: "POST", body: peer.localDescription!.sdp, signal: controller.signal });
    if (!response.ok) throw new Error(`The server answered with ${response.status}.`);
    await peer.setRemoteDescription({ type: "answer", sdp: await response.text() });
  };
  connect().catch(end);
  return {
    send: (frame) => { if (channel.readyState === "open") channel.send(frame as Uint8Array<ArrayBuffer>); },
    close: end,
  };
}
