"""Private authenticated single-replica HTTP gateway for generated graphs."""
import hmac,signal
from http.server import BaseHTTPRequestHandler,HTTPServer

def gateway(root,manifest,data,release_id,token_path,port=8080,bind="0.0.0.0",stop_event=None,on_ready=None):
    # The mounted Secret is read only at startup. Never log credentials.
    with token_path.open("rb") as f:token=f.read(130)
    if not re.fullmatch(rb"[A-Za-z0-9_-]{32,128}\n?",token):
        raise ValueError("invalid gateway token")
    token=token.strip()
    waves,roots,sinks=validate_manifest(manifest)
    with ExitStack() as stack:
        ports,processes=start_services(root,manifest,data,stack,environment())
        health(ports,processes)
        class Handler(BaseHTTPRequestHandler):
            def setup(self):
                super().setup();self.connection.settimeout(10)
            def log_message(self,*args):pass
            def reply(self,status,value):
                body=canonical(value)
                self.send_response(status)
                self.send_header("Content-Type","application/json")
                self.send_header("Cache-Control","no-store")
                self.send_header("X-Content-Type-Options","nosniff")
                self.send_header("Content-Length",str(len(body)))
                self.end_headers();self.wfile.write(body)
            def do_GET(self):
                if self.path!="/health":return self.reply(404,{"error":"not found"})
                try:
                    count=health(ports,processes)
                    return self.reply(200,{"status":"ok","release":release_id,"healthy_services":count})
                except Exception:
                    return self.reply(503,{"status":"unhealthy"})
            def do_POST(self):
                if self.path!="/execute":return self.reply(404,{"error":"not found"})
                headers=self.headers.get_all("Authorization") or []
                if len(headers)!=1 or not hmac.compare_digest(headers[0].encode("utf-8"),b"Bearer "+token):
                    return self.reply(401,{"error":"unauthorized"})
                if self.headers.get("Transfer-Encoding") or self.headers.get_content_type()!="application/json":
                    return self.reply(415,{"error":"expected JSON"})
                try:
                    lengths=self.headers.get_all("Content-Length") or []
                    if len(lengths)!=1 or not 0<int(lengths[0])<=65536:raise ValueError("invalid length")
                    request=load(self.rfile.read(int(lengths[0])))
                    if type(request) is not dict:raise ValueError("request object required")
                except (ValueError,UnicodeError,TimeoutError):
                    return self.reply(400,{"error":"invalid request"})
                # Serialize mutations. Never automatically retry a partially
                # completed request or expose verifier errors to clients.
                try:
                    health(ports,processes)
                    result=execute_requests(root,[request],waves,roots,sinks,ports)
                except Exception:
                    return self.reply(503,{"error":"execution failed; outcome may be partial"})
                return self.reply(200,result["responses"][0])
        with HTTPServer((bind,port),Handler) as server:
            if on_ready:on_ready(server.server_port)
            else:emit({"gateway_ready":True,"release":release_id,"port":server.server_port})
            if stop_event is None:
                signal.signal(signal.SIGTERM,lambda *_: (_ for _ in ()).throw(SystemExit(0)))
                server.serve_forever(poll_interval=0.25)
            else:
                server.timeout=0.2
                while not stop_event.is_set():server.handle_request()
