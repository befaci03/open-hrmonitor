import asyncio
import json
import unittest
from dataclasses import asdict
from pathlib import Path

from websockets.asyncio.server import serve

from open_hrmonitor import PING, Decoder, HeartRate, Hello, Reading, encode_signal, from_base91, to_base91

VECTORS = json.loads((Path(__file__).parents[2] / "vectors.json").read_text(encoding="utf-8"))
FRAMES = [bytes.fromhex(one["hex"]) for one in VECTORS["to_app"]]


def expected(message: dict) -> dict:
    plain = {key: value for key, value in message.items() if key not in ("type", "zones")}
    if zones := message.get("zones"):
        parts = zip(zones["names"], zones["colors"], [0, *zones["limits"]])
        plain["max_hr"] = zones["max_hr"]
        plain["zones"] = tuple({"name": name, "color": color, "start": start} for name, color, start in parts)
    return plain


class Protocol(unittest.TestCase):
    def test_frames_mean_what_the_server_says(self) -> None:
        decoder = Decoder()
        kinds = {"error": "Problem"}
        for frame, one in zip(FRAMES, VECTORS["to_app"]):
            message = decoder.decode(frame)
            self.assertEqual(asdict(message), expected(one["message"]))
            kind = one["message"]["type"]
            self.assertEqual(type(message).__name__, kinds.get(kind, kind.title()))
            self.assertEqual((to_base91(frame), from_base91(one["base91"])), (one["base91"], frame))
            # Later versions may add something at the end.
            self.assertEqual(decoder.decode(frame + b"\x00\xff"), message)
        self.assertEqual([encode_signal("boo"), PING], [bytes.fromhex(one["hex"]) for one in VECTORS["from_app"]])

    def test_nonsense_is_skipped(self) -> None:
        decoder = Decoder()
        self.assertIsNone(decoder.decode(FRAMES[1]))
        decoder.decode(FRAMES[0])
        for frame in VECTORS["nonsense"]:
            self.assertIsNone(decoder.decode(bytes.fromhex(frame)))
        for bad in ("No spaces", "", "x" * 33):
            self.assertRaises(ValueError, encode_signal, bad)
        self.assertRaises(ValueError, from_base91, "'")


class Client(unittest.IsolatedAsyncioTestCase):
    async def test_a_broken_line_comes_back(self) -> None:
        heard = []

        async def visit(socket) -> None:
            await socket.send(FRAMES[0])
            await socket.send(FRAMES[1])
            heard.append(await socket.recv())

        async with serve(visit, "localhost", 0) as server:
            heart = HeartRate(f"ws://localhost:{server.sockets[0].getsockname()[1]}/")
            self.assertFalse(await heart.signal("boo"))
            seen = []
            async for message in heart:
                seen.append(type(message))
                if isinstance(message, Reading):
                    self.assertEqual(heart.reading, message)
                    self.assertTrue(await heart.signal("boo"))
                if len(seen) == 4:
                    await heart.close()
        self.assertEqual(seen, [Hello, Reading, Hello, Reading])
        self.assertEqual(heard, [encode_signal("boo")] * 2)
        self.assertFalse(heart.connected)
