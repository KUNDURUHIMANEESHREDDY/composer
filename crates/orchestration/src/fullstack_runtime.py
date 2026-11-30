# Fixed loopback-only runtime for Composer's generated scalar applications.
# No production credentials, arbitrary SQL, user-provided code or external network.
import argparse
import json
import sqlite3
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path

MAX_SAFE = 9007199254740991

def unique_object(pairs):
    out = {}
    for key, value in pairs:
        if key in out:
            raise ValueError("duplicate field")
        out[key] = value
    return out

def valid(value, kind):
    return ((kind == "i64" and type(value) is int and -MAX_SAFE <= value <= MAX_SAFE)
            or (kind == "bool" and type(value) is bool)
            or (kind == "String" and type(value) is str and len(value.encode("utf-8")) <= 256))

def validate(obj, fields):
    if type(obj) is not dict or set(obj) != {f["name"] for f in fields}:
        raise ValueError("invalid fields")
    if not all(valid(obj[f["name"]], f["ty"]) for f in fields):
        raise ValueError("invalid field value")

def ident(name):
    # Only compiler-validated schema names reach SQL identifiers.
    if not name or not name.isascii() or not name[0].islower() or not all(c.islower() or c.isdigit() or c == "_" for c in name):
        raise ValueError("invalid identifier")
    return '"' + name + '"'

def catalog(db):
    table_list = db.execute("PRAGMA main.table_list").fetchall()
    tables = {r[1]: (r[2], r[5]) for r in table_list if not r[1].startswith("sqlite_")}
    if tables != {"application_state": ("table", 1)}:
        raise ValueError("unexpected database tables or strictness")
    cols = db.execute("PRAGMA main.table_xinfo('application_state')").fetchall()
    expected = CONFIG["schema"]["tables"]["application_state"]
    types = {"integer":"INTEGER", "boolean":"INTEGER", "text":"TEXT"}
    observed = {r[1]: (r[2], r[3], r[5], r[6]) for r in cols}
    wanted = {n:(types[c["kind"]],1,1 if n == "composer_id" else 0,0)
              for n,c in expected["columns"].items()}
    if observed != wanted:
        raise ValueError("database catalog drift")

def read_state(db):
    names = [f["name"] for f in CONFIG["fields"]]
    rows = db.execute("SELECT composer_id," + ",".join(map(ident,names)) + " FROM application_state").fetchall()
    if len(rows) != 1 or rows[0][0] != 1:
        raise ValueError("unexpected singleton state")
    state = dict(zip(names, rows[0][1:]))
    for f in CONFIG["fields"]:
        if f["ty"] == "bool":
            if state[f["name"]] not in (0,1):
                raise ValueError("invalid stored boolean")
            state[f["name"]] = bool(state[f["name"]])
    validate(state, CONFIG["fields"])
    return state

def initialize(path):
    new = not path.exists()
    with sqlite3.connect(path, timeout=5) as db:
        if new:
            db.executescript(CONFIG["ddl"])
            names = list(CONFIG["initial"])
            db.execute("INSERT INTO application_state(composer_id," + ",".join(map(ident,names)) +
                       ") VALUES (" + ",".join("?" for _ in range(len(names)+1)) + ")",
                       [1] + [CONFIG["initial"][n] for n in names])
        catalog(db)
        read_state(db)

class Handler(BaseHTTPRequestHandler):
    def setup(self):
        super().setup()
        self.connection.settimeout(5)
    def log_message(self,*args):
        pass
    def reply(self,status,value):
        body=json.dumps(value,ensure_ascii=True,separators=(",",":")).encode()
        self.send_response(status)
        self.send_header("Content-Type","application/json")
        self.send_header("Cache-Control","no-store")
        self.send_header("Content-Length",str(len(body)))
        self.end_headers()
        self.wfile.write(body)
    def do_POST(self):
        origin = "http://127.0.0.1:" + str(self.server.server_port)
        if self.headers.get("Host") != origin[7:] or self.headers.get("Origin") not in (None,origin):
            return self.reply(403,{"error":"origin rejected"})
        route=CONFIG["routes"].get(self.path)
        if route is None:
            return self.reply(404,{"error":"unknown route"})
        if self.headers.get("Transfer-Encoding") or self.headers.get_content_type() != "application/json":
            return self.reply(415,{"error":"expected JSON"})
        try:
            lengths=self.headers.get_all("Content-Length") or []
            if len(lengths)!=1 or not 0<int(lengths[0])<=65536:
                raise ValueError("invalid length")
            raw=self.rfile.read(int(lengths[0]))
            op=json.loads(raw,object_pairs_hook=unique_object)
            validate(op,route["fields"])
            with sqlite3.connect(self.server.database,timeout=5) as db:
                db.execute("BEGIN IMMEDIATE")
                state=read_state(db)
                output=HANDLERS[route["index"]]({"state":state,"operation":op})
                next_state=output["state"]
                validate(next_state,CONFIG["fields"])
                if not valid(output["result"],route["result_type"]):
                    raise ValueError("invalid result")
                names=list(next_state)
                cursor=db.execute("UPDATE application_state SET " + ",".join(ident(n)+"=?" for n in names) +
                                  " WHERE composer_id=1",[next_state[n] for n in names])
                if cursor.rowcount!=1:
                    raise ValueError("invalid update")
                result={**next_state,"result":output["result"]}
            return self.reply(200,result)
        except (ValueError,ArithmeticError,UnicodeError):
            return self.reply(400,{"error":"operation rejected"})
        except sqlite3.Error:
            return self.reply(500,{"error":"database error"})

def main():
    parser=argparse.ArgumentParser()
    parser.add_argument("--database",type=Path,required=True)
    parser.add_argument("--port",type=int,default=0)
    args=parser.parse_args()
    initialize(args.database)
    with HTTPServer(("127.0.0.1",args.port),Handler) as server:
        server.database=args.database
        print(server.server_port,flush=True)
        server.serve_forever()
