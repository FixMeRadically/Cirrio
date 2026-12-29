#include "cirrio/window.h"
#include <windows.h>
#include <algorithm>
#include <map>

#include "base/functional/bind.h"
#include "base/json/json_reader.h"
#include "base/memory/ref_counted_memory.h"
#include "base/path_service.h"
#include "base/strings/utf_string_conversions.h"
#include "cc/paint/paint_flags.h"
#include "components/download/public/common/download_item.h"
#include "content/public/browser/browser_context.h"
#include "content/public/browser/download_manager.h"
#include "content/public/browser/navigation_controller.h"
#include "content/public/browser/render_frame_host.h"
#include "content/public/browser/web_contents.h"
#include "content/public/browser/web_ui_controller.h"
#include "content/public/browser/web_ui_data_source.h"
#include "content/public/browser/webui_config.h"
#include "content/public/browser/webui_config_map.h"
#include "content/public/common/referrer.h"
#include "third_party/skia/include/core/SkFont.h"
#include "third_party/skia/include/core/SkTextBlob.h"
#include "ui/base/metadata/metadata_impl_macros.h"
#include "ui/events/event.h"
#include "ui/gfx/canvas.h"
#include "ui/gfx/platform_font.h"
#include "ui/views/accessibility/view_accessibility.h"
#include "ui/views/border.h"
#include "ui/views/controls/button/label_button.h"
#include "ui/views/controls/button/md_text_button.h"
#include "ui/views/controls/label.h"
#include "ui/views/controls/textfield/textfield.h"
#include "ui/views/controls/webview/webview.h"
#include "ui/views/focus/focus_manager.h"
#include "ui/views/layout/box_layout_view.h"
#include "ui/views/widget/widget.h"
#include "ui/views/win/hwnd_util.h"

#include "ui/views/background.h"

namespace cirrio {
namespace {
constexpr std::array<std::string_view, 4> kPages = {"home", "bookmarks",
                                                    "history", "settings"};
GURL Internal(size_t index) {
  return GURL("chrome://cirrio/" + std::string(kPages.at(index)));
}
using Action =
    base::RepeatingCallback<void(content::WebUI*, const base::ListValue&)>;
class Panel final : public content::WebUIController {
 public:
  Panel(content::WebUI* ui, Action action) : WebUIController(ui) {
    ui->RegisterMessageCallback(
        "cirrio",
        base::BindRepeating(
            [](Action callback, content::WebUI* sender,
               const base::ListValue& args) { callback.Run(sender, args); },
            std::move(action), base::Unretained(ui)));
  }
};
class PanelConfig final : public content::WebUIConfig {
 public:
  explicit PanelConfig(Action action)
      : WebUIConfig("chrome", "cirrio"), action_(std::move(action)) {}
  bool ShouldHandleURL(const GURL& url) override {
    for (size_t i = 0; i < kPages.size(); ++i)
      if (url == Internal(i))
        return true;
    return false;
  }
  std::unique_ptr<content::WebUIController> CreateWebUIController(
      content::WebUI* ui,
      const GURL&) override {
    return std::make_unique<Panel>(ui, action_);
  }

 private:
  Action action_;
};

class Tool final : public views::MdTextButton {
  METADATA_HEADER(Tool, views::MdTextButton)
 public:
  Tool(PressedCallback callback,
       std::u16string_view name,
       std::u16string_view glyph)
      : MdTextButton(std::move(callback), glyph.size() == 1 ? u"" : glyph) {
    // RenderText replaces private-use characters. Keep Windows toolbar
    // glyphs separate from site titles and other untrusted label text.
    if (glyph.size() == 1) {
      SkFont font(gfx::Font("Segoe Fluent Icons", 18)
                      .platform_font()
                      ->GetNativeSkTypeface(),
                  18);
      if (!font.unicharToGlyph(glyph.front()))
        font.setTypeface(gfx::Font("Segoe MDL2 Assets", 18)
                             .platform_font()
                             ->GetNativeSkTypeface());
      font.setEdging(SkFont::Edging::kAntiAlias);
      font.measureText(glyph.data(), 2, SkTextEncoding::kUTF16, &bounds_);
      icon_ = SkTextBlob::MakeFromText(glyph.data(), 2, font,
                                       SkTextEncoding::kUTF16);
    }
    SetCustomPadding(gfx::Insets());
    SetMinSize(gfx::Size(34, 34));
    SetMaxSize(gfx::Size(34, 34));
    SetCornerRadius(17);
    SetTooltipText(std::u16string(name));
    GetViewAccessibility().SetName(std::u16string(name));
  }
  void SetInk(SkColor color) {
    ink_ = color;
    SetEnabledTextColors(color);
    SchedulePaint();
  }

 private:
  void PaintButtonContents(gfx::Canvas* canvas) override {
    MdTextButton::PaintButtonContents(canvas);
    if (!icon_)
      return;
    cc::PaintFlags flags;
    flags.setColor(GetEnabled() ? ink_ : SkColorSetA(ink_, 90));
    canvas->sk_canvas()->drawTextBlob(icon_, width() * .5f - bounds_.centerX(),
                                      height() * .5f - bounds_.centerY(),
                                      flags);
  }
  sk_sp<SkTextBlob> icon_;
  SkRect bounds_ = SkRect::MakeEmpty();
  SkColor ink_ = SK_ColorBLACK;
};
BEGIN_METADATA(Tool)
END_METADATA
void Polish(views::MdTextButton* button,
            bool active = false,
            bool night = false) {
  button->SetCustomPadding(gfx::Insets::VH(6, 12));
  button->SetBgColorOverride(night ? (active ? 0xff3a3a3c : 0xff2e2e2f)
                                   : (active ? 0xfffdfeff : 0xffecf0f6));
  button->SetStrokeColorOverride(night ? 0xff434344 : 0xfff9fbff);
  button->SetEnabledTextColors(night ? 0xfff2f2f0 : 0xff1d2430);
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
  panel_ = reinterpret_cast<decltype(panel_)>(
      library_.GetFunctionPointer("cirrio_page_v1"));
  CHECK(panel_);
  using Files = std::map<std::string, scoped_refptr<base::RefCountedString>>;
  Files files;
  for (uint32_t i = 0; i < 8; i++) {
    auto body = ReadPanel(i, "");
    CHECK(!body.empty());
    files.emplace(
        std::string(kPages.at(i % 4)) + (i >= 4 ? ".js" : ""),
        base::MakeRefCounted<base::RefCountedString>(std::move(body)));
  }
  auto* source = content::WebUIDataSource::CreateAndAdd(context, "cirrio");
  source->SetRequestFilter(
      base::BindRepeating([](const std::string&) { return true; }),
      base::BindRepeating(
          [](const Files& assets, const std::string& path,
             content::WebUIDataSource::GotDataCallback reply) {
            auto it = assets.find(path);
            std::move(reply).Run(it == assets.end() ? nullptr : it->second);
          },
          std::move(files)));
  content::WebUIConfigMap::GetInstance().AddWebUIConfig(
      std::make_unique<PanelConfig>(
          base::BindRepeating(&Window::PageAction, weak_.GetWeakPtr())));
  auto root = std::make_unique<views::BoxLayoutView>();
  root->SetOrientation(views::BoxLayout::Orientation::kVertical);
  tab_row_ = root->AddChildView(std::make_unique<views::BoxLayoutView>());
  bar_ = root->AddChildView(std::make_unique<views::BoxLayoutView>());
  for (auto* row : {tab_row_.get(), bar_.get()}) {
    row->SetInsideBorderInsets(gfx::Insets::VH(row == bar_ ? 10 : 7, 10));
    row->SetBetweenChildSpacing(6);
    row->SetCrossAxisAlignment(views::BoxLayout::CrossAxisAlignment::kCenter);
  }
  auto add = [this](views::BoxLayoutView* row, std::u16string_view label,
                    void (Window::*action)()) {
    auto* button = row->AddChildView(std::make_unique<views::MdTextButton>(
        base::BindRepeating(action, base::Unretained(this)), label));
    Polish(button);
    return button;
  };
  auto tool = [](views::BoxLayoutView* row, std::u16string_view name,
                 std::u16string_view glyph, base::RepeatingClosure callback) {
    return row->AddChildView(
        std::make_unique<Tool>(std::move(callback), name, glyph));
  };
  auto bind = [this](auto method) {
    return base::BindRepeating(method, base::Unretained(this));
  };
  auto page = [this](size_t i) {
    return base::BindRepeating(&Window::ShowPage, base::Unretained(this), i);
  };
  auto* brand = tool(tab_row_, u"Cirrio", u"Cirrio", page(0));
  brand->SetMinSize(gfx::Size(92, 38));
  brand->SetMaxSize(gfx::Size(92, 38));
  strip_ = tab_row_->AddChildView(std::make_unique<views::BoxLayoutView>());
  strip_->SetBetweenChildSpacing(6);
  tab_row_->SetFlexForView(strip_, 1);
  plus_ = tool(strip_, u"Новая вкладка", u"\ue710", bind(&Window::NewBlank));
  tool(tab_row_, u"Вернуть", u"\ue7a7", bind(&Window::Reopen));
  back_ = tool(bar_, u"Назад", u"\ue72b", bind(&Window::Back));
  forward_ = tool(bar_, u"Вперёд", u"\ue72a", bind(&Window::Forward));
  tool(bar_, u"Обновить", u"\ue72c", bind(&Window::Reload));
  tool(bar_, u"Главная", u"\ue80f", page(0));
  tool(bar_, u"Доступ", u"\ue774", bind(&Window::ShowAccess));
  field_ = bar_->AddChildView(std::make_unique<views::Textfield>());
  field_->SetPlaceholderText(u"Поиск или адрес сайта");
  field_->SetShouldDoLearning(false);
  field_->GetViewAccessibility().SetName(u"Адрес сайта");
  field_->set_controller(this);
  bar_->SetFlexForView(field_, 1);
  tool(bar_, u"Закладки", u"\ue734", page(1));
  go_ = tool(bar_, u"Перейти", u"\ue72a", bind(&Window::Go));
  tool(bar_, u"История", u"\ue81c", page(2));
  tool(bar_, u"Загрузки", u"\ue896", bind(&Window::Downloads));
  tool(bar_, u"Настройки", u"\ue713", page(3));
  tool(bar_, u"Профиль", u"\ue712", bind(&Window::ShowProfile));
  ToggleTheme(false);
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
  weak_.InvalidateWeakPtrs();
  bar_ = tab_row_ = nullptr;
  go_ = nullptr;
  plus_ = nullptr;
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
      auto old = std::ranges::find_if(tabs_, [this, id](const auto& t) {
        return id ? t.id == id : t.page.get() == active_;
      });
      if (active_ != next->page.get())
        Select(next->page.get());
      if (msg.op == kClose) {
        CHECK(old != tabs_.end());
        old->page->SetDelegate(nullptr);
        auto group = strip_->RemoveChildViewT(old->group);
        tabs_.erase(old);
        Sync();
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
  auto* group = strip_->AddChildViewAt(std::make_unique<views::BoxLayoutView>(),
                                       tabs_.size());
  group->SetPreferredSize(gfx::Size(206, 38));
  group->SetInsideBorderInsets(gfx::Insets::VH(2, 4));
  group->SetCrossAxisAlignment(views::BoxLayout::CrossAxisAlignment::kCenter);
  auto* label = group->AddChildView(std::make_unique<views::MdTextButton>(
      base::BindRepeating(&Window::Pick, base::Unretained(this), id),
      u"Новая"));
  label->SetCustomPadding(gfx::Insets::VH(4, 4));
  label->SetMinSize(gfx::Size(12, 34));
  group->SetFlexForView(label, 1);
  auto* close = group->AddChildView(std::make_unique<Tool>(
      base::BindRepeating(&Window::Command, weak_.GetWeakPtr(), kClose, id,
                          std::string_view()),
      u"Закрыть", u"\ue711"));
  tabs_.push_back({id, std::move(page), label, group, close});
  Select(item);
  const GURL target = url.IsAboutBlank() ? home_url_ : url;
  item->GetController().LoadURL(target, content::Referrer(),
                                ui::PAGE_TRANSITION_TYPED, {});
}

std::string Window::ReadPanel(uint32_t op, const std::string& action) const {
  std::string result(1024 * 1024, '\0');
  auto size =
      panel_(op, action.data(), action.size(), result.data(), result.size());
  CHECK_LE(size, result.size());
  result.resize(size);
  return result;
}
void Window::ShowPage(size_t i) {
  if (!active_)
    return;
  web_->RequestFocus();
  active_->GetController().LoadURL(Internal(i), content::Referrer(),
                                   ui::PAGE_TRANSITION_TYPED, {});
}
void Window::PageAction(content::WebUI* ui, const base::ListValue& args) {
  if (!active_ || ui->GetWebContents() != active_ ||
      ui->GetRenderFrameHost() != active_->GetPrimaryMainFrame() ||
      args.size() != 1 || !args[0].is_string())
    return;
  const auto& action = args[0].GetString();
  if (action.size() > 512 * 1024)
    return;
  size_t index = 0;
  while (index < kPages.size() &&
         active_->GetLastCommittedURL() != Internal(index))
    ++index;
  if (index == kPages.size())
    return;
  if (action != "sync" &&
      !ui->GetRenderFrameHost()->HasTransientUserActivation())
    return;
  if (action.starts_with("visit:")) {
    Command(kGo, 0, std::string_view(action).substr(6));
    return;
  }
  if (action == "downloads") {
    Downloads();
    return;
  }
  for (size_t i = 0; i < kPages.size(); ++i) {
    if (action == kPages.at(i)) {
      ShowPage(i);
      return;
    }
  }
  auto json = ReadPanel(8 + index, action);
  if (json.empty()) {
    ui->CallJavascriptFunctionUnsafe("cirrioError");
    return;
  }
  auto state = base::JSONReader::Read(json, base::JSON_PARSE_RFC);
  if (!state || !state->is_dict())
    return;
  bool night =
      state->GetDict()
          .FindBoolByDottedPath(index == 3 ? "settings.dark_mode" : "dark")
          .value_or(false);
  if (night != dark_)
    ToggleTheme(night);
  ui->CallJavascriptFunctionUnsafe("receiveCirrio", base::ValueView(json));
}
void Window::ToggleTheme(bool night) {
  dark_ = night;
  auto ink = night ? 0xfff2f2f0 : 0xff1d2430;
  auto paper = night ? 0xff1b1b1c : 0xfffcfdff;
  for (auto* row : {bar_.get(), tab_row_.get()}) {
    const bool top = row == tab_row_;
    auto color = night ? (top ? 0xff1d1d1e : 0xff262627)
                       : (top ? 0xffdde3eb : 0xffe8edf4);
    row->SetBackground(views::CreateSolidBackground(color));
    for (views::View* child : row->children()) {
      if (child == field_ || child == strip_)
        continue;
      auto* button = static_cast<Tool*>(child);
      const bool go = child == go_;
      auto bg = go ? ink : (top ? (night ? 0xff373738 : 0xfff2f5fa) : color);
      button->SetBgColorOverride(bg);
      button->SetStrokeColorOverride(bg);
      button->SetInk(go ? paper : ink);
    }
  }
  field_->SetBackgroundColor(paper);
  field_->SetColor(ink);
  field_->SetBorder(views::CreateEmptyBorder(gfx::Insets::VH(8, 16)));
  field_->SetBackground(views::CreateRoundedRectBackground(paper, 20));
  auto* plus = static_cast<Tool*>(plus_.get());
  plus->SetInk(ink);
  plus->SetBgColorOverride(night ? 0xff373738 : 0xfff2f5fa);
  plus->SetStrokeColorOverride(night ? 0xff434344 : 0xfff9fbff);
  Sync();
}
void Window::Select(Page* page) {
  if (active_ != page) {
    Dismiss();
    access_->SetGrant(nullptr);
    granted_ = {};
  }
  active_ = page;
  web_->SetWebContents(page);
  field_->SetText((page->GetVisibleURL() == home_url_ ||
                   page->GetVisibleURL().IsAboutBlank())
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
    strip_->SetFlexForView(t.group, tabs_.size() > 3 ? 1 : 0);
    std::u16string name = t.page->GetTitle().substr(0, 22);
    if (name.empty() || t.page->GetVisibleURL().IsAboutBlank())
      name = u"Новая";
    t.label->SetText(name);
    t.label->GetViewAccessibility().SetName(
        (t.page.get() == active_ ? u"●  " : u"") + name);
    bool active = t.page.get() == active_;
    const int style = 2 * dark_ + active;
    if (t.style == style)
      continue;
    t.style = style;
    const auto fill = dark_ ? (active ? 0xff3a3a3c : 0xff2e2e2f)
                            : (active ? 0xfffdfeff : 0xffecf0f6);
    const auto ink = dark_ ? 0xfff2f2f0 : 0xff1d2430;
    t.group->SetBackground(views::CreateRoundedRectBackground(fill, 19));
    auto* label = static_cast<views::MdTextButton*>(t.label.get());
    label->SetBgColorOverride(fill);
    label->SetStrokeColorOverride(fill);
    label->SetEnabledTextColors(ink);
    auto* close = static_cast<Tool*>(t.close.get());
    close->SetBgColorOverride(fill);
    close->SetStrokeColorOverride(fill);
    close->SetInk(ink);
    close->GetViewAccessibility().SetName(active ? u"Закрыть"
                                                 : u"Закрыть фоновую вкладку");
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
