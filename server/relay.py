"""Party relay of Tarkov's Secretary. Python 3.8+, standard library only.

Players of one group send their party code here and read the codes of the others.
Nothing is written to disk; a member that stops sending disappears after TTL seconds.

    python3 relay.py [--host 0.0.0.0] [--port 8787]

Requests:
    PUT    /v1/g/<group>/<member>   body: the member's party code (text)   -> 204
    GET    /v1/g/<group>            -> one line per member: member<TAB>age in seconds<TAB>code
    DELETE /v1/g/<group>/<member>   -> 204
    GET    /                        -> a line of text, to check that the relay answers

<group> and <member> are 16-64 characters of A-Z a-z 0-9 _ -. The group id is the only secret:
whoever knows it can read and write the group, so it must be long and random.
"""
import argparse
import re
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

TTL = 6 * 3600          # a member is forgotten this long after the last PUT
MEMBERS_MAX = 5         # the player and four party members
BODY_MAX = 8192         # a code of 250 quests is about 5.4 KB
GROUPS_MAX = 20000
PER_MINUTE = 120        # requests from one address
ID = r'[A-Za-z0-9_-]{16,64}'
GROUP = re.compile(rf'^/v1/g/({ID})$')
MEMBER = re.compile(rf'^/v1/g/({ID})/({ID})$')
CODE = re.compile(r'^TS1-[A-Za-z0-9_-]{8,8000}$')

lock = threading.Lock()
groups = {}             # group -> {member: (time, code)}
hits = {}               # address -> [window start, count]


def sweep(now):
    for group in [g for g, members in groups.items() if all(now - at > TTL for at, _ in members.values())]:
        del groups[group]
    for members in groups.values():
        for member in [m for m, (at, _) in members.items() if now - at > TTL]:
            del members[member]
    for address in [a for a, (start, _) in hits.items() if now - start > 60]:
        del hits[address]


class Relay(BaseHTTPRequestHandler):
    server_version = 'ts-relay/1'
    protocol_version = 'HTTP/1.0'
    timeout = 10

    def log_message(self, *args):
        pass

    def reply(self, status, text=''):
        body = text.encode()
        self.send_response(status)
        self.send_header('Content-Type', 'text/plain; charset=utf-8')
        self.send_header('Content-Length', str(len(body)))
        self.send_header('Cache-Control', 'no-store')
        self.end_headers()
        self.wfile.write(body)

    def allowed(self):
        now = time.time()
        with lock:
            window = hits.setdefault(self.client_address[0], [now, 0])
            if now - window[0] > 60:
                window[:] = [now, 0]
            window[1] += 1
            if len(hits) > 50000:
                sweep(now)
            ok = window[1] <= PER_MINUTE
        if not ok:
            self.reply(429, 'too many requests\n')
        return ok

    def do_GET(self):
        if not self.allowed():
            return
        if self.path == '/':
            return self.reply(200, 'tarkovs-secretary relay 1\n')
        found = GROUP.match(self.path)
        if not found:
            return self.reply(404, 'not found\n')
        now = time.time()
        with lock:
            members = groups.get(found.group(1), {})
            lines = [f'{member}\t{int(now - at)}\t{code}\n' for member, (at, code) in members.items() if now - at <= TTL]
        self.reply(200, ''.join(lines))

    def do_PUT(self):
        if not self.allowed():
            return
        found = MEMBER.match(self.path)
        if not found:
            return self.reply(404, 'not found\n')
        try:
            size = int(self.headers.get('Content-Length', ''))
        except ValueError:
            return self.reply(411, 'length required\n')
        if not 0 < size <= BODY_MAX:
            return self.reply(413, 'too large\n')
        code = self.rfile.read(size).decode('ascii', 'replace').strip()
        if not CODE.match(code):
            return self.reply(400, 'not a party code\n')
        group, member = found.groups()
        now = time.time()
        with lock:
            if group not in groups and len(groups) >= GROUPS_MAX:
                sweep(now)
                if len(groups) >= GROUPS_MAX:
                    return self.reply(503, 'relay is full\n')
            members = groups.setdefault(group, {})
            for old in [m for m, (at, _) in members.items() if now - at > TTL]:
                del members[old]
            if member not in members and len(members) >= MEMBERS_MAX:
                return self.reply(409, 'group is full\n')
            members[member] = (now, code)
        self.reply(204)

    def do_DELETE(self):
        if not self.allowed():
            return
        found = MEMBER.match(self.path)
        if not found:
            return self.reply(404, 'not found\n')
        group, member = found.groups()
        with lock:
            members = groups.get(group, {})
            members.pop(member, None)
            if not members:
                groups.pop(group, None)
        self.reply(204)


def main():
    parser = argparse.ArgumentParser(description="Party relay of Tarkov's Secretary")
    parser.add_argument('--host', default='0.0.0.0')
    parser.add_argument('--port', type=int, default=8787)
    args = parser.parse_args()
    server = ThreadingHTTPServer((args.host, args.port), Relay)
    server.daemon_threads = True
    print(f'relay listens on {args.host}:{args.port}', flush=True)
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        pass


if __name__ == '__main__':
    main()
