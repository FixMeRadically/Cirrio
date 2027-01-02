#include "cirrio/window.h"
#include <windows.h>
#include <algorithm>
#include <array>
#include <map>

#include "base/command_line.h"
#include "base/functional/bind.h"
#include "base/json/json_reader.h"
#include "base/json/json_writer.h"
#include "base/memory/ref_counted_memory.h"
#include "base/path_service.h"
#include "base/no_destructor.h"
#include "base/process/launch.h"
#include "base/strings/utf_string_conversions.h"
#include "base/strings/string_number_conversions.h"
#include "ui/gfx/color_utils.h"
#include "cc/paint/paint_flags.h"
#include "components/download/public/common/download_item.h"
#include "content/public/browser/browser_context.h"
#include "content/public/browser/browser_thread.h"
#include "content/public/browser/browsing_data_remover.h"
#include "content/public/browser/download_manager.h"
#include "content/public/browser/host_zoom_map.h"
#include "content/public/browser/navigation_controller.h"
#include "content/public/browser/navigation_handle.h"
#include "content/public/browser/page_navigator.h"
#include "content/public/browser/render_frame_host.h"
#include "content/public/browser/render_widget_host_view.h"
#include "content/public/browser/spare_render_process_host_manager.h"
#include "content/public/browser/site_instance.h"
#include "content/public/browser/web_contents.h"
#include "content/public/browser/web_ui_controller.h"
#include "content/public/browser/web_ui_data_source.h"
#include "content/public/browser/webui_config.h"
#include "content/public/browser/webui_config_map.h"
#include "content/public/common/referrer.h"
#include "content/public/common/stop_find_action.h"

#include "third_party/blink/public/mojom/frame/find_in_page.mojom.h"
#include "third_party/blink/public/common/web_preferences/web_preferences.h"
#include "third_party/blink/public/mojom/css/preferred_color_scheme.mojom.h"
#include "third_party/skia/include/core/SkFont.h"
#include "third_party/skia/include/core/SkTextBlob.h"
#include "ui/accessibility/ax_mode.h"
#include "ui/base/metadata/metadata_impl_macros.h"
#include "ui/compositor/compositor.h"
#include "ui/events/event.h"
#include "ui/gfx/canvas.h"
#include "url/origin.h"
#include "ui/gfx/animation/animation.h"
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
#include "ui/views/layout/flex_layout.h"
#include "ui/views/view_class_properties.h"
#include "ui/views/widget/widget.h"
#include "ui/views/win/hwnd_util.h"

#include "ui/views/background.h"
#include "third_party/blink/public/mojom/favicon/favicon_url.mojom.h"
#include "ui/base/hit_test.h"
#include "ui/base/models/image_model.h"
#include "ui/gfx/image/image_skia_operations.h"
#include "ui/gfx/win/icon_util.h"
#include "ui/views/window/frame_view.h"

namespace cirrio {
namespace {
constexpr std::array<std::string_view, 5> kPages = {
    "home", "bookmarks", "history", "settings", "downloads"};
GURL Internal(size_t index) {
  return GURL("chrome://cirrio/" + std::string(kPages.at(index)));
}
bool IsPanelURL(const GURL& url) {
  if (!url.SchemeIs("chrome") || url.host() != "cirrio")
    return false;
  for (size_t i = 0; i < kPages.size(); ++i)
    if (url == Internal(i))
      return true;
  return false;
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
    return IsPanelURL(url);
  }
  std::unique_ptr<content::WebUIController> CreateWebUIController(
      content::WebUI* ui,
      const GURL&) override {
    return std::make_unique<Panel>(ui, action_);
  }

 private:
  Action action_;
};

constexpr int kTabRowId = 1001;
constexpr int kTabStripId = 1002;

class CirrioFrame final : public views::FrameView {
  METADATA_HEADER(CirrioFrame, views::FrameView)
 public:
  gfx::Rect GetBoundsForClientView() const override { return GetLocalBounds(); }
  gfx::Size GetMinimumSize() const override { return gfx::Size(720, 420); }
  int NonClientHitTest(const gfx::Point& point) override {
    if (!GetLocalBounds().Contains(point))
      return HTNOWHERE;
    if (!GetWidget()->IsMaximized() && !GetWidget()->IsFullscreen()) {
      int edge = GetHTComponentForFrame(point, gfx::Insets(5), 14, 14, true);
      if (edge != HTNOWHERE)
        return edge;
    }
    // Only the empty space in the strip is a caption. Keep the web page,
    // every tab and all toolbar buttons in the client area.
    // GetContentsView() includes the non-client frame itself. Resolve our
    // views in the client tree, even if a Windows hit test arrives mid-layout.
    auto* root = GetWidget()->GetClientContentsView();
    auto* row = root ? root->GetViewByID(kTabRowId) : nullptr;
    if (!row || !row->GetVisible())
      return HTCLIENT;
    auto local = views::View::ConvertPointToTarget(this, row, point);
    if (!row->GetLocalBounds().Contains(local))
      return HTCLIENT;
    for (views::View* child : row->children()) {
      if (!child->GetVisible() || !child->bounds().Contains(local))
        continue;
      if (child->GetID() != kTabStripId)
        return HTCLIENT;
      auto pos = views::View::ConvertPointToTarget(row, child, local);
      for (views::View* item : child->children())
        if (item->GetVisible() && item->bounds().Contains(pos))
          return HTCLIENT;
    }
    return HTCAPTION;
  }
};
BEGIN_METADATA(CirrioFrame)
END_METADATA

class CirrioWebView final : public views::WebView {
  METADATA_HEADER(CirrioWebView, views::WebView)
 public:
  using views::WebView::WebView;

 protected:
  gfx::NativeViewAccessible GetNativeViewAccessible() override {
    // Windows can query a newly attached page before Chromium enables
    // native AX for it. Expose the Views node until the document can
    // supply its own accessibility tree. Re-evaluate on every query.
    if (!IsWebContentsAlive() ||
        !web_contents()->GetAccessibilityMode().has_mode(ui::AXMode::kNativeAPIs))
      return views::View::GetNativeViewAccessible();
    return views::WebView::GetNativeViewAccessible();
  }
};
BEGIN_METADATA(CirrioWebView)
END_METADATA

ui::ImageModel Scaled(const SkBitmap& bmp, int size) {
  if (bmp.drawsNothing())
    return {};
  return ui::ImageModel::FromImageSkia(gfx::ImageSkiaOperations::CreateResizedImage(
      gfx::ImageSkia::CreateFrom1xBitmap(bmp), skia::ImageOperations::RESIZE_BEST,
      gfx::Size(size, size)));
}
ui::ImageModel Mark(int size) {
  static const base::NoDestructor<SkBitmap> image(IconUtil::CreateSkBitmapFromHICON(
      static_cast<HICON>(::LoadImageW(GetModuleHandleW(nullptr),
        MAKEINTRESOURCEW(101), IMAGE_ICON, 64, 64, LR_SHARED))));
  return Scaled(*image, size);
}

}  // namespace

// One observer per WebContents, including background tabs. Never ask a
// third-party icon service or keep an icon after the page is replaced.
class SiteIcon final : public content::WebContentsObserver {
 public:
  SiteIcon(content::WebContents* page, views::LabelButton* label, Window* owner)
      : WebContentsObserver(page), label_(label), owner_(owner) {}
 private:
  void PrimaryPageChanged(content::Page&) override {
    weak_.InvalidateWeakPtrs();
    previous_ = GURL();
    requests_ = 0;
    label_->SetImageModel(views::Button::STATE_NORMAL,
        web_contents()->GetLastCommittedURL().SchemeIs("chrome") ? Mark(18) : ui::ImageModel());
    Update();
  }
  void DidFinishNavigation(content::NavigationHandle* handle) override {
    if (handle && handle->IsInPrimaryMainFrame())
      Update();
  }
  void DidUpdateFaviconURL(content::RenderFrameHost* frame,
      const std::vector<blink::mojom::FaviconURLPtr>&,
      blink::mojom::FaviconUpdateReason) override {
    if (frame == web_contents()->GetPrimaryMainFrame())
      Update();
  }
  void Update() {
    const auto& page = web_contents()->GetLastCommittedURL();
    if (!page.SchemeIsHTTPOrHTTPS() || requests_ >= 8)
      return;
    for (const auto& candidate : web_contents()->GetFaviconURLs()) {
      const auto& url = candidate->icon_url;
      if (candidate->icon_type != blink::mojom::FaviconIconType::kFavicon ||
          !url.is_valid() || url.spec().size() > 65536 ||
          !(url.SchemeIs("https") || (url.SchemeIs("http") && page.SchemeIs("http")) ||
            (url.SchemeIs("data") && url.path().starts_with("image/"))))
        continue;
      if (url == previous_)
        return;
      if (!owner_->CanNavigate(url))
        continue;
      previous_ = url;
      weak_.InvalidateWeakPtrs();
      ++requests_;
      web_contents()->DownloadImage(url, true, gfx::Size(32, 32), 64, false,
          base::BindOnce(&SiteIcon::Ready, weak_.GetWeakPtr()));
      return;
    }
  }
  void Ready(int, int status, const GURL&, const std::vector<SkBitmap>& images,
             const std::vector<gfx::Size>&) {
    if (images.empty() || status >= 400)
      return;
    label_->SetImageModel(views::Button::STATE_NORMAL, Scaled(images.front(), 16));
  }
  raw_ptr<views::LabelButton> label_;
  raw_ptr<Window> owner_;
  GURL previous_;
  int requests_ = 0;
  base::WeakPtrFactory<SiteIcon> weak_{this};
};

namespace {
// Views keeps capture on the pressed label. Screen DIPs stay consistent even
// when the window crosses monitors. A lost capture must never commit a drop.
class TabButton final : public views::MdTextButton {
  METADATA_HEADER(TabButton, views::MdTextButton)
 public:
  using Drag = base::RepeatingCallback<void(gfx::Point, bool)>;
  TabButton(PressedCallback pick, Drag drag, base::RepeatingClosure close)
      : MdTextButton(std::move(pick), u"Новая"), drag_(std::move(drag)),
        close_(std::move(close)) {}
  bool OnMousePressed(const ui::MouseEvent& event) override {
    middle_ = event.IsOnlyMiddleMouseButton();
    if (middle_)
      return true;
    armed_ = event.IsOnlyLeftMouseButton();
    start_ = event.location();
    return MdTextButton::OnMousePressed(event);
  }
  bool OnMouseDragged(const ui::MouseEvent& event) override {
    if (armed_ && (dragging_ || ExceededDragThreshold(event.location() - start_))) {
      dragging_ = true;
      drag_.Run(ConvertPointToScreen(this, event.location()), false);
      return true;
    }
    return MdTextButton::OnMouseDragged(event);
  }
  void OnMouseReleased(const ui::MouseEvent& event) override {
    if (middle_) {
      middle_ = false;
      if (event.IsMiddleMouseButton() && HitTestPoint(event.location()))
        content::GetUIThreadTaskRunner({})->PostTask(FROM_HERE, close_);
      return;
    }
    armed_ = false;
    if (!dragging_) {
      MdTextButton::OnMouseReleased(event);
      return;
    }
    dragging_ = false;
    MdTextButton::OnMouseCaptureLost();
    drag_.Run(ConvertPointToScreen(this, event.location()), true);
  }
  void OnMouseCaptureLost() override {
    middle_ = false;
    armed_ = false;
    if (dragging_) {
      dragging_ = false;
      drag_.Run(gfx::Point(-100000, -100000), false);
    }
    MdTextButton::OnMouseCaptureLost();
  }
 private:
  Drag drag_;
  base::RepeatingClosure close_;
  bool middle_ = false;
  gfx::Point start_;
  bool armed_ = false;
  bool dragging_ = false;
};
BEGIN_METADATA(TabButton)
END_METADATA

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
  void Motion(bool enabled, int radius) {
    motion_ = enabled;
    radius_ = radius;
    SetCornerRadius(radius);
    SetAnimateOnStateChange(enabled);
    SetAnimationDuration(base::Milliseconds(160));
  }
  void SetInk(SkColor color) {
    ink_ = color;
    SetEnabledTextColors(color);
    SchedulePaint();
  }

 private:
  void StateChanged(ButtonState old_state) override {
    MdTextButton::StateChanged(old_state);
    SchedulePaint();
  }
  void PaintButtonContents(gfx::Canvas* canvas) override {
    MdTextButton::PaintButtonContents(canvas);
    const float progress = motion_ ? hover_animation().GetCurrentValue() : (GetState() == STATE_HOVERED ? 1.f : 0.f);
    if (progress > 0 || GetState() == STATE_PRESSED) {
      cc::PaintFlags rim;
      rim.setAntiAlias(true);
      rim.setStyle(cc::PaintFlags::kStroke_Style);
      rim.setStrokeWidth(GetState() == STATE_PRESSED ? 2.0f : 1.0f);
      rim.setColor(SkColorSetA(ink_, GetState() == STATE_PRESSED ? 164 : static_cast<int>(105 * progress)));
      gfx::RectF rim_bounds(GetLocalBounds());
      rim_bounds.Inset(GetState() == STATE_PRESSED ? 3.f : 2.f - progress);
      canvas->sk_canvas()->drawRoundRect(
          SkRect::MakeLTRB(rim_bounds.x(), rim_bounds.y(), rim_bounds.right(),
                           rim_bounds.bottom()),
          radius_, radius_, rim);
    }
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
  bool motion_ = true;
  int radius_ = 17;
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
  kShutdown,
  kPin,
  kMoveLeft,
  kMoveRight,
  kDuplicate,
  kMoveTo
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
  // The domain feed worker can finish after the last window has closed.
  HMODULE pin = nullptr;
  CHECK(::GetModuleHandleExW(
      GET_MODULE_HANDLE_EX_FLAG_PIN,
      exe.Append(L"cirrio_controller.dll").value().c_str(), &pin));
  dispatch_ = reinterpret_cast<decltype(dispatch_)>(
      library_.GetFunctionPointer("cirrio_dispatch_v1"));
  CHECK(dispatch_);
  profile_ = reinterpret_cast<decltype(profile_)>(
      library_.GetFunctionPointer("cirrio_profile_v1"));
  CHECK(profile_);
  panel_ = reinterpret_cast<decltype(panel_)>(
      library_.GetFunctionPointer("cirrio_page_v1"));
  CHECK(panel_);
  popup_ = reinterpret_cast<decltype(popup_)>(
      library_.GetFunctionPointer("cirrio_popup_v1"));
  CHECK(popup_);
  if (ReadPanel(15, "").empty()) {
    LOG(ERROR) << "Cirrio could not unlock the Native profile";
    return;
  }
  using Files = std::map<std::string, scoped_refptr<base::RefCountedString>>;
  Files files;
  for (uint32_t i = 0; i < 2 * kPages.size(); i++) {
    auto body = ReadPanel(i, "");
    CHECK(!body.empty());
    files.emplace(
        std::string(kPages.at(i % kPages.size())) +
            (i >= kPages.size() ? ".js" : ""),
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
  tab_row_->SetID(kTabRowId);
  bar_ = root->AddChildView(std::make_unique<views::BoxLayoutView>());
  for (auto* row : {tab_row_.get(), bar_.get()}) {
    row->SetInsideBorderInsets(gfx::Insets::VH(row == bar_ ? 7 : 9, 14));
    row->SetBetweenChildSpacing(7);
    row->SetCrossAxisAlignment(views::BoxLayout::CrossAxisAlignment::kCenter);
  }
  auto add = [this](views::BoxLayoutView* row, std::u16string_view label,
                    void (Window::*action)()) {
    auto* button = row->AddChildView(std::make_unique<views::MdTextButton>(
        base::BindRepeating(action, base::Unretained(this)), label));
    Polish(button);
    return button;
  };
  auto tool = [](views::View* row, std::u16string_view name,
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
  RefreshSettings();
  auto* brand =
      tool(tab_row_, u"Cirrio", private_ ? u"Приватно" : u"Cirrio", page(0));
  brand->SetImageModel(views::Button::STATE_NORMAL, Mark(24));
  brand->SetImageLabelSpacing(6);
  brand->SetMinSize(gfx::Size(private_ ? 118 : 100, 38));
  brand->SetMaxSize(gfx::Size(private_ ? 118 : 100, 38));
  strip_ = tab_row_->AddChildView(std::make_unique<views::View>());
  strip_->SetID(kTabStripId);
  strip_->SetLayoutManager(std::make_unique<views::FlexLayout>())
      ->SetCrossAxisAlignment(views::LayoutAlignment::kCenter);
  tab_row_->SetFlexForView(strip_, 1);
  plus_ = tool(strip_, u"Новая вкладка", u"\ue710", bind(&Window::NewBlank));
  list_button_ =
      tool(tab_row_, u"Список вкладок", u"\ue70d", bind(&Window::TabList));
  tool(tab_row_, u"Вернуть", u"\ue7a7", bind(&Window::Reopen));
  tool(tab_row_, u"Свернуть", u"\ue921", base::BindRepeating(
      [](Window* w) { w->widget_->Minimize(); }, base::Unretained(this)));
  tool(tab_row_, u"Развернуть или восстановить", u"\ue922", base::BindRepeating(
      [](Window* w) {
        if (w->widget_->IsMaximized())
          w->widget_->Restore();
        else
          w->widget_->Maximize();
      }, base::Unretained(this)));
  tool(tab_row_, u"Закрыть окно", u"\ue8bb", base::BindRepeating(
      &Window::RequestClose, weak_.GetWeakPtr()));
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
  menu_button_ = tool(bar_, u"Меню", u"\ue712", bind(&Window::OpenMenu));
  ToggleTheme(dark_);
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
  find_row_ = root->AddChildView(std::make_unique<views::BoxLayoutView>());
  find_row_->SetInsideBorderInsets(gfx::Insets::VH(6, 12));
  find_row_->SetBetweenChildSpacing(8);
  query_ = find_row_->AddChildView(std::make_unique<views::Textfield>());
  query_->set_controller(this);
  query_->SetShouldDoLearning(false);
  query_->GetViewAccessibility().SetName(u"Найти на странице");
  find_row_->SetFlexForView(query_, 1);
  matches_ = find_row_->AddChildView(std::make_unique<views::Label>());
  add(find_row_, u"Предыдущее", &Window::FindPrevious);
  add(find_row_, u"Следующее", &Window::FindNext);
  add(find_row_, u"Готово", &Window::EndSearch);
  find_row_->SetVisible(false);
  web_ = root->AddChildView(std::make_unique<CirrioWebView>(context));
  web_->SetBackground(views::CreateSolidBackground(dark_ ? 0xff1b1b1c : 0xfffcfdff));
  root->SetFlexForView(web_, 1);
  delegate_.SetContentsView(std::move(root));
  delegate_.SetHasWindowSizeControls(true);
  delegate_.SetTitle(u"Cirrio");
  delegate_.SetIcon(Mark(16));
  delegate_.SetAppIcon(Mark(32));
  delegate_.SetFrameViewFactory(base::BindRepeating(
      [](views::Widget*) -> std::unique_ptr<views::FrameView> {
        return std::make_unique<CirrioFrame>();
      }));
  delegate_.RegisterWindowClosingCallback(
      base::BindOnce(&Window::Closing, base::Unretained(this)));
  widget_ = std::make_unique<views::Widget>();
  views::Widget::InitParams params(
      views::Widget::InitParams::CLIENT_OWNS_WIDGET);
  params.bounds = gfx::Rect(80, 80, 1050, 710);
  const bool inactive =
      ::GetEnvironmentVariableW(L"CIRRIO_SHOW_INACTIVE", nullptr, 0) != 0;
  if (inactive)
    params.activatable = views::Widget::InitParams::Activatable::kNo;
  params.remove_standard_frame = true;
  widget_->set_frame_type(views::Widget::FrameType::kForceCustom);
  params.delegate = &delegate_;
  widget_->Init(std::move(params));
  auto* focus = widget_->GetFocusManager();
  for (auto key : {ui::VKEY_T, ui::VKEY_TAB, ui::VKEY_R, ui::VKEY_O, ui::VKEY_K,
                   ui::VKEY_N, ui::VKEY_G, ui::VKEY_OEM_PLUS})
    focus->RegisterAccelerator(
        ui::Accelerator(key, ui::EF_CONTROL_DOWN | ui::EF_SHIFT_DOWN),
        ui::AcceleratorManager::kHighPriority, this);
  for (auto key :
       {ui::VKEY_T,   ui::VKEY_W,        ui::VKEY_R,        ui::VKEY_L,
        ui::VKEY_TAB, ui::VKEY_F,        ui::VKEY_D,        ui::VKEY_H,
        ui::VKEY_PRIOR, ui::VKEY_NEXT,   ui::VKEY_E,
        ui::VKEY_J,   ui::VKEY_M,        ui::VKEY_OEM_PLUS, ui::VKEY_OEM_MINUS,
        ui::VKEY_ADD, ui::VKEY_SUBTRACT, ui::VKEY_0,        ui::VKEY_1,
        ui::VKEY_2,   ui::VKEY_3,        ui::VKEY_4,        ui::VKEY_5,
        ui::VKEY_6,   ui::VKEY_7,        ui::VKEY_8,        ui::VKEY_9})
    focus->RegisterAccelerator(ui::Accelerator(key, ui::EF_CONTROL_DOWN),
                               ui::AcceleratorManager::kHighPriority, this);
  for (auto key : {ui::VKEY_LEFT, ui::VKEY_RIGHT, ui::VKEY_C, ui::VKEY_F, ui::VKEY_HOME})
    focus->RegisterAccelerator(ui::Accelerator(key, ui::EF_ALT_DOWN),
                               ui::AcceleratorManager::kHighPriority, this);
  focus->RegisterAccelerator(ui::Accelerator(ui::VKEY_F3, ui::EF_SHIFT_DOWN),
                             ui::AcceleratorManager::kHighPriority, this);
  for (auto key : {ui::VKEY_F3, ui::VKEY_F5, ui::VKEY_F6, ui::VKEY_ESCAPE})
    focus->RegisterAccelerator(ui::Accelerator(key, ui::EF_NONE),
                               ui::AcceleratorManager::kNormalPriority, this);
  if (inactive)
    widget_->ShowInactive();
  else
    widget_->Show();
}
bool Window::Start() {
  if (!web_)
    return false;
  // Start the sandboxed renderer before restoring the first tab. This lets
  // the initial Cirrio page reuse a ready process on a cold launch.
  content::SpareRenderProcessHostManager::Get().WarmupSpare(context_);
  RestoreSession();
  upkeep_.Start(FROM_HERE, base::Seconds(2),
                base::BindRepeating(
                    [](Window* w) {
                      w->SaveSession();
                      w->TrackDownloads();
                      w->ReadPanel(23, "");
                    },
                    base::Unretained(this)));
  return true;
}

Window::~Window() {
  if (web_)
    Closing();
}

// Closing the window immediately after replacing a home tab can destroy
// the GPU channel while Viz still has commands for the previous surface.
// Wait for a compositor frame without the web surface, with a deadline
// for occluded windows. No page script participates in the handshake.
void Window::RequestClose() {
  if (closing_ || !web_)
    return;
  closing_ = true;
  upkeep_.Stop();
  SaveSession();
  auto* compositor = widget_->GetCompositor();
  if (!compositor || !widget_->IsVisible()) {
    CommitClose();
    return;
  }
  // Present a frame without the web surface before destroying its renderer.
  // Keep the tabs alive until Closing(). Occluded windows may not present.
  close_deadline_.Start(FROM_HERE, base::Milliseconds(750),
                        base::BindOnce(&Window::CommitClose, weak_.GetWeakPtr()));
  // A title (notably on a TLS error page) can reach the toolbar before
  // the renderer has even submitted its first frame. Drain those commands
  // before making the WebView invisible; hidden views cannot submit frames.
  auto* page = awaiting_panel_ ? nullptr : active_.get();
  if (page && page->GetPrimaryMainFrame()->IsRenderFrameLive()) {
    page->GetPrimaryMainFrame()->InsertVisualStateCallback(base::BindOnce(
        [](base::WeakPtr<Window> self, bool) {
          content::GetUIThreadTaskRunner({})->PostTask(
              FROM_HERE, base::BindOnce(&Window::DetachForClose, self));
        }, weak_.GetWeakPtr()));
  } else {
    DetachForClose();
  }
}

void Window::DetachForClose() {
  if (!web_ || !close_deadline_.IsRunning())
    return;
  auto* compositor = widget_->GetCompositor();
  if (!compositor || !widget_->IsVisible()) {
    CommitClose();
    return;
  }
  web_->SetVisible(false);
  web_->SetWebContents(nullptr);
  compositor->RequestSuccessfulPresentationTimeForNextFrame(base::BindOnce(
      [](base::WeakPtr<Window> self, const viz::FrameTimingDetails&) {
        if (self && self->close_deadline_.IsRunning())
          content::GetUIThreadTaskRunner({})->PostTask(
              FROM_HERE, base::BindOnce(&Window::CommitClose, self));
      }, weak_.GetWeakPtr()));
  widget_->GetRootView()->SchedulePaint();
}

void Window::CommitClose() {
  close_deadline_.Stop();
  if (web_)
    widget_->Close();
}

void Window::Closing() {
  closing_ = true;
  close_deadline_.Stop();
  if (!web_)
    return;
  widget_->GetFocusManager()->UnregisterAccelerators(this);
  upkeep_.Stop();
  query_->set_controller(nullptr);
  query_ = nullptr;
  matches_ = nullptr;
  find_row_ = nullptr;
  list_button_ = menu_button_ = nullptr;
  SaveSession();
  TrackDownloads();
  Dismiss();
  access_->SetGrant(nullptr);
  prompt_ = nullptr;
  profile_row_ = nullptr;
  site_ = nullptr;
  bookmark_ = password_ = forget_ = nullptr;
  prompt_text_ = nullptr;
  approve_ = nullptr;
  web_->SetVisible(false);
  web_->SetWebContents(nullptr);
  Observe(nullptr);
  active_ = nullptr;
  previous_panel_.reset();
  for (auto& page : retiring_)
    page->SetDelegate(nullptr);
  retiring_.clear();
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
  if (closing_ && op != kShutdown)
    return;
  // Keep one usable tab at all times. Closing the final tab returns to the
  // Cirrio home page instead of destroying the browser window.
  if (op == kClose && tabs_.size() == 1 && active_ &&
      (!id || tabs_.front().id == id)) {
    if (active_->GetVisibleURL() != home_url_ ||
        active_->GetLastCommittedURL() != home_url_) {
      ShowPage(0);
    } else {
      field_->RequestFocus();
    }
    return;
  }
  Message msg{id, op, 0, 0, {}};
  if (text.size() > msg.text.size())
    return;
  std::ranges::copy(text, msg.text.begin());
  msg.size = static_cast<uint32_t>(text.size());
  if (!dispatch_(&msg))
    return;
  CHECK_LE(msg.size, msg.text.size());
  switch (msg.op) {
    case kPin:
    case kMoveLeft:
    case kMoveRight:
    case kMoveTo: {
      auto from = std::ranges::find(tabs_, msg.id, &Tab::id);
      size_t to = msg.flags & 0xffff;
      CHECK(from != tabs_.end() && to < tabs_.size());
      pins_ = msg.flags >> 16;
      if (msg.op == kPin)
        from->folder = 0;
      auto tab = std::move(*from);
      tabs_.erase(from);
      strip_->ReorderChildView(tab.group, to);
      tabs_.insert(tabs_.begin() + to, std::move(tab));
      if (msg.op != kMoveTo)
        PackFolders();
      break;
    }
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
        if (restoring_) {
          // A persisted website replaces the not-yet-loaded home placeholder.
          auto tab = std::ranges::find_if(tabs_, [this](const Tab& t) {
            return t.page.get() == active_;
          });
          if (tab != tabs_.end())
            tab->deferred_home = false;
        } else {
          web_->RequestFocus();
        }
        if (!LeavePanel(target))
          active_->GetController().LoadURL(target, content::Referrer(),
                                           ui::PAGE_TRANSITION_TYPED, {});
      }
      break;
    }
    case kClose:
    case kSelect: {
      auto next = std::ranges::find(tabs_, msg.id, &Tab::id);
      CHECK(next != tabs_.end());
      auto old = std::ranges::find_if(tabs_, [this, id](const auto& t) {
        return id ? t.id == id : t.page.get() == active_;
      });
      if (active_ != next->page.get())
        Select(next->page.get());
      if (msg.op == kClose) {
        CHECK(old != tabs_.end());
        auto retiring = std::move(old->page);
        if (static_cast<size_t>(old - tabs_.begin()) < pins_)
          --pins_;
        auto group = strip_->RemoveChildViewT(old->group);
        tabs_.erase(old);
        Retire(std::move(retiring));
        RefreshTabFolders();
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

// A fast Ctrl+T / Ctrl+W may land between creating the WebUI widget and
// binding its compositor endpoints. Detach the tab immediately, but let
// Chromium finish the internal document and acknowledge ClosePage first.
void Window::Retire(std::unique_ptr<Page> page) {
  if (!page)
    return;
  page->SetDelegate(nullptr);
  if (!IsPanelURL(page->GetVisibleURL()) || retiring_.size() >= 12)
    return;
  auto* raw = page.get();
  retiring_.push_back(std::move(page));
  raw->SetDelegate(this);
  content::GetUIThreadTaskRunner({})->PostDelayedTask(
      FROM_HERE, base::BindOnce(&Window::FinishRetiring, weak_.GetWeakPtr(),
                                raw->GetWeakPtr()), base::Seconds(3));
  // A fixed delay can expire while Viz is still sampling the old WebUI.
  // Wait for the replacement renderer and a presented frame. The bounded
  // fallback above also covers hidden windows and cancelled navigations.
  if (!active_ || !active_->GetPrimaryMainFrame()->IsRenderFrameLive())
    return;
  active_->GetPrimaryMainFrame()->InsertVisualStateCallback(base::BindOnce(
      [](base::WeakPtr<Window> self, base::WeakPtr<Page> outgoing,
         bool rendered) {
        if (!self || self->closing_ || !outgoing || !rendered || !self->web_ ||
            !self->widget_->GetCompositor())
          return;
        self->widget_->GetCompositor()->RequestSuccessfulPresentationTimeForNextFrame(
            base::BindOnce(
                [](base::WeakPtr<Page> page, const viz::FrameTimingDetails&) {
                  if (page && !page->IsLoading())
                    page->ClosePage();
                }, outgoing));
        self->web_->SchedulePaint();
      }, weak_.GetWeakPtr(), raw->GetWeakPtr()));
}
void Window::CloseContents(Page* source) {
  content::GetUIThreadTaskRunner({})->PostTask(
      FROM_HERE, base::BindOnce(&Window::FinishRetiring, weak_.GetWeakPtr(),
                                source->GetWeakPtr()));
}
void Window::FinishRetiring(base::WeakPtr<Page> page) {
  if (!page)
    return;
  auto it = std::ranges::find(retiring_, page.get(), &std::unique_ptr<Page>::get);
  if (it != retiring_.end()) {
    (*it)->SetDelegate(nullptr);
    retiring_.erase(it);
  }
}

// Viz may still sample the outgoing WebUI surface when the next document
// commits. Preserve history and keep the old contents until presentation.
// Sites with exit handlers always follow Chromium's normal navigation path.
bool Window::LeavePanel(const GURL& target) {
  const auto& from = active_->GetLastCommittedURL();
  const bool to_panel = IsPanelURL(target) && from.SchemeIsHTTPOrHTTPS() &&
                        !active_->NeedToFireBeforeUnloadOrUnloadEvents();
  // Returning from a site to a Cirrio panel is safe as a regular navigation.
  // Replacing WebContents here can leave a committed WebUI without an
  // attached accessibility tree on some Chromium renderer schedules.
  if (to_panel)
    return false;
  if ((!target.SchemeIsHTTPOrHTTPS() && !IsPanelURL(target)) ||
      (!IsPanelURL(from) && !to_panel) ||
      active_->GetController().GetPendingEntry() || !CanNavigate(target))
    return false;
  auto it = std::ranges::find_if(
      tabs_, [this](const Tab& t) { return t.page.get() == active_; });
  if (it == tabs_.end())
    return false;
  Page::CreateParams params(context_);
  params.initially_hidden = true;
  params.site_instance = content::SiteInstance::CreateForURL(context_, target);
  auto replacement = Page::Create(params);
  replacement->GetController().CopyStateFrom(&active_->GetController(), false);
  replacement->SetAudioMuted(active_->IsAudioMuted());
  replacement->SetPageBaseBackgroundColor(dark_ ? 0xff1b1b1c : 0xfffcfdff);
  ApplyPageTheme(replacement.get());
  replacement->SetDelegate(this);
  active_->SetDelegate(nullptr);
  ++surface_epoch_;
  Retire(std::move(previous_panel_));
  previous_panel_ = std::move(it->page);
  it->page = std::move(replacement);
  it->icons = std::make_unique<SiteIcon>(it->page.get(), it->label, this);
  it->page->GetController().LoadURL(target, content::Referrer(),
                                    ui::PAGE_TRANSITION_TYPED, {});
  Select(it->page.get());
  if (to_panel) {
    previous_panel_->SetAudioMuted(true);
    // Bounds retention if a hidden window never presents a new frame.
    content::GetUIThreadTaskRunner({})->PostDelayedTask(
        FROM_HERE, base::BindOnce(
            [](base::WeakPtr<Window> self, uint64_t epoch) {
              if (self && !self->closing_ && self->surface_epoch_ == epoch)
                self->Retire(std::move(self->previous_panel_));
            }, weak_.GetWeakPtr(), surface_epoch_), base::Seconds(1));
  }
  return true;
}
void Window::DidFirstVisuallyNonEmptyPaint() {
  if (!previous_panel_ || !widget_->GetCompositor())
    return;
  widget_->GetCompositor()->RequestSuccessfulPresentationTimeForNextFrame(
      base::BindOnce(
          [](base::WeakPtr<Window> self, uint64_t epoch,
             const viz::FrameTimingDetails&) {
            if (self && !self->closing_ && self->surface_epoch_ == epoch)
              self->Retire(std::move(self->previous_panel_));
          },
          weak_.GetWeakPtr(), surface_epoch_));
}

void Window::NewTab(const GURL& url, uint64_t id) {
  const GURL target = url.IsAboutBlank() ? home_url_ : url;
  Page::CreateParams params(context_);
  params.initially_hidden = true;
  // Let the first home navigation take the warmed sandbox renderer. Restored
  // placeholders stay renderer-free until their tab is selected.
  if (restoring_)
    params.desired_renderer_state = Page::CreateParams::kNoRendererProcess;
  auto page = Page::Create(params);
  auto* item = page.get();
  AttachTab(std::move(page), id);
  // Restored placeholders in collapsed groups may never be opened. Avoid
  // creating a WebUI renderer and compositor surfaces for each one on startup.
  if (restoring_ && target == home_url_) {
    tabs_.back().deferred_home = true;
  } else {
    item->GetController().LoadURL(target, content::Referrer(),
                                  ui::PAGE_TRANSITION_TYPED, {});
  }
  Select(item);
}

void Window::AttachTab(std::unique_ptr<Page> page, uint64_t id) {
  page->SetPageBaseBackgroundColor(dark_ ? 0xff1b1b1c : 0xfffcfdff);
  ApplyPageTheme(page.get());
  page->SetDelegate(this);
  auto* item = page.get();
  auto* group = strip_->AddChildViewAt(std::make_unique<views::BoxLayoutView>(),
                                       tabs_.size());
  group->SetProperty(views::kMarginsKey, gfx::Insets::TLBR(0, 0, 0, 6));
  group->SetProperty(views::kFlexBehaviorKey,
      views::FlexSpecification(views::MinimumFlexSizeRule::kScaleToZero,
                               views::MaximumFlexSizeRule::kPreferred));
  group->SetPreferredSize(gfx::Size(206, 38));
  group->SetInsideBorderInsets(gfx::Insets::VH(2, 4));
  group->SetCrossAxisAlignment(views::BoxLayout::CrossAxisAlignment::kCenter);
  auto* chip = group->AddChildView(std::make_unique<views::MdTextButton>(
      base::BindRepeating(&Window::ToggleFolder, weak_.GetWeakPtr(), id), u"2"));
  chip->SetCustomPadding(gfx::Insets());
  chip->SetMinSize(gfx::Size(26, 26));
  chip->SetMaxSize(gfx::Size(26, 26));
  chip->SetCornerRadius(13);
  chip->SetVisible(false);
  auto* label = group->AddChildView(std::make_unique<TabButton>(
      base::BindRepeating(&Window::Pick, base::Unretained(this), id),
      base::BindRepeating(&Window::DragTab, weak_.GetWeakPtr(), id),
      base::BindRepeating(&Window::Command, weak_.GetWeakPtr(), kClose, id,
                          std::string_view())));
  label->SetCustomPadding(gfx::Insets::VH(4, 9));
  label->SetMinSize(gfx::Size(12, 34));
  group->SetFlexForView(label, 1);
  auto* close = group->AddChildView(std::make_unique<Tool>(
      base::BindRepeating(&Window::Command, weak_.GetWeakPtr(), kClose, id,
                          std::string_view()),
      u"Закрыть", u"\ue711"));
  label->SetImageLabelSpacing(7);
  label->SetHorizontalAlignment(gfx::ALIGN_LEFT);
  tabs_.push_back({id, std::move(page), label, group, close, chip,
                   std::make_unique<SiteIcon>(item, label, this)});
  RefreshTabFolders();
}

Page* Window::AdoptLink(Page* source, std::unique_ptr<Page> page,
                        const GURL& target, WindowOpenDisposition disposition,
                        bool gesture) {
  if (!source || source != active_ || !gesture || !page ||
      !source->GetLastCommittedURL().SchemeIsHTTPOrHTTPS() ||
      !target.SchemeIsHTTPOrHTTPS() || !CanNavigate(target) ||
      page->GetBrowserContext() != context_)
    return nullptr;
  using D = WindowOpenDisposition;
  if (disposition != D::kNewForegroundTab && disposition != D::kNewBackgroundTab &&
      disposition != D::kNewWindow && disposition != D::kNewPopup)
    return nullptr;
  Message msg{0, kOpen, 0, 0, {}};
  if (!dispatch_(&msg) || msg.op != kOpen)
    return nullptr;
  auto* item = page.get();
  AttachTab(std::move(page), msg.id);
  if (disposition == D::kNewBackgroundTab) {
    auto old = std::ranges::find_if(tabs_, [source](const Tab& t) {
      return t.page.get() == source;
    });
    if (old != tabs_.end())
      Command(kSelect, old->id);
  } else {
    Select(item);
  }
  return item;
}

Page* Window::AddNewContents(Page* source, std::unique_ptr<Page> page,
                             const GURL& target, WindowOpenDisposition disposition,
                             const blink::mojom::WindowFeatures&, bool gesture,
                             bool* blocked) {
  auto* result = AdoptLink(source, std::move(page), target, disposition, gesture);
  if (blocked)
    *blocked = !result;
  return result;
}

Page* Window::OpenURLFromTab(Page* source, const content::OpenURLParams& params,
    base::OnceCallback<void(content::NavigationHandle&)> callback) {
  if (!source || source != active_ || !params.url.SchemeIsHTTPOrHTTPS() ||
      !CanNavigate(params.url))
    return nullptr;
  Page* target = source;
  if (params.disposition != WindowOpenDisposition::kCurrentTab) {
    if (!params.user_gesture)
      return nullptr;
    Page::CreateParams create(context_);
    create.initially_hidden = true;
    create.site_instance = params.source_site_instance;
    target = AdoptLink(source, Page::Create(create), params.url,
                       params.disposition, params.user_gesture);
    if (!target)
      return nullptr;
  }
  auto handle = target->GetController().LoadURLWithParams(
      content::NavigationController::LoadURLParams(params));
  if (callback && handle)
    std::move(callback).Run(*handle);
  return target;
}

void Window::PrimaryMainFrameRenderProcessGone(base::TerminationStatus) {
  if (!web_ || !active_)
    return;
  Dismiss();
  access_->SetGrant(nullptr);
  granted_ = {};
  Sync();
}

std::string Window::ReadPanel(uint32_t op, const std::string& action) const {
  // Avoid allocating a multi-megabyte WebUI response for small status calls.
  size_t capacity = 2 * 1024 * 1024;
  if (op == 12)
    capacity = 12 * 1024 * 1024;
  if (op == 17 || op == 18 || op == 19 || op == 20 || op == 21 || op == 23)
    capacity = 16;
  if (op == 22)
    capacity = 8192;
  std::string result(capacity, '\0');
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
  const auto url = Internal(i);
  if (!LeavePanel(url))
    active_->GetController().LoadURL(url, content::Referrer(),
                                     ui::PAGE_TRANSITION_TYPED, {});
}
void Window::PageAction(content::WebUI* ui, const base::ListValue& args) {
  if (closing_ || !active_ || ui->GetWebContents() != active_ ||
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
  const bool pick = (index == 3 && (action == "import-bookmarks" ||
                                    action == "import-history" ||
                                    action == "import-browser-profile" ||
                                    action == "import-passwords" ||
                                    action == "backup-profile" ||
                                    action == "restore-profile")) ||
                    ((index == 3 || index == 4) && action == "pick-folder");
  if (pick) {
    auto doc = ui->GetRenderFrameHost()->GetWeakDocumentPtr();
    auto owner =
        reinterpret_cast<uintptr_t>(views::HWNDForWidget(widget_.get()));
    ReadPanel(20, std::to_string(owner) + ":" + action);
    if (!active_ || !doc.AsRenderFrameHostIfValid() ||
        doc.AsRenderFrameHostIfValid() != active_->GetPrimaryMainFrame())
      return;
  }
  auto json = ReadPanel(10 + index, pick ? "sync" : action);
  if (json.empty()) {
    ui->CallJavascriptFunctionUnsafe("cirrioError");
    return;
  }
  auto state = base::JSONReader::Read(json, base::JSON_PARSE_RFC);
  if (!state || !state->is_dict())
    return;
  const bool styling = action.starts_with("visual:") || action.starts_with("studio:");
  if ((index >= 3 && action != "sync") || styling)
    RefreshSettings();
  if (const auto* effect = state->GetDict().FindString("effect")) {
    ApplyEffect(*effect);
    if (!active_ || active_->IsLoading())
      return;
  }
  bool night =
      state->GetDict()
          .FindBoolByDottedPath(index >= 3 ? "settings.dark_mode" : "dark")
          .value_or(false);
  const bool repaint = night != dark_ || styling || action == "reset" || pick ||
                       action.starts_with("accent");
  if (repaint)
    ToggleTheme(night);
  if (repaint || (index == 3 && action != "sync") || action.starts_with("board:")) {
    // Refresh matching, already committed WebUI documents while they are
    // hidden. Waiting until visibilitychange would expose an empty frame and
    // restart the entrance animations. Serialize each panel at most once.
    std::array<std::string, kPages.size()> snapshots;
    for (const auto& tab : tabs_) {
      auto* page = tab.page.get();
      if (page == active_ || page->IsLoading() ||
          !IsPanelURL(page->GetLastCommittedURL()))
        continue;
      auto* panel = page->GetWebUI();
      if (!panel || panel->GetRenderFrameHost() != page->GetPrimaryMainFrame() ||
          !panel->CanCallJavascript())
        continue;
      for (size_t i = 0; i < kPages.size(); ++i) {
        if (page->GetLastCommittedURL() != Internal(i))
          continue;
        auto& snapshot = snapshots.at(i);
        if (snapshot.empty())
          snapshot = ReadPanel(10 + i, "sync");
        if (snapshot.empty())
          panel->CallJavascriptFunctionUnsafe("invalidateCirrio");
        else
          panel->CallJavascriptFunctionUnsafe("receiveCirrio", base::ValueView(snapshot));
        break;
      }
    }
  }
  ui->CallJavascriptFunctionUnsafe("receiveCirrio", base::ValueView(json));
}
void Window::ToggleTheme(bool night) {
  dark_ = night;
  auto ink = night ? 0xfff2f2f0 : 0xff1d2430;
  // Only accept the validated 24-bit RGB value from the profile controller.
  constexpr std::array<std::array<SkColor,2>,10> accents = {{
      {0xff1d2430, 0xfff2f2f0}, {0xff00684b, 0xff75efc6},
      {0xff6134a2, 0xffc9b0ff}, {0xff9b4c00, 0xfffcc171},
      {0xff006678, 0xff7dddea}, {0xffa62857, 0xffffaac6},
      {0xff234ab0, 0xffa6c0ff}, {0xff48691e, 0xffc8eb91},
      {0xff9f4126, 0xffffb398}, {0xff802f78, 0xffefb7ea}}};
  const SkColor accent = custom_accent_ >= 0
      ? 0xff000000u | static_cast<SkColor>(custom_accent_)
      : accents.at(palette_).at(night);
  for (auto& t : tabs_)
    t.style = -1;
  auto paper = night ? 0xff1b1b1c : 0xfffcfdff;
  for (auto& tab : tabs_) {
    tab.page->SetPageBaseBackgroundColor(paper);
    ApplyPageTheme(tab.page.get());
  }
  for (auto* row : {bar_.get(), tab_row_.get()}) {
    const bool top = row == tab_row_;
    const auto color = night ? 0xff222223 : 0xffe2e6ec;
    row->SetBackground(views::CreateSolidBackground(color));
    for (views::View* child : row->children()) {
      if (child == field_ || child == strip_)
        continue;
      auto* button = static_cast<Tool*>(child);
      const bool go = child == go_;
      auto bg = go ? accent : (top ? (night ? 0xff323233 : 0xfff2f5fa) : color);
      button->SetBgColorOverride(bg);
      button->Motion(motion_, tool_radius_);
      button->SetStrokeColorOverride(outline_ ? accent : top ? (night ? 0xff444446 : 0xfffcfdff) : bg);
      button->SetInk(go ? color_utils::GetColorWithMaxContrast(accent) : ink);
    }
  }
  field_->SetBackgroundColor(paper);
  if (web_)
    web_->SetBackground(views::CreateSolidBackground(paper));
  field_->SetColor(ink);
  field_->SetBorder(views::CreateEmptyBorder(gfx::Insets::VH(8, 16)));
  field_->SetBackground(views::CreateRoundedRectBackground(paper, tool_radius_ + 2));
  auto* plus = static_cast<Tool*>(plus_.get());
  plus->Motion(motion_, tool_radius_);
  plus->SetInk(accent);
  plus->SetStrokeColorOverride(outline_ ? accent : night ? 0xff444446 : 0xfffcfdff);
  plus->SetBgColorOverride(night ? 0xff303032 : 0xfff2f5fa);
  plus->SetStrokeColorOverride(night ? 0xff434344 : 0xfff9fbff);
  Sync();
}
void Window::ApplyPageTheme(content::WebContents* page) {
  if (!page)
    return;
  if (auto* view = page->GetRenderWidgetHostView())
    view->SetBackgroundColor(dark_ ? 0xff1b1b1c : 0xfffcfdff);
  auto prefs = page->GetOrCreateWebPreferences();
  prefs.preferred_color_scheme =
      dark_ ? blink::mojom::PreferredColorScheme::kDark
            : blink::mojom::PreferredColorScheme::kLight;
  // Keep the explicit Cirrio theme consistent on sites that do not provide
  // their own dark stylesheet. Chromium applies this algorithmically without
  // changing page storage or network data.
  prefs.force_dark_mode_enabled = dark_;
  page->SetWebPreferences(prefs);
}
void Window::Select(Page* page) {
  if (active_ != page) {
    EndSearch();
    Dismiss();
    access_->SetGrant(nullptr);
    granted_ = {};
  }
  active_ = page;
  if (restoring_)
    return;
  for (auto& tab : tabs_) {
    if (tab.page.get() == page && tab.deferred_home) {
      tab.deferred_home = false;
      page->GetController().LoadURL(home_url_, content::Referrer(),
                                    ui::PAGE_TRANSITION_TYPED, {});
      break;
    }
  }
  RefreshTabFolders();
  Observe(page);
  // AttachTab, LeavePanel and ToggleTheme already set renderer preferences.
  // Only the platform view may have changed while this tab was hidden.
  if (auto* view = page->GetRenderWidgetHostView())
    view->SetBackgroundColor(dark_ ? 0xff1b1b1c : 0xfffcfdff);
  // Do not show the transient RenderWidgetHost. UpdateScreenRects can race
  // with its teardown before the initial WebUI commit. CopyStateFrom can
  // populate the last committed URL without creating a live document.
  awaiting_panel_ = IsPanelURL(page->GetVisibleURL()) &&
                    (page->GetLastCommittedURL().is_empty() ||
                     page->GetController().GetPendingEntry());
  web_->SetWebContents(awaiting_panel_ ? nullptr : page);
  if (awaiting_panel_) {
    // Some WebUI commits do not emit PrimaryPageChanged after CopyStateFrom.
    // Keep the transition blank-free, but never leave the native shell with
    // no attached page if that callback is coalesced.
    content::GetUIThreadTaskRunner({})->PostDelayedTask(
        FROM_HERE,
        base::BindOnce(
            [](base::WeakPtr<Window> self, Page* candidate) {
              if (!self || self->closing_ || self->active_ != candidate ||
                  !self->awaiting_panel_)
                return;
              self->awaiting_panel_ = false;
              self->web_->SetWebContents(candidate);
              self->web_->RequestFocus();
              self->Sync();
            },
            weak_.GetWeakPtr(), page),
        base::Milliseconds(350));
  }

  field_->SetText((page->GetVisibleURL() == home_url_ ||
                   page->GetVisibleURL().IsAboutBlank())
                      ? std::u16string()
                      : base::UTF8ToUTF16(page->GetVisibleURL().spec()));
  if (!awaiting_panel_)
    web_->RequestFocus();
  Sync();
}

void Window::PrimaryPageChanged(content::Page&) {
  if (closing_ || !active_ || !web_)
    return;
  // A cross-process commit can replace the view after ApplyPageTheme.
  if (auto* view = active_->GetRenderWidgetHostView())
    view->SetBackgroundColor(dark_ ? 0xff1b1b1c : 0xfffcfdff);
  if (!awaiting_panel_)
    return;
  awaiting_panel_ = false;
  web_->SetWebContents(active_);
  Sync();
}

void Window::CloseTab() {
  Command(kClose);
}

void Window::Sync() {
  if (closing_ || !active_)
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
  const auto visible_count = std::ranges::count_if(tabs_, [](const Tab& t){ return t.group->GetVisible(); });
  const int tab_width = visible_count > 32 ? 88 : visible_count > 16 ? 122 :
                        visible_count > 8 ? 156 : 206;
  if (tab_width != tab_width_) {
    tab_width_ = tab_width;
    for (auto& tab : tabs_)
      tab.group->SetPreferredSize(gfx::Size(tab_width_, 38));
  }
  for (auto& t : tabs_) {
    std::u16string name = t.page->GetTitle().substr(0, 22);
    if (t.page->IsCrashed())
      name = u"Сбой вкладки · F5";
    if (name.empty() || t.page->GetVisibleURL().IsAboutBlank())
      name = t.deferred_home ? u"Новая вкладка" : u"Новая";
    if (static_cast<size_t>(&t - tabs_.data()) < pins_)
      name = u"◆ " + name;
    if (t.label->GetText() != name)
      t.label->SetText(name);
    t.label->GetViewAccessibility().SetName(
        (t.page.get() == active_ ? u"●  " : u"") + name);
    bool active = t.page.get() == active_;
    const bool target = highlight_ == t.id;
    const int style = 64 * target + 4 * t.folder + 2 * dark_ + active;
    if (t.style == style)
      continue;
    t.style = style;
    // Each tab design has its own radius and selected/unselected surfaces.
    struct TabSkin {
      int radius;
      SkColor normal, selected, dark, dark_selected;
    };
    constexpr std::array<TabSkin,10> skins = {{
        {16,0xffecf0f6,0xfffdfeff,0xff2e2e2f,0xff444446},
        {0,0xffdde3eb,0xffc2d5ee,0xff1d1d1e,0xff414853},
        {18,0xffdde3eb,0xffffffff,0xff1d1d1e,0xff444446},
        {7,0xffd0d7e0,0xfffbfbfc,0xff282829,0xff515152},
        {3,0xffdde3eb,0xffeef2f6,0xff1d1d1e,0xff343435},
        {5,0xffd4dae2,0xff303640,0xff262627,0xffefefee},
        {12,0xffcdd6e0,0xffedf5ff,0xff282828,0xff464951},
        {19,0xffebeff5,0xff2c3240,0xff383839,0xffececee},
        {10,0xffcfd9ec,0xff26344a,0xff272932,0xff445570},
        {14,0xffe6eef7,0xffc1e6f4,0xff2a2e32,0xff375763}}};
    const auto& skin = skins.at(tab_style_);
    const auto fill = target ? (dark_ ? 0xff405d57 : 0xffc7efe4) : dark_ ? (active ? skin.dark_selected : skin.dark)
                            : (active ? skin.selected : skin.normal);
    const auto ink = SkColorGetR(fill) < 128 ? 0xfff2f2f0 : 0xff1d2430;
    t.group->SetBackground(views::CreateRoundedRectBackground(fill, skin.radius));
    constexpr std::array<SkColor,6> marks = {
        0xff669ade,0xffac8ae6,0xff42b79c,0xffedac59,0xffee8ba8,0xff6abbcc};
    const auto mark = marks.at((std::max(1, t.folder)-1) % marks.size());
    const auto edge = target ? 0xff2eb695 : t.folder ? mark : (dark_ ? 0xff676768 : 0xffffffff);
    t.group->SetBorder(views::CreateRoundedRectBorder(1, skin.radius, (active || t.folder || target) ? edge : fill));
    auto* chip = static_cast<views::MdTextButton*>(t.chip.get());
    chip->SetBgColorOverride(mark);
    chip->SetStrokeColorOverride(mark);
    chip->SetEnabledTextColors(0xff141820);
    auto* label = static_cast<views::MdTextButton*>(t.label.get());
    label->SetCornerRadius(skin.radius);
    label->SetBgColorOverride(fill);
    label->SetStrokeColorOverride(fill);
    label->SetEnabledTextColors(ink);
    auto* close = static_cast<Tool*>(t.close.get());
    close->Motion(motion_, skin.radius);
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
    // A replacement panel can carry the old navigation entry while its new
    // WebUI renderer commits. Attach it as soon as the commit is observable,
    // even if PrimaryPageChanged was coalesced by Chromium.
    if (page == active_ && awaiting_panel_ && IsPanelURL(page->GetLastCommittedURL()) &&
        !page->GetController().GetPendingEntry()) {
      awaiting_panel_ = false;
      web_->SetWebContents(page);
      web_->RequestFocus();
    }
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
  auto key = accelerator.key_code();
  if (key >= ui::VKEY_1 && key <= ui::VKEY_9) {
    std::vector<uint64_t> visible;
    for (const auto& t : tabs_)
      if (t.group->GetVisible())
        visible.push_back(t.id);
    size_t i = key == ui::VKEY_9 ? visible.size() - 1
                                 : static_cast<size_t>(key - ui::VKEY_1);
    if (i < visible.size())
      Pick(visible[i]);
    return true;
  }
  switch (accelerator.key_code()) {
    case ui::VKEY_HOME:
      ShowPage(0);
      break;
    case ui::VKEY_F3:
      if (!find_row_->GetVisible() || query_->GetText().empty())
        ShowFind();
      else
        SearchPage(!accelerator.IsShiftDown());
      break;
    case ui::VKEY_G:
      TabList();
      break;
    case ui::VKEY_F:
      if (accelerator.IsAltDown())
        OpenMenu();
      else
        ShowFind();
      break;
    case ui::VKEY_C:
      MenuAction(151);
      break;
    case ui::VKEY_O:
      ShowPage(1);
      break;
    case ui::VKEY_N:
      MenuAction(144);
      break;
    case ui::VKEY_K:
      Command(kDuplicate);
      break;
    case ui::VKEY_M:
      MenuAction(139);
      break;
    case ui::VKEY_H:
      ShowPage(2);
      break;
    case ui::VKEY_D:
      ToggleBookmark();
      break;
    case ui::VKEY_J:
      Downloads();
      break;
    case ui::VKEY_OEM_PLUS:
    case ui::VKEY_ADD:
      UpdateZoom(1);
      break;
    case ui::VKEY_OEM_MINUS:
    case ui::VKEY_SUBTRACT:
      UpdateZoom(-1);
      break;
    case ui::VKEY_0:
      UpdateZoom(0);
      break;
    case ui::VKEY_ESCAPE:
      if (find_row_->GetVisible())
        EndSearch();
      else if (prompt_->GetVisible() || profile_row_->GetVisible())
        Dismiss();
      else if (active_->IsLoading())
        active_->Stop();
      else
        return false;
      break;
    case ui::VKEY_T:
      Command(accelerator.IsShiftDown() ? kReopen : kOpen);
      break;
    case ui::VKEY_W:
      CloseTab();
      break;
    case ui::VKEY_F5:
    case ui::VKEY_R:
      if (accelerator.IsShiftDown())
        MenuAction(148);
      else
        Reload();
      break;
    case ui::VKEY_F6:
    case ui::VKEY_E:
    case ui::VKEY_L:
      field_->RequestFocus();
      field_->SelectAll(false);
      break;
    case ui::VKEY_PRIOR:
    case ui::VKEY_NEXT:
    case ui::VKEY_TAB: {
      const auto current = std::ranges::find_if(tabs_, [this](const Tab& t) {
        return t.page.get() == active_;
      });
      if (current == tabs_.end())
        return true;
      size_t i = current - tabs_.begin();
      for (size_t step = 0; step < tabs_.size(); ++step) {
        const bool backwards = accelerator.IsShiftDown() || key == ui::VKEY_PRIOR;
        i = (i + (backwards ? tabs_.size() - 1 : 1)) % tabs_.size();
        if (tabs_[i].group->GetVisible()) {
          Pick(tabs_[i].id);
          break;
        }
      }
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
  if (source == field_ && key.type() == ui::EventType::kKeyPressed &&
      key.key_code() == ui::VKEY_DOWN && !key.IsAltDown() &&
      !key.IsControlDown() && !key.IsShiftDown() &&
      !field_->GetText().empty()) {
    auto text = base::UTF16ToUTF8(field_->GetText());
    auto suggestion = ReadPanel(22, text);
    if (!suggestion.empty() && suggestion.starts_with(text)) {
      field_->SetText(base::UTF8ToUTF16(suggestion));
      return true;
    }
  }
  if (key.type() != ui::EventType::kKeyPressed ||
      key.key_code() != ui::VKEY_RETURN)
    return false;
  if (source == query_)
    SearchPage(!key.IsShiftDown());
  else if (key.IsAltDown() && !field_->GetText().empty())
    Command(kOpen, 0, base::UTF16ToUTF8(field_->GetText()));
  else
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
          L"Cirrio",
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
void Window::OpenMenu() {
  Popup(false);
}
void Window::TabList() {
  Popup(true);
}
void Window::Popup(bool list) {
  if (menu_open_ || !active_)
    return;
  auto anchor = (list ? list_button_ : menu_button_)->GetBoundsInScreen();
  auto hwnd = views::HWNDForWidget(widget_.get());
  const auto dpi = ::GetDpiForWindow(hwnd);
  RECT bounds;
  if (!dpi || !::GetWindowRect(hwnd, &bounds))
    return;
  auto window = widget_->GetWindowBoundsInScreen();
  POINT pos{bounds.left + ::MulDiv(anchor.right() - window.x(), dpi, 96),
            bounds.top + ::MulDiv(anchor.bottom() - window.y(), dpi, 96)};
  base::DictValue info;
  info.Set("x", static_cast<int>(pos.x));
  info.Set("y", static_cast<int>(pos.y) + 8);
  info.Set("muted", active_->IsAudioMuted());
  base::ListValue names, groups;
  for (size_t i = 0; i < tabs_.size(); i++) {
    if (tabs_[i].page.get() == active_) {
      info.Set("active", static_cast<int>(i));
      info.Set("pin", i < pins_);
      info.Set("tab_folder", tabs_[i].folder);
    }
    groups.Append(tabs_[i].folder);
    names.Append(base::UTF16ToUTF8(tabs_[i].page->GetTitle().substr(0, 55)));
  }
  info.Set("tabs", std::move(names));
  info.Set("groups", std::move(groups));
  info.Set("can_collect", active_->GetLastCommittedURL().SchemeIsHTTPOrHTTPS());
  auto json = base::WriteJson(info);
  Message msg{reinterpret_cast<uintptr_t>(hwnd), list ? 1u : 0u, 0, 0, {}};
  if (!json || json->size() > msg.text.size())
    return;
  msg.size = static_cast<uint32_t>(json->size());
  std::ranges::copy(*json, msg.text.begin());
  auto doc = active_->GetPrimaryMainFrame()->GetWeakDocumentPtr();
  menu_open_ = true;
  auto command = popup_(&msg);
  menu_open_ = false;
  if (active_ &&
      doc.AsRenderFrameHostIfValid() == active_->GetPrimaryMainFrame())
    MenuAction(command);
}
void Window::CloseGroup(bool right) {
  std::vector<uint64_t> ids;
  bool seen = !right;
  for (size_t i = 0; i < tabs_.size(); i++) {
    if (tabs_[i].page.get() == active_)
      seen = true;
    else if (seen && i >= pins_ && tabs_[i].group->GetVisible())
      ids.push_back(tabs_[i].id);
  }
  for (auto id : ids)
    Command(kClose, id);
}
void Window::RefreshTabFolders() {
  std::array<int, kMaxTabs + 1> counts = {};
  std::array<uint64_t, kMaxTabs + 1> leaders = {};
  for (auto& tab : tabs_) {
    const int f = tab.folder;
    if (!f)
      continue;
    ++counts.at(f);
    if (!leaders.at(f) || (collapsed_.at(f) && tab.page.get() == active_))
      leaders.at(f) = tab.id;
  }
  for (size_t i = 1; i <= kMaxTabs; ++i)
    if (counts.at(i) < 2)
      collapsed_.at(i) = false;
  for (auto& tab : tabs_) {
    if (counts.at(tab.folder) < 2)
      tab.folder = 0;
    const int f = tab.folder;
    const bool leader = f && tab.id == leaders.at(f);
    tab.group->SetVisible(!collapsed_.at(f) || leader);
    tab.chip->SetVisible(leader);
    if (leader) {
      auto count = base::NumberToString16(counts.at(f));
      tab.chip->SetText(count);
      std::u16string hint = collapsed_.at(f) ? u"Развернуть папку" : u"Свернуть папку";
      hint += u" · " + count;
      tab.chip->SetTooltipText(hint);
      tab.chip->GetViewAccessibility().SetName(hint);
    }
  }
}

void Window::ToggleFolder(uint64_t id) {
  auto it = std::ranges::find(tabs_, id, &Tab::id);
  if (it == tabs_.end() || !it->folder)
    return;
  auto& state = collapsed_.at(it->folder);
  state = !state;
  RefreshTabFolders();
  Sync();
  SaveSession();
}

// Keep the Rust order, native view order and persisted session identical.
// Never call the controller with a borrowed iterator across a reorder.
void Window::PackFolders() {
  std::vector<uint64_t> order;
  for (const auto& tab : tabs_) {
    if (std::ranges::contains(order, tab.id))
      continue;
    order.push_back(tab.id);
    if (tab.folder)
      for (const auto& other : tabs_)
        if (other.folder == tab.folder && other.id != tab.id)
          order.push_back(other.id);
  }
  for (size_t i = pins_; i < order.size(); ++i) {
    if (tabs_[i].id == order[i])
      continue;
    Command(kMoveTo, order[i], base::NumberToString(i));
  }
  RefreshTabFolders();
  Sync();
  SaveSession();
}

void Window::DragTab(uint64_t id, gfx::Point point, bool drop) {
  auto from = std::ranges::find(tabs_, id, &Tab::id);
  if (from == tabs_.end() || static_cast<size_t>(from - tabs_.begin()) < pins_)
    return;
  uint64_t target = 0;
  bool empty = strip_->GetBoundsInScreen().Contains(point) &&
               !plus_->GetBoundsInScreen().Contains(point);
  for (size_t i = 0; i < tabs_.size(); ++i) {
    const auto& t = tabs_[i];
    if (!t.group->GetVisible() || !t.group->GetBoundsInScreen().Contains(point))
      continue;
    empty = false;
    if (i >= pins_ && t.id != id)
      target = t.id;
    break;
  }
  if (highlight_ != (drop ? 0 : target)) {
    highlight_ = drop ? 0 : target;
    Sync();
  }
  if (!drop)
    return;
  if (!target) {
    if (empty && from->folder) {
      from->folder = 0;
      PackFolders();
    }
    return;
  }
  auto to = std::ranges::find(tabs_, target, &Tab::id);
  if (to == tabs_.end())
    return;
  if (!to->folder) {
    int available = 1;
    while (available <= static_cast<int>(kMaxTabs) &&
           std::ranges::contains(tabs_, available, &Tab::folder))
      ++available;
    if (available > static_cast<int>(kMaxTabs))
      return;
    to->folder = available;
  }
  from->folder = to->folder;
  collapsed_.at(to->folder) = false;
  PackFolders();
  Pick(id);
  SaveSession();
}
void Window::MenuAction(uint32_t command) {
  if (!active_)
    return;
  if (command >= 200 && command - 200 < tabs_.size()) {
    Pick(tabs_[command - 200].id);
    return;
  }
  switch (command) {
    case 104:
      NewBlank();
      break;
    case 106:
      CloseTab();
      break;
    case 113:
      ShowPage(3);
      break;
    case 114:
      Downloads();
      break;
    case 118:
      Reopen();
      break;
    case 122:
      Command(kDuplicate);
      break;
    case 126:
      ToggleBookmark();
      break;
    case 127:
      ShowPage(2);
      break;
    case 128:
      ShowAccess();
      break;
    case 129:
      ShowProfile();
      break;
    case 130:
      ShowFind();
      break;
    case 135:
      UpdateZoom(1);
      break;
    case 136:
      UpdateZoom(-1);
      break;
    case 137:
      UpdateZoom(0);
      break;
    case 139:
      active_->SetAudioMuted(!active_->IsAudioMuted());
      break;
    case 141:
      ShowPage(1);
      break;
    case 142:
      Command(kPin);
      break;
    case 143:
      Command(kMoveLeft);
      break;
    case 152:
      Command(kMoveRight);
      break;
    case 180: {
      const auto origin = url::Origin::Create(active_->GetLastCommittedURL());
      if (origin.opaque() || !active_->GetLastCommittedURL().SchemeIsHTTPOrHTTPS())
        break;
      int f = 1;
      while (f <= static_cast<int>(kMaxTabs) &&
             std::ranges::contains(tabs_, f, &Tab::folder))
        ++f;
      std::vector<uint64_t> matches;
      for (size_t i = pins_; i < tabs_.size(); ++i)
        if (url::Origin::Create(tabs_[i].page->GetLastCommittedURL()) == origin)
          matches.push_back(tabs_[i].id);
      if (f <= static_cast<int>(kMaxTabs) && matches.size() > 1) {
        for (auto& t : tabs_)
          if (std::ranges::contains(matches, t.id))
            t.folder = f;
        PackFolders();
      }
      break;
    }
    case 181:
    case 182: {
      auto current = std::ranges::find_if(tabs_, [this](const Tab& t) {
        return t.page.get() == active_;
      });
      if (current == tabs_.end() || !current->folder)
        break;
      const int f = current->folder;
      for (auto& t : tabs_)
        if (t.folder == f && (command == 182 || t.page.get() == active_))
          t.folder = 0;
      PackFolders();
      break;
    }
    case 144: {
      base::CommandLine cmd(
          base::CommandLine::ForCurrentProcess()->GetProgram());
      cmd.AppendSwitch("private-session");
      base::LaunchProcess(cmd, base::LaunchOptions());
      break;
    }
    case 148:
      active_->GetController().Reload(content::ReloadType::BYPASSING_CACHE,
                                      true);
      break;
    case 149:
      CloseGroup(true);
      break;
    case 150:
      CloseGroup(false);
      break;
    case 151: {
      const auto& url = active_->GetLastCommittedURL();
      Message msg{
          reinterpret_cast<uintptr_t>(views::HWNDForWidget(widget_.get())),
          151,
          0,
          0,
          {}};
      if (url.SchemeIsHTTPOrHTTPS() && url.spec().size() <= msg.text.size()) {
        msg.size = static_cast<uint32_t>(url.spec().size());
        std::ranges::copy(url.spec(), msg.text.begin());
        popup_(&msg);
      }
      break;
    }
    default:
      break;
  }
}
void Window::UpdateZoom(int delta) {
  double current = content::HostZoomMap::GetZoomLevel(active_);
  content::HostZoomMap::SetZoomLevel(
      active_, delta ? std::clamp(current + delta, -6.0, 8.0) : 0.0);
}
void Window::ShowFind() {
  find_row_->SetVisible(true);
  query_->RequestFocus();
  query_->SelectAll(false);
}
void Window::FindNext() {
  SearchPage(true);
}
void Window::FindPrevious() {
  SearchPage(false);
}
void Window::SearchPage(bool forward) {
  if (!active_)
    return;
  std::u16string q(query_->GetText());
  if (q.empty())
    return;
  auto options = blink::mojom::FindOptions::New();
  options->forward = forward;
  options->new_session = q != last_query_;
  last_query_ = q;
  active_->Find(q, std::move(options), true, [this](int id) { find_id_ = id; });
}
void Window::DidReceiveFindReply(int id,
                                 int count,
                                 const gfx::Rect&,
                                 int ordinal,
                                 bool) {
  if (matches_ && id == find_id_)
    matches_->SetText(base::UTF8ToUTF16(std::to_string(std::max(0, ordinal)) +
                                        " / " +
                                        std::to_string(std::max(0, count))));
}
void Window::EndSearch() {
  if (!find_row_ || !find_row_->GetVisible())
    return;
  if (active_)
    active_->StopFinding(content::STOP_FIND_ACTION_CLEAR_SELECTION);
  find_row_->SetVisible(false);
  matches_->SetText(u"");
  last_query_.clear();
  find_id_ = -1;
  if (web_)
    web_->RequestFocus();
}
void Window::RefreshSettings() {
  auto config = base::JSONReader::Read(ReadPanel(15, ""), base::JSON_PARSE_RFC);
  if (!config || !config->is_dict())
    return;
  const auto& d = config->GetDict();
  auto choice = [&d](const char* key, std::initializer_list<std::string_view> names) {
    const auto* token = d.FindString(key);
    int index = 0;
    for (auto name : names) {
      if (token && *token == name)
        return index;
      ++index;
    }
    return 0;
  };
  motion_ = d.FindBool("motion").value_or(true) && gfx::Animation::ShouldRenderRichAnimation();
  tab_style_ = choice("tabs", {"card","underline","floating","segmented","minimal","rail","stack","dots","wide","glass"});
  palette_ = choice("accent", {"slate","mint","violet","amber","ocean","rose","cobalt","moss","clay","plum"});
  custom_accent_ = d.FindInt("accentCustom").value_or(-1);
  if (custom_accent_ > 0xffffff)
    custom_accent_ = -1;
  constexpr std::array<int,10> radii = {17,11,0,18,4,6,9,2,14,7};
  tool_radius_ = radii.at(choice("shapes", {"round","soft","square","pill","cut","hex","leaf","diamond","blob","notch"}));
  outline_ = choice("buttons", {"glass","outline","neon"}) != 0;
  private_ = d.FindBool("private").value_or(false);
  https_only_ = d.FindBool("https").value_or(true);
  restore_ = d.FindBool("restore").value_or(false) && !private_;
  if (!restore_)
    last_session_.clear();
  folder_ = base::FilePath();
  if (d.FindBool("allow").value_or(false)) {
    if (auto* path = d.FindString("path"))
      folder_ = base::FilePath::FromUTF8Unsafe(*path).NormalizePathSeparators();
  }
  if (!widget_)
    dark_ = d.FindBool("dark").value_or(false);
}
bool Window::CanNavigate(const GURL& url) const {
  if (!url.SchemeIsHTTPOrHTTPS())
    return true;
  return !(url.has_username() || url.has_password() ||
           (https_only_ && url.SchemeIs("http") &&
            url.host() != "127.0.0.1")) &&
         ReadPanel(21, url.spec()) == "ok";
}
base::FilePath Window::DownloadDirectory() const {
  return folder_;
}
void Window::SaveSession() {
  if (!restore_ || restoring_ || !active_)
    return;
  base::ListValue urls;
  int index = 0;
  for (const auto& t : tabs_) {
    if (t.page.get() == active_)
      index = static_cast<int>(urls.size());
    const auto& url = t.page->GetLastCommittedURL();
    urls.Append(url.SchemeIs("https") && url.spec().size() <= 8192 ? url.spec()
                                                                   : "");
  }
  base::DictValue state;
  state.Set("tabs", std::move(urls));
  state.Set("active", index);
  state.Set("pins", static_cast<int>(pins_));
  base::ListValue folders;
  for (const auto& tab : tabs_)
    folders.Append(tab.folder);
  state.Set("groups", std::move(folders));
  base::ListValue folded;
  for (size_t i = 1; i <= kMaxTabs; ++i)
    if (collapsed_.at(i))
      folded.Append(static_cast<int>(i));
  state.Set("folded", std::move(folded));
  auto json = base::WriteJson(state);
  if (json && *json != last_session_ && ReadPanel(17, *json) == "ok")
    last_session_ = *json;
}
void Window::RestoreSession() {
  restoring_ = true;
  Command(kInit);
  auto state = base::JSONReader::Read(ReadPanel(16, ""), base::JSON_PARSE_RFC);
  if (state && state->is_dict()) {
    auto* urls = state->GetDict().FindList("tabs");
    if (urls && !urls->empty()) {
      for (size_t i = 0; i < urls->size() && i < kMaxTabs; i++) {
        if (i)
          Command(kOpen);
        const auto& row = (*urls)[i];
        if (row.is_string() && !row.GetString().empty())
          Command(kGo, 0, row.GetString());
      }
      size_t count = state->GetDict().FindInt("pins").value_or(0);
      for (size_t i = 0; i < count && i < tabs_.size(); i++)
        Command(kPin, tabs_[i].id);
      size_t index = state->GetDict().FindInt("active").value_or(0);
      if (index < tabs_.size())
        Pick(tabs_[index].id);
      if (const auto* groups = state->GetDict().FindList("groups")) {
        for (size_t i = pins_; i < tabs_.size() && i < groups->size(); ++i)
          if ((*groups)[i].is_int() && (*groups)[i].GetInt() >= 0 &&
              (*groups)[i].GetInt() <= static_cast<int>(kMaxTabs))
            tabs_[i].folder = (*groups)[i].GetInt();
        if (const auto* folded = state->GetDict().FindList("folded"))
          for (const auto& f : *folded)
            if (f.is_int() && f.GetInt() >= 1 &&
                f.GetInt() <= static_cast<int>(kMaxTabs))
              collapsed_.at(f.GetInt()) = true;
        PackFolders();
      }
    }
  }
  restoring_ = false;
  if (active_)
    Select(active_);
}
void Window::ToggleBookmark() {
  if (!active_ || active_->IsLoading())
    return;
  const auto& url = active_->GetLastCommittedURL();
  if (!url.SchemeIsHTTPOrHTTPS() ||
      active_->GetPrimaryMainFrame()->IsErrorDocument())
    return;
  base::DictValue data;
  data.Set("title", base::UTF16ToUTF8(active_->GetTitle().substr(0, 80)));
  data.Set("url", url.spec());
  auto result = ReadPanel(18, base::WriteJson(data).value_or(""));
  Dismiss();
  shown_ = active_->GetPrimaryMainFrame()->GetWeakDocumentPtr();
  prompt_text_->SetText(result == "added" ? u"Страница добавлена в закладки"
                        : result == "removed"
                            ? u"Закладка удалена"
                            : u"Не удалось сохранить этот адрес");
  approve_->SetVisible(false);
  prompt_->SetVisible(true);
}
void Window::ApplyEffect(const std::string& effect) {
  if (effect == "revoke") {
    access_->SetGrant(nullptr);
    granted_ = {};
    return;
  }
  if (effect == "cookies" || effect == "cache") {
    using R = content::BrowsingDataRemover;
    context_->GetBrowsingDataRemover()->Remove(
        base::Time(), base::Time::Max(),
        effect == "cookies" ? R::DATA_TYPE_COOKIES : R::DATA_TYPE_CACHE,
        R::ORIGIN_TYPE_UNPROTECTED_WEB);
    return;
  }
  auto pos = effect.find(':');
  if (pos == std::string::npos)
    return;
  auto cmd = effect.substr(0, pos);
  auto arg = effect.substr(pos + 1);
  if (cmd == "retry") {
    if (GURL(arg).SchemeIs("https"))
      Command(kGo, 0, arg);
    return;
  }
  auto* item = context_->GetDownloadManager()->GetDownloadByGuid(arg);
  if (!item || item->GetState() != download::DownloadItem::IN_PROGRESS)
    return;
  if (cmd == "cancel")
    item->Cancel(true);
  else if (cmd == "pause")
    item->Pause();
  else if (cmd == "resume" && item->IsPaused())
    item->Resume(true);
  TrackDownloads();
}
void Window::TrackDownloads() {
  content::DownloadManager::DownloadVector items;
  context_->GetDownloadManager()->GetAllDownloads(&items);
  for (auto& ptr : items) {
    auto* item = ptr.get();
    const auto& file = item->GetTargetFilePath();
    if (file.empty() || !item->GetURL().SchemeIsHTTPOrHTTPS())
      continue;
    auto& last = tracked_[item->GetGuid()];
    if (last == "done")
      continue;
    base::DictValue row;
    row.Set("guid", item->GetGuid());
    row.Set("suggestedFilename", file.BaseName().AsUTF8Unsafe());
    row.Set("url", item->GetURL().spec());
    row.Set("totalBytes",
            static_cast<double>(std::max<int64_t>(0, item->GetTotalBytes())));
    row.Set("receivedBytes", static_cast<double>(item->GetReceivedBytes()));
    row.Set("paused", item->IsPaused());
    switch (item->GetState()) {
      case download::DownloadItem::COMPLETE:
        row.Set("filePath", file.AsUTF8Unsafe());
        row.Set("state", "completed");
        break;
      case download::DownloadItem::CANCELLED:
        row.Set("state", "canceled");
        break;
      case download::DownloadItem::IN_PROGRESS:
        row.Set("state", "inProgress");
        break;
      default:
        LOG(WARNING) << "Cirrio download interrupted "
                     << static_cast<int>(item->GetLastReason());
        row.Set("state", "interrupted");
        row.Set("reason", "write");
    }
    auto data = base::WriteJson(row);
    if (data && last != *data && ReadPanel(19, *data) == "ok")
      last = item->GetState() == download::DownloadItem::IN_PROGRESS ? *data
                                                                     : "done";
  }
}
void Window::Downloads() {
  TrackDownloads();
  ShowPage(4);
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
