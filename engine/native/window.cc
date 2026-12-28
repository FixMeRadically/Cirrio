#include "cirrio/window.h"
#include <windows.h>
#include <algorithm>

#include "base/base64.h"
#include "base/files/file_util.h"
#include "base/functional/bind.h"
#include "base/path_service.h"
#include "base/strings/utf_string_conversions.h"
#include "components/download/public/common/download_item.h"
#include "content/public/browser/browser_context.h"
#include "content/public/browser/download_manager.h"
#include "content/public/browser/navigation_controller.h"
#include "content/public/browser/render_frame_host.h"
#include "content/public/browser/web_contents.h"
#include "content/public/common/referrer.h"
#include "ui/events/event.h"
#include "ui/views/accessibility/view_accessibility.h"
#include "ui/views/controls/button/label_button.h"
#include "ui/views/controls/button/md_text_button.h"
#include "ui/views/controls/label.h"
#include "ui/views/controls/textfield/textfield.h"
#include "ui/views/controls/webview/webview.h"
#include "ui/views/focus/focus_manager.h"
#include "ui/views/layout/box_layout_view.h"
#include "ui/views/widget/widget.h"
#include "ui/views/win/hwnd_util.h"

#include "cc/paint/paint_shader.h"
#include "ui/gfx/canvas.h"
#include "ui/views/background.h"

namespace cirrio {
namespace {
void Polish(views::MdTextButton* button, bool accent = false) {
  button->SetCustomPadding(gfx::Insets::VH(6, 12));
  button->SetBgColorOverride(accent ? 0xff22252a : 0xe7ffffff);
  button->SetStrokeColorOverride(accent ? 0xff22252a : 0x80ffffff);
  button->SetEnabledTextColors(accent ? 0xfffafafa : 0xff292b30);
}
}  // namespace
using Page = content::WebContents;
enum Op : uint32_t {
  kInit,
  kOpen,
  kSelect,
  kClose,
  kGo,
  kBack,
  kForward,
  kReload,
  kNext,
  kPrevious,
  kReopen,
  kCommit,
  kShutdown
};
struct Message {
  uint64_t id;
  uint32_t op;
  uint32_t flags;
  uint32_t size;
  std::array<char, 8192> text;
};
static_assert(sizeof(Message) == 8216);

Window::Window(content::BrowserContext* context,
               Access* access,
               base::RepeatingClosure close)
    : context_(context), access_(access), close_(std::move(close)) {
  home_url_ = ReadHomePage();
  CHECK(home_url_.is_valid());
  base::FilePath exe;
  CHECK(base::PathService::Get(base::DIR_EXE, &exe));
  library_ = base::ScopedNativeLibrary(::LoadLibraryExW(
      exe.Append(L"cirrio_controller.dll").value().c_str(), nullptr,
      LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32));
  CHECK(library_.is_valid());
  dispatch_ = reinterpret_cast<decltype(dispatch_)>(
      library_.GetFunctionPointer("cirrio_dispatch_v1"));
  CHECK(dispatch_);
  profile_ = reinterpret_cast<decltype(profile_)>(
      library_.GetFunctionPointer("cirrio_profile_v1"));
  CHECK(profile_);
  auto root = std::make_unique<views::BoxLayoutView>();
  root->SetOrientation(views::BoxLayout::Orientation::kVertical);
  root->SetBackground(views::CreateSolidBackground(0xffe6e9ef));
  strip_ = root->AddChildView(std::make_unique<views::BoxLayoutView>());
  auto* bar = root->AddChildView(std::make_unique<views::BoxLayoutView>());
  for (auto* row : {strip_.get(), bar}) {
    row->SetInsideBorderInsets(gfx::Insets::VH(6, 12));
    row->SetBetweenChildSpacing(10);
  }
  auto add = [this](views::BoxLayoutView* row, std::u16string_view label,
                    void (Window::*action)()) {
    auto* button = row->AddChildView(std::make_unique<views::MdTextButton>(
        base::BindRepeating(action, base::Unretained(this)), label));
    Polish(button);
    return button;
  };
  add(strip_, u"+  Вкладка", &Window::NewBlank);
  add(strip_, u"Закрыть", &Window::CloseTab);
  add(strip_, u"Вернуть", &Window::Reopen);
  back_ = add(bar, u"Назад", &Window::Back);
  forward_ = add(bar, u"Вперёд", &Window::Forward);
  add(bar, u"Обновить", &Window::Reload);
  field_ = bar->AddChildView(std::make_unique<views::Textfield>());
  field_->SetPlaceholderText(u"Поиск или адрес сайта");
  field_->SetShouldDoLearning(false);
  field_->GetViewAccessibility().SetName(u"Адрес сайта");
  field_->set_controller(this);
  bar->SetFlexForView(field_, 1);
  add(bar, u"Перейти", &Window::Go);
  add(bar, u"Доступ", &Window::ShowAccess);
  add(bar, u"Загрузки", &Window::Downloads);
  add(bar, u"Профиль", &Window::ShowProfile);
  profile_row_ = root->AddChildView(std::make_unique<views::BoxLayoutView>());
  profile_row_->SetInsideBorderInsets(gfx::Insets::VH(6, 12));
  profile_row_->SetBetweenChildSpacing(8);
  site_ = profile_row_->AddChildView(std::make_unique<views::Label>());
  profile_row_->SetFlexForView(site_, 1);
  auto profile_button = [this](uint32_t op, std::u16string_view name) {
    return profile_row_->AddChildView(std::make_unique<views::MdTextButton>(
        base::BindRepeating(&Window::ProfileAction, base::Unretained(this), op),
        name));
  };
  bookmark_ = profile_button(1, u"Сохранить сайт");
  profile_button(4, u"Следующий сайт");
  password_ = profile_button(2, u"Сохранить пароль");
  forget_ = profile_button(3, u"Удалить пароль");
  add(profile_row_, u"Готово", &Window::Dismiss);
  profile_row_->SetVisible(false);
  prompt_ = root->AddChildView(std::make_unique<views::BoxLayoutView>());
  prompt_->SetInsideBorderInsets(gfx::Insets::VH(6, 12));
  prompt_->SetBetweenChildSpacing(10);
  prompt_text_ = prompt_->AddChildView(std::make_unique<views::Label>());
  prompt_->SetFlexForView(prompt_text_, 1);
  approve_ = add(prompt_, u"Разрешить", &Window::Approve);
  add(prompt_, u"Отмена", &Window::Dismiss);
  prompt_->SetVisible(false);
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
  for (auto key : {ui::VKEY_T, ui::VKEY_TAB})
    focus->RegisterAccelerator(
        ui::Accelerator(key, ui::EF_CONTROL_DOWN | ui::EF_SHIFT_DOWN),
        ui::AcceleratorManager::kHighPriority, this);
  for (auto key :
       {ui::VKEY_T, ui::VKEY_W, ui::VKEY_R, ui::VKEY_L, ui::VKEY_TAB})
    focus->RegisterAccelerator(ui::Accelerator(key, ui::EF_CONTROL_DOWN),
                               ui::AcceleratorManager::kHighPriority, this);
  for (auto key : {ui::VKEY_LEFT, ui::VKEY_RIGHT})
    focus->RegisterAccelerator(ui::Accelerator(key, ui::EF_ALT_DOWN),
                               ui::AcceleratorManager::kHighPriority, this);
  widget_->Show();
  Command(kInit);
}

Window::~Window() {
  if (web_)
    Closing();
}

void Window::Closing() {
  if (!web_)
    return;
  widget_->GetFocusManager()->UnregisterAccelerators(this);
  Dismiss();
  access_->SetGrant(nullptr);
  prompt_ = nullptr;
  profile_row_ = nullptr;
  site_ = nullptr;
  bookmark_ = password_ = forget_ = nullptr;
  prompt_text_ = nullptr;
  approve_ = nullptr;
  web_->SetWebContents(nullptr);
  active_ = nullptr;
  for (auto& t : tabs_)
    t.page->SetDelegate(nullptr);
  tabs_.clear();
  Command(kShutdown);
  field_->set_controller(nullptr);
  field_ = nullptr;
  strip_ = nullptr;
  back_ = forward_ = nullptr;
  web_ = nullptr;
  close_.Run();
}

void Window::NewBlank() {
  Command(kOpen);
}
void Window::Pick(uint64_t id) {
  Command(kSelect, id);
}
void Window::Reopen() {
  Command(kReopen);
}

void Window::Command(uint32_t op, uint64_t id, std::string_view text) {
  Message msg{id, op, 0, 0, {}};
  if (text.size() > msg.text.size())
    return;
  std::ranges::copy(text, msg.text.begin());
  msg.size = static_cast<uint32_t>(text.size());
  if (!dispatch_(&msg))
    return;
  CHECK_LE(msg.size, msg.text.size());
  switch (msg.op) {
    case kOpen:
    case kGo: {
      GURL target(std::string_view(msg.text.data(), msg.size));
      if (!target.is_valid())
        return;
      if (msg.op == kOpen) {
        NewTab(target, msg.id);
        if (target.IsAboutBlank())
          field_->RequestFocus();
      } else {
        web_->RequestFocus();
        active_->GetController().LoadURL(target, content::Referrer(),
                                         ui::PAGE_TRANSITION_TYPED, {});
      }
      break;
    }
    case kClose:
    case kSelect: {
      if (msg.op == kClose && tabs_.size() == 1) {
        widget_->Close();
        return;
      }
      auto next = std::ranges::find(tabs_, msg.id, &Tab::id);
      CHECK(next != tabs_.end());
      auto old = std::ranges::find_if(
          tabs_, [this](const auto& t) { return t.page.get() == active_; });
      Select(next->page.get());
      if (msg.op == kClose) {
        old->page->SetDelegate(nullptr);
        auto label = strip_->RemoveChildViewT(old->label);
        tabs_.erase(old);
      }
      break;
    }
    case kBack:
      if (active_->GetController().CanGoBack())
        active_->GetController().GoBack();
      break;
    case kForward:
      if (active_->GetController().CanGoForward())
        active_->GetController().GoForward();
      break;
    case kReload:
      active_->GetController().Reload(content::ReloadType::NORMAL, true);
      break;
    default:
      break;
  }
}

void Window::NewTab(const GURL& url, uint64_t id) {
  auto page = Page::Create(Page::CreateParams(context_));
  page->SetDelegate(this);
  auto* item = page.get();
  auto* label = strip_->AddChildView(std::make_unique<views::MdTextButton>(
      base::BindRepeating(&Window::Pick, base::Unretained(this), id),
      u"Новая"));
  Polish(label);
  tabs_.push_back({id, std::move(page), label});
  Select(item);
  const GURL target = url.IsAboutBlank() ? home_url_ : url;
  item->GetController().LoadURL(target, content::Referrer(),
                                ui::PAGE_TRANSITION_TYPED, {});
}

GURL Window::ReadHomePage() const {
  base::FilePath exe;
  CHECK(base::PathService::Get(base::DIR_EXE, &exe));
  std::string html;
  base::FilePath path = exe.DirName().Append(L"cirrio_home.html");
  if (!base::ReadFileToString(path, &html)) {
    path = exe.DirName().Append(L"CirrioNative").Append(L"cirrio_home.html");
  }
  if (html.empty() && !base::ReadFileToString(path, &html)) {
    LOG(ERROR) << "Cannot read Cirrio home page: " << path.AsUTF8Unsafe();
    return GURL("data:text/html,<title>Cirrio</title><h1>Cirrio</h1>");
  }
  return GURL("data:text/html;charset=utf-8;base64," +
              base::Base64Encode(html));
}

void Window::Select(Page* page) {
  if (active_ != page) {
    Dismiss();
    access_->SetGrant(nullptr);
    granted_ = {};
  }
  active_ = page;
  web_->SetWebContents(page);
  field_->SetText(page->GetVisibleURL().IsAboutBlank()
                      ? std::u16string()
                      : base::UTF8ToUTF16(page->GetVisibleURL().spec()));
  web_->RequestFocus();
  Sync();
}

void Window::CloseTab() {
  Command(kClose);
}

void Window::Sync() {
  if (!active_)
    return;
  auto* frame = active_->GetPrimaryMainFrame();
  if (prompt_ && (prompt_->GetVisible() || profile_row_->GetVisible()) &&
      (shown_.AsRenderFrameHostIfValid() != frame || active_->IsLoading()))
    Dismiss();
  if (granted_.AsRenderFrameHostIfValid() &&
      granted_.AsRenderFrameHostIfValid() != frame) {
    access_->SetGrant(nullptr);
    granted_ = {};
  }
  for (auto& t : tabs_) {
    std::u16string name = t.page->GetTitle().substr(0, 22);
    if (name.empty() || t.page->GetVisibleURL().IsAboutBlank())
      name = u"Новая";
    t.label->SetText((t.page.get() == active_ ? u"●  " : u"") + name);
  }
  web_->SetVisible(true);
  auto& nav = active_->GetController();
  back_->SetEnabled(nav.CanGoBack());
  forward_->SetEnabled(nav.CanGoForward());
  const GURL& url = active_->GetVisibleURL();
  if (!field_->HasFocus())
    field_->SetText((url == home_url_ || url.IsAboutBlank())
                        ? std::u16string()
                        : base::UTF8ToUTF16(url.spec()));
}
void Window::NavigationStateChanged(Page* page, content::InvalidateTypes) {
  auto tab = std::ranges::find_if(
      tabs_, [page](const auto& t) { return t.page.get() == page; });
  if (tab != tabs_.end()) {
    const auto& url = page->GetLastCommittedURL().spec();
    auto& nav = page->GetController();
    Message msg{
        tab->id,
        kCommit,
        static_cast<uint32_t>(page->IsLoading() | (nav.CanGoBack() << 1) |
                              (nav.CanGoForward() << 2)),
        0,
        {}};
    if (url.size() <= msg.text.size()) {
      std::ranges::copy(url, msg.text.begin());
      msg.size = static_cast<uint32_t>(url.size());
    }
    dispatch_(&msg);
  }
  Sync();
}
bool Window::CanHandleAccelerators() const {
  return active_ != nullptr;
}
bool Window::AcceleratorPressed(const ui::Accelerator& accelerator) {
  switch (accelerator.key_code()) {
    case ui::VKEY_T:
      Command(accelerator.IsShiftDown() ? kReopen : kOpen);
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
      Command(accelerator.IsShiftDown() ? kPrevious : kNext);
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
  Command(kBack);
}
void Window::Forward() {
  Command(kForward);
}
void Window::Reload() {
  Command(kReload);
}
void Window::Go() {
  Command(kGo, 0, base::UTF16ToUTF8(field_->GetText()));
}
bool Window::HandleKeyEvent(views::Textfield* source, const ui::KeyEvent& key) {
  if (key.type() != ui::EventType::kKeyPressed ||
      key.key_code() != ui::VKEY_RETURN)
    return false;
  Go();
  return true;
}
void Window::Dismiss() {
  profile_row_->SetVisible(false);
  prompt_->SetVisible(false);
  approve_->SetVisible(true);
  shown_ = {};
  if (download_)
    std::move(download_).Run(false);
}
void Window::ShowProfile() {
  Dismiss();
  if (!active_ || active_->IsLoading())
    return;
  shown_ = active_->GetPrimaryMainFrame()->GetWeakDocumentPtr();
  profile_row_->SetVisible(true);
  ProfileAction(5);
}
void Window::ProfileAction(uint32_t op) {
  if (!profile_row_->GetVisible() || !active_)
    return;
  auto* frame = shown_.AsRenderFrameHostIfValid();
  if (!frame || frame != active_->GetPrimaryMainFrame() ||
      active_->IsLoading()) {
    Dismiss();
    return;
  }
  const auto& origin = frame->GetLastCommittedOrigin();
  const bool https = origin.scheme() == "https" && !frame->IsErrorDocument() &&
                     active_->GetLastCommittedURL().SchemeIs("https") &&
                     origin.IsSameOriginWith(active_->GetVisibleURL());
  const auto site = https ? origin.Serialize() : std::string();
  if (!https && op != 4) {
    bookmark_->SetEnabled(false);
    password_->SetEnabled(false);
    forget_->SetEnabled(false);
    site_->SetText(u"Сохранение доступно на HTTPS");
    return;
  }
  auto hwnd = views::HWNDForWidget(widget_.get());
  Message msg{reinterpret_cast<uint64_t>(hwnd),
              op,
              0,
              static_cast<uint32_t>(site.size()),
              {}};
  if (site.size() > msg.text.size())
    return;
  std::ranges::copy(site, msg.text.begin());
  if (op == 3 &&
      ::MessageBoxW(
          hwnd,
          (L"Удалить пароль для " + base::UTF8ToWide(site) + L"?").c_str(),
          L"Cirrio Native",
          MB_YESNO | MB_DEFBUTTON2 | MB_ICONQUESTION) != IDYES)
    return;
  if (!active_ || shown_.AsRenderFrameHostIfValid() != frame)
    return;
  const bool ok = profile_(&msg);
  if (!active_ || shown_.AsRenderFrameHostIfValid() != frame)
    return;
  if (!ok) {
    site_->SetText(op == 4 ? u"Нет сохранённых сайтов"
                           : u"Изменения не сохранены");
    return;
  }
  if (op == 4) {
    CHECK_LE(msg.size, msg.text.size());
    Dismiss();
    Command(kGo, 0, std::string_view(msg.text.data(), msg.size));
    return;
  }
  site_->SetText(base::UTF8ToUTF16(site));
  bookmark_->SetEnabled(true);
  bookmark_->SetText((msg.flags & 1) ? u"Убрать сайт" : u"Сохранить сайт");
  password_->SetEnabled(!(msg.flags & 2));
  password_->SetTooltipText(
      u"Сохранение в профиле Native. Автозаполнение пока отключено.");
  forget_->SetEnabled(msg.flags & 2);
}
void Window::ShowAccess() {
  Dismiss();
  auto* frame = active_->GetPrimaryMainFrame();
  const auto& origin = frame->GetLastCommittedOrigin();
  if (active_->IsLoading() || frame->IsErrorDocument() || origin.opaque() ||
      (origin.scheme() != "https" &&
       !(origin.scheme() == "http" && origin.host() == "127.0.0.1")))
    return;
  shown_ = frame->GetWeakDocumentPtr();
  prompt_text_->SetText(base::UTF8ToUTF16(origin.Serialize()) +
                        u" · Точная геолокация до смены страницы или вкладки");
  grant_intent_ = granted_.AsRenderFrameHostIfValid() != frame;
  approve_->SetText(grant_intent_ ? u"Разрешить геолокацию" : u"Отозвать");
  prompt_->SetVisible(true);
}
void Window::Approve() {
  if (!prompt_ || !prompt_->GetVisible() || !approve_->GetVisible())
    return;
  auto* frame = shown_.AsRenderFrameHostIfValid();
  if (!frame || frame != active_->GetPrimaryMainFrame() ||
      active_->IsLoading() || frame->IsErrorDocument()) {
    Dismiss();
    return;
  }
  if (download_) {
    auto cb = std::move(download_);
    Dismiss();
    std::move(cb).Run(true);
    return;
  }
  bool grant = grant_intent_;
  Dismiss();
  granted_ = grant ? frame->GetWeakDocumentPtr() : content::WeakDocumentPtr();
  access_->SetGrant(grant ? frame : nullptr);
}
void Window::Downloads() {
  Dismiss();
  content::DownloadManager::DownloadVector items;
  context_->GetDownloadManager()->GetAllDownloads(&items);
  std::u16string text = u"Нет загрузок в этом сеансе";
  if (!items.empty()) {
    auto* last = std::ranges::max_element(items, {}, [](const auto& d) {
                   return d->GetId();
                 })->get();
    switch (last->GetState()) {
      case download::DownloadItem::COMPLETE:
        text = u"Сохранено в «Загрузки»";
        break;
      case download::DownloadItem::IN_PROGRESS:
        text = u"Загружается";
        break;
      case download::DownloadItem::CANCELLED:
        text = u"Отменено";
        break;
      default:
        text = u"Загрузка прервана";
        break;
    }
    text += u" · " + last->GetTargetFilePath().BaseName().AsUTF16Unsafe();
  }
  shown_ = active_->GetPrimaryMainFrame()->GetWeakDocumentPtr();
  prompt_text_->SetText(text);
  approve_->SetVisible(false);
  prompt_->SetVisible(true);
}
void Window::AskDownload(Page* page,
                         const GURL& url,
                         const base::FilePath& path,
                         base::OnceCallback<void(bool)> reply) {
  if (!active_ || page != active_ || prompt_->GetVisible() ||
      profile_row_->GetVisible() ||
      page->GetVisibility() != content::Visibility::VISIBLE ||
      !(url.SchemeIs("https") ||
        (url.SchemeIs("http") && url.host() == "127.0.0.1"))) {
    std::move(reply).Run(false);
    return;
  }
  shown_ = active_->GetPrimaryMainFrame()->GetWeakDocumentPtr();
  download_ = std::move(reply);
  prompt_text_->SetText(
      base::UTF8ToUTF16(url::Origin::Create(url).Serialize()) +
      u" · Загрузки / " + path.BaseName().AsUTF16Unsafe());
  approve_->SetText(u"Сохранить");
  prompt_->SetVisible(true);
}
void Window::CanDownload(const GURL& url,
                         const std::string& method,
                         base::OnceCallback<void(bool)> reply) {
  std::move(reply).Run(method == "GET" && !url.has_username() &&
                       !url.has_password() &&
                       (url.SchemeIs("https") ||
                        (url.SchemeIs("http") && url.host() == "127.0.0.1")));
}
}  // namespace cirrio
