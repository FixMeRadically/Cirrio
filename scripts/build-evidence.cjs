// Read the locked inputs and the actual staged payload. Do not copy environment variables.
const {execFileSync}=require('node:child_process')
const fs=require('node:fs')
const crypto=require('node:crypto')
const path=require('node:path')
const run=(exe,...args)=>execFileSync(exe,args,{encoding:'utf8',maxBuffer:32*1024*1024}).trim()
const hash=name=>crypto.createHash('sha256').update(fs.readFileSync(name)).digest('hex')
const version=require('../package.json').version
if(!/^\d+\.\d+\.\d+$/.test(version))throw Error('version')
const installer='Cirrio-'+version+'-offline.exe'
const script=fs.readFileSync('scripts/build.ps1','utf8')
const [,archive,cef,chromium]=script.match(/(cef_binary_([^_]+?)\+chromium-([\d.]+)_windows64_minimal.tar.bz2)/)
const expected=script.match(/Get-FileHash -LiteralPath \$archive\).Hash -ne '([A-F0-9]{64})'/)[1].toLowerCase()
const dir='target/release/build'
const input=fs.readdirSync(dir,{recursive:true}).find(p=>path.basename(p)===archive)
if(!input||hash(path.join(dir,input))!==expected)throw Error('CEF input mismatch')
const nsis=require('../dist/nsis.json')
const packages=fs.readFileSync('Cargo.lock','utf8').split('[[package]]').slice(1)
const components=[]
const inputs={[archive]:expected,'Cargo.lock':hash('Cargo.lock'),'package-lock.json':hash('package-lock.json'),'makensis.exe':nsis.sha256}
function add(type,name,version,alg,content){
  if(!name||!version||!content)throw Error('Missing component fields')
  components.push({type,name,version,hashes:[{alg,content}]})
}
for(const block of packages){
  const field=k=>block.match(new RegExp('^'+k+' = "([^"]+)"','m'))?.[1]
  if(!field('source'))continue
  const name=field('name'), v=field('version'), h=field('checksum')
  add('library',name,v,'SHA-256',h)
  inputs[name+'-'+v+'.crate']=h
}
for(const [id,p] of Object.entries(require('../package-lock.json').packages)){
  if(!id)continue
  const [alg,b64]=p.integrity.split('-')
  if(!['sha512','sha256'].includes(alg))throw Error('Unknown npm integrity')
  add('library',id.split('node_modules/').pop(),p.version,'SHA-'+alg.slice(3),Buffer.from(b64,'base64').toString('hex'))
  inputs[id+'@'+p.version]=p.integrity
}
add('framework','CEF',cef,'SHA-256',expected)
add('library','Chromium',chromium,'SHA-256',hash('dist/Core/libcef.dll'))
add('application','NSIS',nsis.version,'SHA-256',nsis.sha256)
const payload={}
for(const item of fs.readdirSync('dist/Core',{recursive:true})){
  const file=path.join('dist/Core',item)
  if(fs.statSync(file).isFile())payload[item.replaceAll('\\','/')]=hash(file)
}
const metadata={commit:run('git','rev-parse','HEAD'),version,rust:run('rustc','--version'),node:process.version,cef,chromium,inputs,payload,installer,sha256:hash('dist/'+installer)}
metadata.dirty=Boolean(run('git','status','--porcelain','--untracked-files=no'))
if(process.env.GITHUB_SHA && (metadata.dirty||process.env.GITHUB_SHA!==metadata.commit))throw Error('Wrong commit or modified build tree')
const write=(k,v)=>fs.writeFileSync('dist/'+k,JSON.stringify(v,null,2)+'\n')
write('build-metadata.json',metadata)
write('cirrio-sbom.cdx.json',{
  bomFormat:'CycloneDX',specVersion:'1.5',serialNumber:'urn:uuid:'+crypto.randomUUID(),
  version:1,metadata:{component:{type:'application',name:'Cirrio',version}},components
})
// Require the identification fields used by actions/attest before uploading any artifacts.
const sbom=JSON.parse(fs.readFileSync('dist/cirrio-sbom.cdx.json','utf8'))
if(sbom.bomFormat!=='CycloneDX'||sbom.specVersion!=='1.5'||
   !/^urn:uuid:[a-f0-9]{8}-[a-f0-9]{4}-4[a-f0-9]{3}-[89ab][a-f0-9]{3}-[a-f0-9]{12}$/.test(sbom.serialNumber))
  throw Error('Invalid CycloneDX identification')
console.log(metadata.commit,metadata.sha256,components.length+' components')
