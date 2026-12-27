use super::super::menu::{self, Row};
use super::*;
const COPY_LINK: usize = 0x10004;
const LINK: usize = 0x10001;
const SEARCH: usize = 0x10002;
const IMAGE: usize = 0x10003;

// Use native Chromium command IDs only for commands that CEF actually offered.
// Custom actions never dispatch page-controlled numbers through WM_COMMAND.
fn entries(model: &MenuModel, depth: u8, budget: &mut usize) -> Vec<Row> {
    let mut rows = Vec::new();
    for i in 0..model.count().min(128) {
        if *budget == 0 {
            break;
        }
        *budget -= 1;
        if model.is_visible_at(i) == 0 {
            continue;
        }
        let kind = model.type_at(i);
        if kind == MenuItemType::SEPARATOR {
            rows.push(Row::new(0, ""));
            continue;
        }
        let id = model.command_id_at(i);
        let label = menu::clean_label(&string(model.label_at(i)).replace('&', ""));
        if label.is_empty() {
            continue;
        }
        let mut row = Row::new(id.max(0) as usize, label);
        row.enabled = model.is_enabled_at(i) != 0;
        row.checked = model.is_checked_at(i) != 0;
        if kind == MenuItemType::SUBMENU {
            if depth >= 5 {
                continue;
            }
            let Some(sub) = model.sub_menu_at(i) else {
                continue;
            };
            row.nested = entries(&sub, depth + 1, budget);
            if row.nested.is_empty() {
                continue;
            }
        } else if !(1..=65535).contains(&id) {
            continue;
        }
        rows.push(row);
    }
    rows
}
wrap_context_menu_handler! {
    pub struct PageMenu {ctx:Context,}
    impl ContextMenuHandler{
        fn run_context_menu(&self,_browser:Option<&mut Browser>,frame:Option<&mut Frame>,params:Option<&mut ContextMenuParams>,model:Option<&mut MenuModel>,callback:Option<&mut RunContextMenuCallback>)->i32{
            let (Some(frame),Some(params),Some(model),Some(cb))=(frame,params,model,callback) else{return 0};
            let ctx=&self.ctx;
            if ctx.queue.current.get()!=Some(ctx.id){cb.cancel();return 1}
            let initial=string(frame.url());
            let mut rows=Vec::new();
            let link=cirrio::web(&string(params.link_url()));
            let image=cirrio::web(&string(params.source_url())).filter(|_|params.has_image_contents()!=0);
            let selection=string(params.selection_text());
            let search=if params.is_editable()==0 && selection.len()<=1024 && cirrio::web(&initial).is_some(){
                cirrio::search(&selection,ctx.queue.provider.get()).and_then(|u|cirrio::web(&u))
            }else{None};
            if link.is_some(){
                rows.push(Row::new(LINK,"Открыть ссылку в новой вкладке"));
                rows.push(Row::new(COPY_LINK,"Скопировать адрес ссылки"));
            }
            if image.is_some(){rows.push(Row::new(IMAGE,"Открыть изображение в новой вкладке"))}
            if search.is_some(){rows.push(Row::new(SEARCH,format!("Искать выделенное в {}",ctx.queue.provider.get())))}
            let standard=entries(model,0,&mut 256);
            if !rows.is_empty() && !standard.is_empty(){rows.push(Row::new(0,""));}
            rows.extend(standard);
            let mut p=windows_sys::Win32::Foundation::POINT::default();
            let selected=unsafe{
                GetCursorPos(&mut p);
                menu::show(ctx.window,p.x,p.y,false,&rows)
            };
            if selected==0 || ctx.queue.current.get()!=Some(ctx.id) || frame.is_valid()==0 || string(frame.url())!=initial{
                cb.cancel();return 1
            }
            if selected==COPY_LINK{
                cb.cancel();
                if let Some(url)=link {unsafe{menu::copy_url(ctx.window,&url);}}
                return 1
            }
            let target=match selected{LINK=>link,IMAGE=>image,SEARCH=>search,_=>{
                cb.cont(selected as i32,EventFlags::default());return 1
            }};
            cb.cancel();
            if let Some(url)=target{ctx.queue.views.borrow_mut().push(EngineEvent::Opened(url))}
            1
        }
    }
}
