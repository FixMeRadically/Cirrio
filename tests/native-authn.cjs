// Single-use loopback relying party for the separate Chromium test binary.
const crypto = require('node:crypto')
const fs = require('node:fs')
const path = require('node:path')
const hash = data => crypto.createHash('sha256').update(data).digest()
const bytes = encoded => Buffer.from(encoded, 'base64url')
module.exports = root => {
  const registration = crypto.randomBytes(32)
  const login = crypto.randomBytes(32)
  let verified = false
  return async (req, res) => {
    const origin = 'https://localhost:' + req.socket.localPort
    res.setHeader('Cache-Control', 'no-store')
    if (req.headers.host !== new URL(origin).host || verified) {
      res.writeHead(403).end()
      return
    }
    if (req.url === '/authn' && req.method === 'GET') {
      res.setHeader('Content-Type','text/html')
      return res.end(`<!doctype html><title>Focus</title><button>Authenticate</button><script>
        const encode = b => btoa(String.fromCharCode(...new Uint8Array(b)))
        async function run(){
          if(!document.hasFocus()) return setTimeout(run,100)
          let phase='Create'
          try {
            document.title=phase
            const credential=await navigator.credentials.create({publicKey:{
              challenge:new Uint8Array([${registration.join(',')}]),
              rp:{name:'Cirrio fixture',id:'localhost'},
              user:{id:new Uint8Array([1,2,3]),name:'synthetic',displayName:'Synthetic'},
              pubKeyCredParams:[{type:'public-key',alg:-7},{type:'public-key',alg:-257}],
              authenticatorSelection:{residentKey:'required',userVerification:'required'},timeout:20000
            }})
            phase=document.title='Get'
            const assertion=await navigator.credentials.get({publicKey:{
              challenge:new Uint8Array([${login.join(',')}]),rpId:'localhost',
              userVerification:'required',timeout:20000
            }})
            if(assertion.id!==credential.id) throw Error()
            const r=assertion.response
            const reply=await fetch('/verify',{method:'POST',body:JSON.stringify({
              key:encode(credential.response.getPublicKey()),
              create:encode(credential.response.clientDataJSON), get:encode(r.clientDataJSON),
              data:encode(r.authenticatorData), signature:encode(r.signature), user:encode(r.userHandle)
            })})
            document.title=await reply.text()
          } catch(e) { document.title=phase+' '+e.name }
        }
        run()
      </script>`)
    }
    if(req.url!=='/verify'||req.method!=='POST'||req.headers.origin!==origin) return res.writeHead(404).end()
    try {
      let raw=''
      for await (const part of req) {
        raw+=part
        if(raw.length>32768) throw Error()
      }
      const message=JSON.parse(raw)
      for(const [type,nonce] of [['create',registration],['get',login]]) {
        const client=JSON.parse(bytes(message[type]))
        if(client.type!=='webauthn.'+type||client.origin!==origin||client.crossOrigin||
           client.challenge!==nonce.toString('base64url')) throw Error()
      }
      const data=bytes(message.data)
      const key=crypto.createPublicKey({key:bytes(message.key),format:'der',type:'spki'})
      if(!bytes(message.user).equals(Buffer.from([1,2,3]))||data.length<37||
         !data.subarray(0,32).equals(hash('localhost'))||(data[32]&5)!==5||
         !crypto.verify('sha256',Buffer.concat([data,hash(bytes(message.get))]),key,bytes(message.signature))) throw Error()
      verified=true
      fs.writeFileSync(path.join(root,'verified'),'ok')
      res.end('Verified')
    } catch { res.writeHead(400).end('Invalid') }
  }
}
