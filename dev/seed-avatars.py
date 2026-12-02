# Pictures for the room list: the seed room's avatar, Maths' and the
# Assembly Hall's, and amy's and ben's (direct chats show the other person's).
# Usage: python3 -I dev/seed-avatars.py target/dev/seed.json
import json, struct, sys, urllib.error, urllib.parse, urllib.request, zlib

HS = "http://127.0.0.1:16167"
seed = json.load(open(sys.argv[1]))


def call(token, method, path, body=None, raw=None, kind="application/json"):
    data = raw if raw is not None else (None if body is None else json.dumps(body).encode())
    req = urllib.request.Request(HS + path, method=method, data=data)
    req.add_header("Authorization", "Bearer " + token)
    req.add_header("Content-Type", kind)
    return json.loads(urllib.request.urlopen(req, timeout=20).read() or b"{}")


def png(top, bottom, size=128):
    """A square PNG: a gradient from `top` to `bottom` with a light disc."""
    rows = []
    for y in range(size):
        t = y / (size - 1)
        base = [round(a * (1 - t) + b * t) for a, b in zip(top, bottom)]
        row = bytearray([0])
        for x in range(size):
            dx, dy = x - size * 0.62, y - size * 0.38
            light = dx * dx + dy * dy < (size * 0.22) ** 2
            row += bytes(min(255, c + 70) if light else c for c in base)
        rows.append(bytes(row))

    def chunk(kind, data):
        body = kind + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body))

    header = struct.pack(">IIBBBBB", size, size, 8, 2, 0, 0, 0)
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header)
            + chunk(b"IDAT", zlib.compress(b"".join(rows))) + chunk(b"IEND", b""))


def upload(token, picture):
    return call(token, "POST", "/_matrix/media/v3/upload?filename=avatar.png",
                raw=picture, kind="image/png")["content_uri"]


def room_avatar(token, room, picture):
    """Set by whoever may: the seed room was made by one of the others."""
    path = f"/_matrix/client/v3/rooms/{urllib.parse.quote(room)}/state/m.room.avatar"
    url = upload(token, picture)
    for who in [token, *seed["users"].values()]:
        try:
            return call(who, "PUT", path, {"url": url})
        except urllib.error.HTTPError as error:
            if error.code != 403:
                raise
    raise SystemExit(f"nobody may change the picture of {room}")


tester = seed["users"]["tester"]
room_avatar(tester, seed["room_id"], png((242, 140, 60), (200, 60, 90)))

# Two more rooms by name (dev/seed-space.py makes them).
colours = {"Maths": ((70, 120, 220), (40, 60, 140)),
           "Assembly Hall": ((60, 170, 120), (20, 90, 80))}
joined = call(tester, "GET", "/_matrix/client/v3/joined_rooms")["joined_rooms"]
named = 0
for room in joined:
    try:
        name = call(tester, "GET", f"/_matrix/client/v3/rooms/{urllib.parse.quote(room)}/state/m.room.name/")
    except urllib.error.HTTPError:
        continue
    if name.get("name") in colours:
        room_avatar(tester, room, png(*colours[name["name"]]))
        named += 1

for name, (top, bottom) in {"amy": ((150, 90, 220), (80, 40, 160)),
                            "ben": ((230, 190, 60), (190, 110, 30))}.items():
    token = seed["users"][name]
    me = call(token, "GET", "/_matrix/client/v3/account/whoami")["user_id"]
    path = f"/_matrix/client/v3/profile/{urllib.parse.quote(me)}/avatar_url"
    call(token, "PUT", path, {"avatar_url": upload(token, png(top, bottom))})
print(f"ok: the seed room, {named} more rooms, amy and ben")
