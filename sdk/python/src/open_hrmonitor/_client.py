from __future__ import annotations

import asyncio
import random
from collections.abc import AsyncIterator

from websockets.asyncio.client import ClientConnection, connect
from websockets.exceptions import ConnectionClosed, InvalidHandshake, InvalidMessage

from .protocol import Decoder, Idle, Message, Pong, Reading, encode_signal, from_base91, to_base91

_FIRST_PAUSE = 0.5
_LONGEST_PAUSE = 30.0


class HeartRate:
    """Follows a heart rate, and connects again whenever the line breaks.

    ``link`` is what the dashboard shows for an integration with the SDK protocol::

        async for message in HeartRate(link):
            if isinstance(message, Reading):
                print(message.bpm)

    ``text`` sends text instead of binary, for proxies and the like that only let text through.
    """

    def __init__(self, link: str, *, text: bool = False) -> None:
        if not link.startswith(("ws://", "wss://")):
            raise ValueError("Use the link of an integration with the SDK protocol for WebSockets.")
        self._link = link + ("&" if "?" in link else "?") + "text" if text else link
        self._text = text
        self._socket: ClientConnection | None = None
        self._closed = asyncio.Event()
        self.reading: Reading | None = None
        """The latest reading, or nothing while nobody is measuring."""

    @property
    def connected(self) -> bool:
        return self._socket is not None

    async def signal(self, name: str) -> bool:
        """Start the automations that wait for this signal. Returns False when there is no connection."""
        frame = encode_signal(name)
        if self._socket is None:
            return False
        try:
            await self._socket.send(to_base91(frame) if self._text else frame)
        except ConnectionClosed:
            return False
        return True

    async def close(self) -> None:
        """Leave for good, which also ends the loop over the messages."""
        self._closed.set()
        if self._socket is not None:
            await self._socket.close()

    async def __aiter__(self) -> AsyncIterator[Message]:
        pause = _FIRST_PAUSE
        while not self._closed.is_set():
            try:
                async with connect(self._link, ping_interval=15, ping_timeout=25, close_timeout=2) as socket:
                    self._socket = socket
                    decoder = Decoder()
                    async for data in socket:
                        # Only now: a server that hangs up right away should not be asked all the time.
                        pause = _FIRST_PAUSE
                        message = self._read(decoder, data)
                        if message is None or isinstance(message, Pong):
                            continue
                        if isinstance(message, Reading):
                            self.reading = message
                        elif isinstance(message, Idle):
                            self.reading = None
                        yield message
            except (OSError, TimeoutError, ConnectionClosed, InvalidHandshake, InvalidMessage):
                pass
            finally:
                self._socket = None
                self.reading = None
            # Spread out, so that many apps do not come back in the same moment.
            try:
                await asyncio.wait_for(self._closed.wait(), pause * random.uniform(0.75, 1.25))
            except asyncio.TimeoutError:
                pause = min(pause * 2, _LONGEST_PAUSE)

    @staticmethod
    def _read(decoder: Decoder, data: str | bytes) -> Message | None:
        if isinstance(data, bytes):
            return decoder.decode(data)
        try:
            return decoder.decode(from_base91(data))
        except ValueError:
            return None
