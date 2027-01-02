const {execFileSync} = require('node:child_process')
const fs = require('node:fs')
const files = execFileSync('git',['ls-files','-z'],{encoding:'utf8'}).split('\0').filter(Boolean)
for(const name of files){
  if (/(^|\/)private[^/]*\.pem$|\.(key|pfx|p12|jks)$/i.test(name)) throw Error('Private key filename: '+name)
  if(!fs.statSync(name).isFile())continue
  const text=fs.readFileSync(name,'utf8')
  if(/-----BEGIN (?:[A-Z0-9 ]+ )?PRIVATE KEY-----/.test(text)) throw Error('Private key material: '+name)
  if(!/^(src|scripts|engine\/(native|controller\/src))\//.test(name))continue
  const code=text.replace(/\r/g,'')
    .replace(/#\[cfg\(test\)\]\s*mod tests\s*\{[\s\S]*$/,'')
    .replace(/if cfg!\(feature = "vault-fixture"\) \{\s*"Cirrio · VaultFixture"\s*\}/g,'')
  if(name.startsWith('src/') && /VaultFixture|login-[ab]\.test/.test(code)) throw Error('Test fixture: '+name)
  if(/(?:--|["'])(no-sandbox|disable-gpu-sandbox|single-process|disable-web-security|disable-site-isolation-trials|ignore-certificate-errors|remote-debugging-(port|pipe))\b/.test(code)) throw Error('Unsafe switch: '+name)
}
