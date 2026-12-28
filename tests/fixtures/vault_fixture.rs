//! Reserved .test origins served in-process. No certificate exceptions,
//! network listeners, real accounts, form submission or password logging.
use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};
pub(in crate::core_host::chromium) fn handles(raw: &str) -> bool {
    matches!(
        raw,
        "https://login-a.test/"
            | "https://login-b.test/"
            | "https://login-a.test/steps"
            | "https://login-a.test/checks"
            | "https://login-a.test/audio"
            | "https://login-a.test/video"
            | KEY_PAGE
    )
}
const KEY_PAGE: &str = "https://login-a.test/passkey";
thread_local! {
    static OBSERVER: std::cell::RefCell<Option<Registration>> = const { std::cell::RefCell::new(None) };
}
pub(super) fn detach() {
    OBSERVER.with(|o| o.take());
}
pub(super) fn attach(browser: &Browser, frame: &Frame) {
    if string(frame.url()) != KEY_PAGE {
        return;
    }
    let Some(host) = browser.host() else { return };
    let Some(reg) = host.add_dev_tools_message_observer(Some(&mut Keys::new())) else {
        return;
    };
    OBSERVER.with(|o| o.replace(Some(reg)));
    // Isolated renderer exercise with synthetic strings. No native vault calls.
    host.send_dev_tools_message(Some(
        br#"{"id":900,"method":"Emulation.setFocusEmulationEnabled","params":{"enabled":true}}"#,
    ));
    host.send_dev_tools_message(Some(
        br#"{"id":901,"method":"WebAuthn.enable","params":{"enableUI":false}}"#,
    ));
    host.send_dev_tools_message(Some(br#"{"id":902,"method":"WebAuthn.addVirtualAuthenticator","params":{"options":{"protocol":"ctap2","transport":"usb","hasResidentKey":true,"hasUserVerification":true,"isUserVerified":true,"automaticPresenceSimulation":true}}}"#));
}
wrap_dev_tools_message_observer! {
    struct Keys;
    impl DevToolsMessageObserver {
        fn on_dev_tools_method_result(&self,browser:Option<&mut Browser>,id:i32,success:i32,result:Option<&[u8]>){
            if id!=902 {return}
            let Some(frame)=browser.and_then(|b|b.main_frame()) else{return};
            if string(frame.url())!=KEY_PAGE {return}
            let valid=success!=0 && serde_json::from_slice::<serde_json::Value>(result.unwrap_or_default())
                .is_ok_and(|v|v["authenticatorId"].is_string());
            let code=if valid {format!("window.startVirtualKey({})",include_str!("../../src/core_host/fill.js"))}else{"document.title='VirtualUnavailable'".to_owned()};
            frame.execute_java_script(Some(&code.as_str().into()),Some(&KEY_PAGE.into()),1);
        }
    }
}
const HTML:&[u8]=br#"<!doctype html><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; form-action 'none'">
<title>VaultFixture</title>
<form method="post" action="/" novalidate><input type="email" autocomplete="username"><input type="password" autocomplete="current-password">
<button style="position:fixed;left:1px;top:80px;width:160px;height:60px">Sign in</button></form>
<script>
const account = location.host==='login-a.test'?'a':'b'
const form = document.forms[0]
const [login,secret]=form.elements
if(location.pathname==='/passkey'){
  secret.remove()
  document.title='VirtualPending'
  window.startVirtualKey=async(fill)=>{
    const challenge=()=>crypto.getRandomValues(new Uint8Array(32))
    const rpId='login-a.test'
    try {
      const step=()=>fill(location.origin,'user@cirrio.test','Fixture-Step-Only')
      if(!step() || login.value!=='user@cirrio.test')throw new Error('Username')
      login.replaceWith(secret)
      if(secret.value || !step() || secret.value!=='Fixture-Step-Only')throw new Error('Password')
      const otp=document.createElement('input')
      otp.autocomplete='one-time-code'
      secret.replaceWith(otp)
      if(step() || otp.value)throw new Error('OTP')
      form.remove()
      const key=await navigator.credentials.create({publicKey:{challenge:challenge(),rp:{name:'Cirrio fixture',id:rpId},
        user:{id:challenge(),name:'test',displayName:'Test'},pubKeyCredParams:[{type:'public-key',alg:-7}],timeout:5000}})
      const assertion=await navigator.credentials.get({publicKey:{challenge:challenge(),rpId,
        allowCredentials:[{type:'public-key',id:key.rawId}],timeout:5000}})
      document.title=assertion.id===key.id && assertion.response.signature.byteLength?'VirtualOK':'VirtualMismatch'
    }catch(error){document.title='VirtualError-'+(error.name==='Error'?error.message:error.name)}
  }
}else if(location.pathname==='/audio'||location.pathname==='/video'){
  form.remove()
  document.title='WaitingForFocus'
  const run=async()=>{
    const kind=location.pathname.slice(1)
    let stream
    try {
      stream=await navigator.mediaDevices.getUserMedia({[kind]:true})
      const tracks=stream.getTracks()
      const valid=tracks.length===1 && tracks[0].kind===kind && tracks[0].readyState==='live'
      tracks.forEach(t=>t.stop())
      document.title=valid && tracks[0].readyState==='ended'?'TrackStopped':'InvalidTrack'
    }catch(error){document.title=error.name}
    finally{stream?.getTracks().forEach(t=>t.stop())}
  }
  if(document.hasFocus())run()
  else window.addEventListener('focus',run,{once:true})
}else if(location.pathname==='/checks'){
  form.remove()
  document.title='Checking'
  ;(async()=>{
    if(!isSecureContext || typeof PublicKeyCredential==='undefined')throw Error('MissingWebAuthn')
    try {
      await navigator.credentials.get({publicKey:{rpId:'invalid host',challenge:new Uint8Array(32),timeout:2000}})
      throw Error('UnexpectedAssertion')
    }catch(error){if(error.name!=='SecurityError')throw error}
    let status='RP-rejected'
    for (const kind of ['audio','video']) {
      try {
        const stream=await navigator.mediaDevices.getUserMedia({[kind]:true})
        stream.getTracks().forEach(t=>t.stop())
        throw Error('UnexpectedAccess')
      }catch(error){
        if(!['NotAllowedError','NotFoundError'].includes(error.name))throw error
        status+=' '+kind+'-'+(error.name==='NotAllowedError'?'denied':'missing')
      }
    }
    document.title=status
  })().catch(e=>{document.title=e.name+':'+e.message})
}else if(location.pathname==='/steps'){
  secret.remove()
  document.title='LoginStep'
  form.oninput=()=>{document.title=login.value==='a@cirrio.test'?'LoginReady':'Failed'}
  form.onsubmit=e=>{
    e.preventDefault()
    if(document.title==='LoginReady'){
      login.replaceWith(secret)
      document.title='PasswordStep'
      form.oninput=()=>{document.title=secret.value==='Fixture-Only-a-42!'?'PasswordReady':'Failed'}
    }else if(document.title==='PasswordReady'){
      const code=document.createElement('input')
      code.autocomplete='one-time-code'
      secret.replaceWith(code)
      document.title='CodeStep'
      code.oninput=()=>{document.title='CodeOverwritten'}
      form.oninput=null
      form.onsubmit=e=>{
        e.preventDefault()
        if(document.title==='CodeStep' && !code.value){
          document.title='CodeRequired'
        }else if(document.title==='CodeRequired' && !code.value){
          document.title='CodeStillRequired'
        }else document.title='CodeOverwritten'
      }
    }
  }
}else{
form.oninput=()=>{document.title=login.value&&secret.value?'Filled':'Incomplete'}
form.onsubmit=e=>{
  e.preventDefault()
  const ok=login.value===account+'@cirrio.test' && secret.value==='Fixture-Only-'+account+'-42!'
  form.reset()
  document.title=ok?'SignedIn-'+account:'Failed'
}
}
</script>"#;
wrap_resource_request_handler! {
    pub(super) struct TestSite;
    impl ResourceRequestHandler {
        fn on_before_resource_load(&self,_b: Option<&mut Browser>,_f:Option<&mut Frame>,_r:Option<&mut Request>,_cb:Option<&mut Callback>)->ReturnValue {
            ReturnValue::CONTINUE
        }
        fn resource_handler(&self,_b:Option<&mut Browser>,_f:Option<&mut Frame>,r:Option<&mut Request>)->Option<ResourceHandler>{
            handles(&string(r?.url())).then(||Page::new(Default::default()))
        }
    }
}
wrap_resource_handler! {
    struct Page { offset:Shared<AtomicUsize>, }
    impl ResourceHandler{
        fn open(&self,_request:Option<&mut Request>,handle:Option<&mut i32>,_cb:Option<&mut Callback>)->i32{
            if let Some(h)=handle{*h=1;}1
        }
        fn response_headers(&self,res:Option<&mut Response>,length:Option<&mut i64>,_redirect:Option<&mut CefString>){
            if let Some(r)=res{r.set_status(200);r.set_mime_type(Some(&"text/html".into()));r.set_charset(Some(&"utf-8".into()));}
            if let Some(l)=length{*l=HTML.len() as i64}
        }
        fn read(&self,data:*mut u8,count:i32,read:Option<&mut i32>,_cb:Option<&mut ResourceReadCallback>)->i32{
            let Some(n)=read else{return 0};*n=0;
            if data.is_null()||count<=0{return 0}
            let start=self.offset.fetch_add(count as usize,Ordering::Relaxed);
            if start>=HTML.len(){return 0}
            let len=(HTML.len()-start).min(count as usize);
            unsafe{std::ptr::copy_nonoverlapping(HTML.as_ptr().add(start),data,len);}
            *n=len as i32;1
        }
    }
}
