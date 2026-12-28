#include "cirrio/window.h"
#include <algorithm>

#include "base/functional/bind.h"
#include "base/strings/utf_string_conversions.h"
#include "content/public/browser/navigation_controller.h"
#include "content/public/browser/web_contents.h"
#include "content/public/common/referrer.h"
#include "ui/events/event.h"
#include "ui/views/accessibility/view_accessibility.h"
#include "ui/views/controls/button/label_button.h"
#include "ui/views/controls/textfield/textfield.h"
#include "ui/views/controls/webview/webview.h"
#include "ui/views/focus/focus_manager.h"
#include "ui/views/layout/box_layout_view.h"
#include "ui/views/widget/widget.h"

namespace cirrio {
using Page = content::WebContents;

Window::Window(content::BrowserContext* context, base::RepeatingClosure close)
    : context_(context), close_(std::move(close)) {
  auto root = std::make_unique<views::BoxLayoutView>();
  root->SetOrientation(views::BoxLayout::Orientation::kVertical);
  strip_ = root->AddChildView(std::make_unique<views::BoxLayoutView>());
  auto* bar = root->AddChildView(std::make_unique<views::BoxLayoutView>());
  for (auto* row : {strip_.get(), bar}) {
    row->SetInsideBorderInsets(gfx::Insets::VH(6, 12));
    row->SetBetweenChildSpacing(10);
  }
  auto add = [this](views::BoxLayoutView* row, std::u16string_view label,
                    void (Window::*action)()) {
    return row->AddChildView(std::make_unique<views::LabelButton>(
        base::BindRepeating(action, base::Unretained(this)), label));
  };
  add(strip_, u"+  Вкладка", &Window::NewBlank);
  add(strip_, u"Закрыть", &Window::CloseTab);
  back_ = add(bar, u"Назад", &Window::Back);
  forward_ = add(bar, u"Вперёд", &Window::Forward);
  add(bar, u"Обновить", &Window::Reload);
  field_ = bar->AddChildView(std::make_unique<views::Textfield>());
  field_->SetPlaceholderText(u"Введите адрес HTTPS");
  field_->SetShouldDoLearning(false);
  field_->GetViewAccessibility().SetName(u"Адрес сайта");
  field_->set_controller(this);
  bar->SetFlexForView(field_, 1);
  add(bar, u"Перейти", &Window::Go);
  web_ = root->AddChildView(std::make_unique<views::WebView>(context));
  root->SetFlexForView(web_, 1);
  delegate_.SetContentsView(std::move(root));
  delegate_.SetHasWindowSizeControls(true);
  delegate_.SetTitle(u"Cirrio Native");
  delegate_.RegisterWindowClosingCallback(
      base::BindOnce(&Window::Closing, base::Unretained(this)));
  widget_ = std::make_unique<views::Widget>();
  views::Widget::InitParams params(
      views::Widget::InitParams::CLIENT_OWNS_WIDGET);
  params.bounds = gfx::Rect(80, 80, 1050, 710);
  params.delegate = &delegate_;
  widget_->Init(std::move(params));
  auto* focus = widget_->GetFocusManager();
  for (auto key :
       {ui::VKEY_T, ui::VKEY_W, ui::VKEY_R, ui::VKEY_L, ui::VKEY_TAB})
    focus->RegisterAccelerator(ui::Accelerator(key, ui::EF_CONTROL_DOWN),
                               ui::AcceleratorManager::kHighPriority, this);
  for (auto key : {ui::VKEY_LEFT, ui::VKEY_RIGHT})
    focus->RegisterAccelerator(ui::Accelerator(key, ui::EF_ALT_DOWN),
                               ui::AcceleratorManager::kHighPriority, this);
  widget_->Show();
  NewBlank();
}

Window::~Window() {
  if (web_)
    Closing();
}

void Window::Closing() {
  if (!web_)
    return;
  widget_->GetFocusManager()->UnregisterAccelerators(this);
  web_->SetWebContents(nullptr);
  active_ = nullptr;
  for (auto& t : tabs_)
    t.page->SetDelegate(nullptr);
  tabs_.clear();
  field_->set_controller(nullptr);
  field_ = nullptr;
  strip_ = nullptr;
  back_ = forward_ = nullptr;
  web_ = nullptr;
  close_.Run();
}

void Window::NewBlank() {
  if (tabs_.size() >= 12)
    return;
  NewTab(GURL("about:blank"));
  field_->RequestFocus();
}

void Window::NewTab(const GURL& url) {
  auto page = Page::Create(Page::CreateParams(context_));
  page->SetDelegate(this);
  auto* item = page.get();
  auto* label = strip_->AddChildView(std::make_unique<views::LabelButton>(
      base::BindRepeating(&Window::Select, base::Unretained(this),
                          base::Unretained(item)),
      u"Новая"));
  tabs_.push_back({std::move(page), label});
  Select(item);
  item->GetController().LoadURL(url, content::Referrer(),
                                ui::PAGE_TRANSITION_TYPED, {});
}

void Window::Select(Page* page) {
  active_ = page;
  web_->SetWebContents(page);
  field_->SetText(page->GetVisibleURL().IsAboutBlank()
                      ? std::u16string()
                      : base::UTF8ToUTF16(page->GetVisibleURL().spec()));
  web_->RequestFocus();
  Sync();
}

void Window::CloseTab() {
  if (tabs_.size() == 1) {
    widget_->Close();
    return;
  }
  auto it = std::ranges::find_if(
      tabs_, [this](const auto& t) { return t.page.get() == active_; });
  CHECK(it != tabs_.end());
  Select(it == tabs_.begin() ? tabs_[1].page.get() : std::prev(it)->page.get());
  it->page->SetDelegate(nullptr);
  auto label = strip_->RemoveChildViewT(it->label);
  tabs_.erase(it);
}

void Window::Sync() {
  if (!active_)
    return;
  for (auto& t : tabs_) {
    std::u16string name = t.page->GetTitle().substr(0, 22);
    if (name.empty() || t.page->GetVisibleURL().IsAboutBlank())
      name = u"Новая";
    t.label->SetText((t.page.get() == active_ ? u"●  " : u"") + name);
  }
  auto& nav = active_->GetController();
  back_->SetEnabled(nav.CanGoBack());
  forward_->SetEnabled(nav.CanGoForward());
  const GURL& url = active_->GetVisibleURL();
  if (!field_->HasFocus())
    field_->SetText(url.IsAboutBlank() ? std::u16string()
                                       : base::UTF8ToUTF16(url.spec()));
}
void Window::NavigationStateChanged(Page*, content::InvalidateTypes) {
  Sync();
}
bool Window::CanHandleAccelerators() const {
  return active_ != nullptr;
}
bool Window::AcceleratorPressed(const ui::Accelerator& accelerator) {
  switch (accelerator.key_code()) {
    case ui::VKEY_T:
      NewBlank();
      break;
    case ui::VKEY_W:
      CloseTab();
      break;
    case ui::VKEY_R:
      Reload();
      break;
    case ui::VKEY_L:
      field_->RequestFocus();
      field_->SelectAll(false);
      break;
    case ui::VKEY_TAB: {
      auto it = std::ranges::find_if(
          tabs_, [this](const auto& t) { return t.page.get() == active_; });
      CHECK(it != tabs_.end());
      Select((++it == tabs_.end() ? tabs_.begin() : it)->page.get());
      break;
    }
    case ui::VKEY_LEFT:
      Back();
      break;
    case ui::VKEY_RIGHT:
      Forward();
      break;
    default:
      return false;
  }
  return true;
}
void Window::Back() {
  if (active_->GetController().CanGoBack())
    active_->GetController().GoBack();
}
void Window::Forward() {
  if (active_->GetController().CanGoForward())
    active_->GetController().GoForward();
}
void Window::Reload() {
  active_->GetController().Reload(content::ReloadType::NORMAL, true);
}
void Window::Go() {
  auto text = base::UTF16ToUTF8(field_->GetText());
  if (text.empty() || text.size() > 8192)
    return;
  GURL url(text.find("://") == std::string::npos ? "https://" + text : text);
  if (!url.is_valid() || url.has_username() || url.has_password() ||
      !(url.SchemeIs("https") ||
        (url.SchemeIs("http") && url.host() == "127.0.0.1")))
    return;
  web_->RequestFocus();
  active_->GetController().LoadURL(url, content::Referrer(),
                                   ui::PAGE_TRANSITION_TYPED, {});
}
bool Window::HandleKeyEvent(views::Textfield*, const ui::KeyEvent& key) {
  if (key.type() != ui::EventType::kKeyPressed ||
      key.key_code() != ui::VKEY_RETURN)
    return false;
  Go();
  return true;
}
void Window::CanDownload(const GURL&,
                         const std::string&,
                         base::OnceCallback<void(bool)> reply) {
  std::move(reply).Run(false);
}
}  // namespace cirrio
