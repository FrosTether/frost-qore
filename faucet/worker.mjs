const html = `<!doctype html><html lang=en><meta charset=utf-8>
<meta name=viewport content="width=device-width,initial-scale=1">
<title>QOIN faucet · Finux</title>
<style>
body{margin:0;background:#060a10;color:#f3f8ff;font:18px/1.55 system-ui;display:grid;min-height:100svh;place-items:center}
main{width:min(88vw,680px);padding:3em 0}header,small{display:flex;align-items:center;justify-content:space-between;color:#9cabbe;font:600 13px monospace;letter-spacing:.12em}
b{color:#3de7fa}svg{width:100%;height:132px;margin:3em 0 0}h1{font-size:clamp(46px,10vw,86px);letter-spacing:-.07em;line-height:1;margin:.35em 0}
p{max-width:52ch;color:#c9d5e4}section{border-block:1px solid #293340;padding:1.4em 0;margin:2em 0}strong{color:#ffc178}
footer{font-size:15px;color:#9cabbe}
</style><main><header><b>FINUX / QOIN</b> FREE.FINUX.TECH</header>
<svg viewBox="0 0 600 120" aria-hidden="true" fill="none" stroke="#3de7fa">${Array.from({length:19},(_,i)=>'<path opacity="'+(.25+i/28)+'" d="M0 60 Q100 '+i*5+' 160 60 T300 60 Q355 '+(200-i*13)+' 410 60 T600 60"/>').join('')}</svg>
<h1>QOIN faucet</h1><section><strong>Claims are closed</strong><p>Once the network is verified and the faucet is funded, visitors will be able to request a small transfer of donated QOIN. No coins are being distributed today.</p></section>
<footer>Keep your wallet private. This faucet will never ask for a backup, passphrase, private key or payment. Running a node gives no priority or reward.</footer></main></html>`;

export default {
  fetch(request) {
    const path = new URL(request.url).pathname;
    const headers = {"Cache-Control":"no-store","Content-Security-Policy":"default-src 'none'; style-src 'unsafe-inline'; frame-ancestors 'none'; form-action 'none'","Referrer-Policy":"no-referrer"};
    if (path === "/api/claim" || request.method === "POST")
      return Response.json({open:false, reason:"Claims closed"}, {status:503, headers});
    if (path === "/api/status") return Response.json({open:false}, {headers});
    if (path !== "/") return new Response("Not found",{status:404,headers});
    return new Response(request.method === "HEAD" ? null : html, {headers:{...headers,"Content-Type":"text/html; charset=utf-8"}});
  }
};
