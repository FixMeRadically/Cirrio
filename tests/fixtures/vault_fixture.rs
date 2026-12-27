//! Reserved .test origins served in-process. No certificate exceptions,
//! network listeners, real accounts, form submission or password logging.
use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};
pub(super) fn handles(raw: &str) -> bool {
    matches!(raw, "https://login-a.test/" | "https://login-b.test/")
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
form.oninput=()=>{document.title=login.value&&secret.value?'Filled':'Incomplete'}
form.onsubmit=e=>{
  e.preventDefault()
  const ok=login.value===account+'@cirrio.test' && secret.value==='Fixture-Only-'+account+'-42!'
  form.reset()
  document.title=ok?'SignedIn-'+account:'Failed'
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
