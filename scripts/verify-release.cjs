const fs=require('node:fs')
const crypto=require('node:crypto')
function verify(manifest,version,bytes,key){
  const digest=crypto.createHash('sha256').update(bytes).digest('hex')
  return manifest.version===version && manifest.digest===digest &&
    crypto.verify(null,Buffer.from(version+':'+digest),key,Buffer.from(manifest.signature,'base64'))
}
module.exports=verify
if(require.main===module){
  const manifest=JSON.parse(fs.readFileSync(process.argv[2],'utf8'))
  if(!verify(manifest,require('../package.json').version,fs.readFileSync(process.argv[3]),fs.readFileSync('public.pem')))throw Error('Release signature or digest mismatch')
}
