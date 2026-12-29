#include <shlobj.h>
#include <windows.h>
#include "base/command_line.h"
#include "base/files/scoped_temp_dir.h"
#include "base/logging.h"
#include "base/logging/logging_settings.h"
#include "base/memory/ref_counted_memory.h"
#include "base/path_service.h"
#include "base/run_loop.h"
#include "base/uuid.h"
#include "base/win/win_util.h"
#include "cirrio/window.h"
#include "content/public/app/content_main.h"
#include "content/public/app/content_main_delegate.h"
#include "content/public/app/sandbox_helper_win.h"
#include "content/public/browser/browser_context.h"
#include "content/public/browser/browser_main_parts.h"
#include "content/public/browser/content_browser_client.h"
#include "content/public/browser/download_item_utils.h"
#include "content/public/browser/download_manager_delegate.h"
#include "content/public/browser/navigation_handle.h"
#include "content/public/browser/navigation_throttle.h"
#include "content/public/browser/navigation_throttle_registry.h"
#include "content/public/browser/permission_controller_delegate.h"
#include "content/public/browser/permission_request_description.h"
#include "content/public/browser/zoom_level_delegate.h"
#include "content/public/common/content_client.h"
#include "sandbox/win/src/sandbox_types.h"
#include "ui/base/l10n/l10n_util.h"
#include "ui/base/resource/resource_bundle.h"
#include "ui/display/screen.h"
#include "ui/views/layout/layout_provider.h"
#include "ui/views/views_delegate.h"
#include "ui/views/widget/desktop_aura/desktop_native_widget_aura.h"
#include "ui/views/widget/desktop_aura/desktop_screen.h"
#include "ui/wm/core/wm_state.h"

#include "content/public/browser/permission_status_subscription.h"
#include "content/public/browser/render_frame_host.h"
#include "content/public/browser/web_contents.h"
namespace cirrio {
class Permissions final : public content::PermissionControllerDelegate,
                          public Access {
  using Result = content::PermissionResult;
  using Descriptor = blink::mojom::PermissionDescriptorPtr;
  using Status = blink::mojom::PermissionStatus;

  content::WeakDocumentPtr grant_;
  static bool Geo(const Descriptor& d) {
    return d &&
           (d->name == blink::mojom::PermissionName::GEOLOCATION ||
            d->name == blink::mojom::PermissionName::GEOLOCATION_APPROXIMATE);
  }
  static Result GeoResult(bool allowed) {
    if (!allowed)
      return Result(Status::DENIED);
    return Result(Status::GRANTED, content::PermissionStatusSource::UNSPECIFIED,
                  GeolocationSetting{PermissionOption::kAllowed,
                                     PermissionOption::kAllowed});
  }

 public:
  bool IsGranted(content::RenderFrameHost* frame) const override {
    return frame && frame == grant_.AsRenderFrameHostIfValid() &&
           frame->IsInPrimaryMainFrame() && !frame->IsErrorDocument() &&
           content::WebContents::FromRenderFrameHost(frame)->GetVisibility() ==
               content::Visibility::VISIBLE;
  }
  void SetGrant(content::RenderFrameHost* frame) override {
    auto* previous = grant_.AsRenderFrameHostIfValid();
    if (frame == previous)
      return;
    grant_ = frame ? frame->GetWeakDocumentPtr() : content::WeakDocumentPtr();
    if (!subscriptions())
      return;
    std::vector<base::OnceClosure> changes;
    for (content::PermissionController::SubscriptionsMap::iterator it(
             subscriptions());
         !it.IsAtEnd(); it.Advance()) {
      auto* sub = it.GetCurrentValue();
      if (!sub || !Geo(sub->permission_descriptor))
        continue;
      auto* owner = content::RenderFrameHost::FromID(sub->render_process_id,
                                                     sub->render_frame_id);
      if (!owner || (owner != frame && owner != previous))
        continue;
      auto result = GeoResult(IsGranted(owner));
      sub->permission_result = result;
      changes.push_back(base::BindOnce(sub->callback, result, false));
    }
    for (auto& change : changes)
      std::move(change).Run();
  }
  void RequestPermissionsFromCurrentDocument(
      content::RenderFrameHost* frame,
      const content::PermissionRequestDescription& request,
      base::OnceCallback<void(const std::vector<Result>&)> reply) override {
    std::vector<Result> results;
    for (const auto& d : request.permissions)
      results.push_back(GeoResult(Geo(d) && IsGranted(frame)));
    std::move(reply).Run(results);
  }
  Status GetPermissionStatus(const Descriptor&,
                             const GURL&,
                             const GURL&) override {
    return Status::DENIED;
  }
  Result GetPermissionResultForOriginWithoutContext(
      const Descriptor&,
      const url::Origin&,
      const url::Origin&) override {
    return Result(Status::DENIED);
  }
  Result GetPermissionResultForCurrentDocument(const Descriptor& d,
                                               content::RenderFrameHost* frame,
                                               bool) override {
    return GeoResult(Geo(d) && IsGranted(frame));
  }
  Result GetPermissionResultForWorker(const Descriptor&,
                                      content::RenderProcessHost*,
                                      const GURL&) override {
    return Result(Status::DENIED);
  }
  void ResetPermission(blink::PermissionType,
                       const GURL&,
                       const GURL&) override {
    SetGrant(nullptr);
  }
};

// The target name is local and unique. Never use a server-supplied path,
// executable extension, or forced download location.
class Downloads final : public content::DownloadManagerDelegate {
 public:
  void GetNextId(content::DownloadIdCallback callback) override {
    std::move(callback).Run(next_++);
  }
  bool DetermineDownloadTarget(
      download::DownloadItem* item,
      download::DownloadTargetCallback* callback) override {
    auto* page = content::DownloadItemUtils::GetWebContents(item);
    const auto& url = item->GetURL();
    const auto mime = item->GetMimeType();
    std::string ext;
    if (mime == "text/plain")
      ext = "txt";
    if (mime == "image/png")
      ext = "png";
    if (mime == "image/jpeg")
      ext = "jpg";
    if (mime == "video/webm")
      ext = "webm";
    if (!window || !page || ext.empty() ||
        window->DownloadDirectory().empty() ||
        !item->GetForcedFilePath().empty() || item->GetTotalBytes() <= 0 ||
        item->GetTotalBytes() > 100 * 1024 * 1024 ||
        item->GetOriginalUrl() != url ||
        !page->GetPrimaryMainFrame()->GetLastCommittedOrigin().IsSameOriginWith(
            url)) {
      std::move(*callback).Run(download::DownloadTargetInfo());
      return true;
    }
    auto path = window->DownloadDirectory().AppendASCII(
        "Cirrio-" + base::Uuid::GenerateRandomV4().AsLowercaseString() + "." +
        ext);
    window->AskDownload(page, url, path,
                        base::BindOnce(
                            [](download::DownloadTargetCallback done,
                               base::FilePath file, bool accepted) {
                              download::DownloadTargetInfo result;
                              if (accepted) {
                                result.target_path = file;
                                result.intermediate_path =
                                    file.AddExtension(L"crdownload");
                              }
                              std::move(done).Run(std::move(result));
                            },
                            std::move(*callback), path));
    return true;
  }
  raw_ptr<Window> window = nullptr;

 private:
  uint32_t next_ = download::DownloadItem::kInvalidId + 1;
};

// A separate in-memory context. Never reuse the installed browser's profile.
class Context final : public content::BrowserContext {
 public:
  explicit Context(base::FilePath root) : root_(std::move(root)) {}
  ~Context() override {
    NotifyWillBeDestroyed();
    ShutdownStoragePartitions();
  }
  std::unique_ptr<content::ZoomLevelDelegate> CreateZoomLevelDelegate(
      const base::FilePath&) override {
    return nullptr;
  }
  base::FilePath GetPath() const override { return root_; }
  Access* access() { return &permissions_; }
  bool IsOffTheRecord() override { return true; }
  content::PermissionControllerDelegate* GetPermissionControllerDelegate()
      override {
    return &permissions_;
  }
  content::DownloadManagerDelegate* GetDownloadManagerDelegate() override {
    return &downloads;
  }
  Downloads downloads;
  content::BrowserPluginGuestManager* GetGuestManager() override {
    return nullptr;
  }
  storage::SpecialStoragePolicy* GetSpecialStoragePolicy() override {
    return nullptr;
  }
  content::PlatformNotificationService* GetPlatformNotificationService()
      override {
    return nullptr;
  }
  content::PushMessagingService* GetPushMessagingService() override {
    return nullptr;
  }
  content::StorageNotificationService* GetStorageNotificationService()
      override {
    return nullptr;
  }
  content::SSLHostStateDelegate* GetSSLHostStateDelegate() override {
    return nullptr;
  }
  content::ReduceAcceptLanguageControllerDelegate*
  GetReduceAcceptLanguageControllerDelegate() override {
    return nullptr;
  }
  content::ClientHintsControllerDelegate* GetClientHintsControllerDelegate()
      override {
    return nullptr;
  }
  content::BackgroundFetchDelegate* GetBackgroundFetchDelegate() override {
    return nullptr;
  }
  content::BackgroundSyncController* GetBackgroundSyncController() override {
    return nullptr;
  }
  content::BrowsingDataRemoverDelegate* GetBrowsingDataRemoverDelegate()
      override {
    return nullptr;
  }

 private:
  base::FilePath root_;
  Permissions permissions_;
};

class Views final : public views::ViewsDelegate {
 public:
  Views() = default;
  views::LayoutProvider layout_provider;
  void OnBeforeWidgetInit(
      views::Widget::InitParams* params,
      views::internal::NativeWidgetDelegate* delegate) override {
    if (!params->native_widget && !params->parent)
      params->native_widget = new views::DesktopNativeWidgetAura(delegate);
  }
};

class Parts final : public content::BrowserMainParts {
 public:
  int PreCreateThreads() override {
    return profile_.CreateUniqueTempDir() ? 0 : 1;
  }
  int PreMainMessageLoopRun() override {
    if (base::CommandLine::ForCurrentProcess()->HasSwitch("private-session") &&
        !::SetEnvironmentVariableW(L"LOCALAPPDATA",
                                   profile_.GetPath().value().c_str()))
      return 1;
    wm_ = std::make_unique<wm::WMState>();
    if (!display::Screen::HasScreen())
      screen_ = views::CreateDesktopScreen();
    views_ = std::make_unique<Views>();
    context_ = std::make_unique<Context>(profile_.GetPath());
    // Create the first HWND before the main loop forbids loading system DLLs.
    window_ = std::make_unique<Window>(
        context_.get(), context_->access(),
        base::BindRepeating(&Parts::Quit, base::Unretained(this)));
    context_->downloads.window = window_.get();
    window_->Start();
    return 0;
  }
  void WillRunMainMessageLoop(std::unique_ptr<base::RunLoop>& loop) override {
    quit_ = loop->QuitWhenIdleClosure();
    if (closing_)
      Quit();
  }
  void PostMainMessageLoopRun() override {
    context_->downloads.window = nullptr;
    window_.reset();
    context_.reset();
  }

 private:
  void Quit() {
    closing_ = true;
    if (quit_)
      quit_.Run();
  }
  bool closing_ = false;
  base::RepeatingClosure quit_;
  base::ScopedTempDir profile_;
  std::unique_ptr<wm::WMState> wm_;
  std::unique_ptr<display::Screen> screen_;
  std::unique_ptr<Views> views_;
  std::unique_ptr<Context> context_;
  std::unique_ptr<Window> window_;
};

class NavigationPolicy final : public content::NavigationThrottle {
 public:
  using NavigationThrottle::NavigationThrottle;
  const char* GetNameForLogging() override { return "CirrioNavigationPolicy"; }
  ThrottleCheckResult WillStartRequest() override { return Check(); }
  ThrottleCheckResult WillRedirectRequest() override { return Check(); }

 private:
  ThrottleCheckResult Check() {
    auto* handle = navigation_handle();
    const auto& url = handle->GetURL();
    if (!url.SchemeIsHTTPOrHTTPS())
      return PROCEED;
    auto* context =
        static_cast<Context*>(handle->GetWebContents()->GetBrowserContext());
    return context->downloads.window &&
                   context->downloads.window->CanNavigate(url)
               ? PROCEED
               : BLOCK_REQUEST;
  }
};
class Browser final : public content::ContentBrowserClient {
 public:
  void CreateThrottlesForNavigation(
      content::NavigationThrottleRegistry& registry) override {
    registry.AddThrottle(std::make_unique<NavigationPolicy>(registry));
  }
  std::unique_ptr<content::BrowserMainParts> CreateBrowserMainParts(
      bool) override {
    return std::make_unique<Parts>();
  }
};

class Resources final : public content::ContentClient {
 public:
  std::u16string GetLocalizedString(int id) override {
    return l10n_util::GetStringUTF16(id);
  }
  std::string_view GetDataResource(int id,
                                   ui::ResourceScaleFactor scale) override {
    return ui::ResourceBundle::GetSharedInstance().GetRawDataResourceForScale(
        id, scale);
  }
  scoped_refptr<base::RefCountedMemory> GetDataResourceBytes(int id) override {
    return ui::ResourceBundle::GetSharedInstance().LoadDataResourceBytes(id);
  }
  std::string GetDataResourceString(int id) override {
    return ui::ResourceBundle::GetSharedInstance().LoadDataResourceString(id);
  }
  gfx::Image& GetNativeImageNamed(int id) override {
    return ui::ResourceBundle::GetSharedInstance().GetNativeImageNamed(id);
  }
};

class Main final : public content::ContentMainDelegate {
 public:
  std::optional<int> BasicStartupComplete() override {
    logging::LoggingSettings settings;
    settings.logging_dest = logging::LOG_TO_STDERR;
    logging::InitLogging(settings);
    return std::nullopt;
  }
  void PreSandboxStartup() override {
    base::FilePath assets;
    CHECK(base::PathService::Get(base::DIR_ASSETS, &assets));
    ui::ResourceBundle::InitSharedInstanceWithPakPath(
        assets.Append(L"cirrio_native.pak"));
  }
  content::ContentClient* CreateContentClient() override { return &resources_; }
  content::ContentBrowserClient* CreateContentBrowserClient() override {
    return &browser_;
  }

 private:
  Resources resources_;
  Browser browser_;
};
}  // namespace cirrio

int APIENTRY wWinMain(HINSTANCE instance, HINSTANCE, wchar_t*, int) {
  base::win::PinUser32();
  base::CommandLine::Init(0, nullptr);
  // The prototype has no external launch options. Let Chromium supply its
  // own process switches only for sandboxed subprocess startup.
  auto* command = base::CommandLine::ForCurrentProcess();

  if (command->GetSwitchValueASCII("type").empty() &&
      command->argv().size() != 1 &&
      !(command->argv().size() == 2 &&
        command->argv()[1] == L"--private-session"))
    return 2;
  sandbox::SandboxInterfaceInfo info = {};
  content::InitializeSandboxInfo(&info);
  cirrio::Main app;
  content::ContentMainParams params(&app);
  params.instance = instance;
  params.sandbox_info = &info;
  return content::ContentMain(std::move(params));
}
