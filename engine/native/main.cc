#include <shlobj.h>
#include <windows.h>
#include "base/command_line.h"
#include "base/files/file_util.h"
#include "base/files/important_file_writer.h"
#include "base/files/scoped_temp_dir.h"
#include "base/logging.h"
#include "base/logging/logging_settings.h"
#include "base/memory/ref_counted_memory.h"
#include "base/memory/scoped_refptr.h"
#include "base/path_service.h"
#include "base/run_loop.h"
#include "base/task/sequenced_task_runner.h"
#include "base/task/thread_pool.h"
#include "base/functional/callback_helpers.h"
#include "base/uuid.h"
#include "base/win/win_util.h"
#include "cirrio/window.h"
#include "components/embedder_support/user_agent_utils.h"
#include "components/enterprise/buildflags/buildflags.h"
#include "content/public/app/content_main.h"
#include "content/public/app/content_main_delegate.h"
#include "content/public/app/sandbox_helper_win.h"
#include "content/public/browser/browser_context.h"
#include "content/public/browser/browser_main_parts.h"
#include "content/public/browser/browser_thread.h"
#include "content/public/browser/spare_render_process_host_manager.h"
#include "content/public/browser/web_contents_observer.h"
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
#include "components/os_crypt/async/browser/dpapi_key_provider.h"
#include "components/os_crypt/async/browser/os_crypt_async.h"
#include "components/os_crypt/async/browser/os_crypt_win.h"
#include "components/os_crypt/async/common/encryptor.h"
#include "components/prefs/in_memory_pref_store.h"
#include "content/public/browser/authenticator_request_client_delegate.h"
#include "content/public/browser/navigation_entry.h"
#include "content/public/browser/ssl_status.h"
#include "content/public/browser/web_authentication_delegate.h"
#include "content/public/renderer/content_renderer_client.h"
#include "device/fido/fido_authenticator.h"
#include "device/fido/authenticator_get_assertion_response.h"
#include "device/fido/win/webauthn_api.h"
#if defined(CIRRIO_AUTHN_FIXTURE)
#include "device/fido/win/fake_webauthn_api.h"
#include "services/cert_verifier/public/mojom/cert_verifier_service_factory.mojom.h"
#include "services/network/public/mojom/cert_verifier_service_updater.mojom.h"
#endif
#include "net/base/net_errors.h"
#include "net/cert/cert_status_flags.h"
#include "third_party/blink/public/platform/web_url_error.h"
#include "components/prefs/pref_registry_simple.h"
#include "components/prefs/pref_service.h"
#include "components/prefs/pref_service_factory.h"
#include "services/network/public/cpp/cookie_encryption_provider_impl.h"
#include "services/network/public/mojom/cache_encryption_provider.mojom.h"
#include "mojo/public/cpp/bindings/receiver_set.h"
#include "crypto/random.h"
#include "services/network/public/mojom/cookie_manager.mojom.h"
#include "services/network/public/mojom/network_context.mojom.h"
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
#include "content/public/browser/render_widget_host_view.h"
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

// The private context is temporary. Normal Native Preview uses its own
// Chromium directory and never reuses the CEF/Core profile.
class Context final : public content::BrowserContext {
 public:
  Context(base::FilePath root, bool off_the_record)
      : root_(std::move(root)), off_the_record_(off_the_record) {}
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
  bool IsOffTheRecord() override { return off_the_record_; }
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
  const bool off_the_record_;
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
  using EncryptionInitializer =
      base::RepeatingCallback<bool(const base::FilePath&)>;
  Parts(EncryptionInitializer initialize_encryption, const base::FilePath& root)
      : initialize_encryption_(std::move(initialize_encryption)),
        private_(root.empty()), context_path_(root) {}
  int PreCreateThreads() override {
    if (private_)
      return profile_.CreateUniqueTempDir() ? 0 : 1;
    return 0;
  }
  int PreMainMessageLoopRun() override {
    if (private_ &&
        !::SetEnvironmentVariableW(L"LOCALAPPDATA",
                                   profile_.GetPath().value().c_str()))
      return 1;
    if (private_)
      context_path_ = profile_.GetPath();
    else if (!initialize_encryption_.Run(context_path_))
      return 1;
    wm_ = std::make_unique<wm::WMState>();
    if (!display::Screen::HasScreen())
      screen_ = views::CreateDesktopScreen();
    views_ = std::make_unique<Views>();
    context_ = std::make_unique<Context>(context_path_, private_);
    // Create the first HWND before the main loop forbids loading system DLLs.
    window_ = std::make_unique<Window>(
        context_.get(), context_->access(),
        base::BindRepeating(&Parts::Quit, base::Unretained(this)));
    context_->downloads.window = window_.get();
    if (!window_->Start())
      return 1;
    // Keep a second sandboxed renderer warm while the initial Cirrio page is
    // becoming interactive. The first typed site navigation can then avoid
    // paying renderer startup on its critical path.
    content::SpareRenderProcessHostManager::Get().WarmupSpare(context_.get());
    return 0;
  }
  void WillRunMainMessageLoop(std::unique_ptr<base::RunLoop>& loop) override {
    quit_ = loop->QuitWhenIdleClosure();
    if (closing_)
      Quit();
  }
  void PostMainMessageLoopRun() override {
    if (!context_)
      return;
    context_->downloads.window = nullptr;
    window_.reset();
    context_.reset();
  }

 private:
  void Quit() {
    closing_ = true;
    if (!quit_)
      return;
    if (context_)
      context_->NotifyWillBeDestroyed();
    // Give the IO sequence a chance to release detached pipes before shutdown.
    if (!content::GetIOThreadTaskRunner()->PostTaskAndReply(
            FROM_HERE, base::DoNothing(), quit_))
      quit_.Run();
  }
  bool closing_ = false;
  EncryptionInitializer initialize_encryption_;
  bool private_ = false;
  base::FilePath context_path_;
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
#if defined(CIRRIO_AUTHN_FIXTURE)
    if (!url.SchemeIs("https") || url.host() != "localhost")
      return BLOCK_REQUEST;
#endif
    auto* context =
        static_cast<Context*>(handle->GetWebContents()->GetBrowserContext());
    return context->downloads.window &&
                   context->downloads.window->CanNavigate(url)
               ? PROCEED
               : BLOCK_REQUEST;
  }
};
class WindowsAuthentication final : public content::WebAuthenticationDelegate {
 public:
  bool IsFocused(content::WebContents* page) override {
    return page && page->GetVisibility() == content::Visibility::VISIBLE &&
           page->GetRenderWidgetHostView() && page->GetRenderWidgetHostView()->HasFocus();
  }
  bool SupportsResidentKeys(content::RenderFrameHost* frame) override {
    auto* api = device::WinWebAuthnApi::GetDefault();
    return api && api->IsAvailable() && frame && frame->IsInPrimaryMainFrame();
  }
};

class WindowsRequest final : public content::AuthenticatorRequestClientDelegate,
                             public content::WebContentsObserver {
 public:
  explicit WindowsRequest(content::WebContents* tab)
      : content::WebContentsObserver(tab) {}
  void SetUIPresentation(UIPresentation mode) override {
    if (mode != UIPresentation::kModal)
      Cancel();
  }
  void RegisterActionCallbacks(
      base::OnceClosure cancel, base::OnceClosure, base::RepeatingClosure,
      AccountPreselectedCallback, PasswordSelectedCallback,
      device::FidoRequestHandlerBase::RequestCallback, base::OnceClosure,
      base::RepeatingClosure,
      base::RepeatingCallback<void(device::FidoRequestHandlerBase::BlePermissionCallback)>) override {
    cancel_ = std::move(cancel);
    if (cancelled_)
      Cancel();
  }
  void OnVisibilityChanged(content::Visibility visibility) override {
    if (visibility == content::Visibility::HIDDEN)
      Cancel();
  }
  void PrimaryPageChanged(content::Page&) override { Cancel(); }
  void SelectAccount(
      std::vector<device::AuthenticatorGetAssertionResponse>,
      base::OnceCallback<void(device::AuthenticatorGetAssertionResponse)>) override {
    // The content default selects response zero for virtual authenticators.
    // Never choose on behalf of the user when Windows didn't select one.
    Cancel();
  }
  // Only Windows provides the consent and account selection UI in Preview.
  bool EmbedderControlsAuthenticatorDispatch(
      const device::FidoAuthenticator& authenticator) override {
    return cancelled_ ||
           authenticator.GetType() != device::AuthenticatorType::kWinNative;
  }
 private:
  void Cancel() {
    cancelled_ = true;
    if (cancel_)
      content::GetUIThreadTaskRunner({})->PostTask(
          FROM_HERE, base::BindOnce(&WindowsRequest::RunCancel, weak_.GetWeakPtr()));
  }
  void RunCancel() {
    if (cancel_)
      std::move(cancel_).Run();
  }
  bool cancelled_ = false;
  base::OnceClosure cancel_;
  base::WeakPtrFactory<WindowsRequest> weak_{this};
};

// Require Chromium's encrypted cache backend. Never substitute plaintext.
static_assert(BUILDFLAG(ENTERPRISE_CACHE_ENCRYPTION));
class CirrioCacheEncryptionProvider final
    : public network::mojom::CacheEncryptionProvider {
 public:
  CirrioCacheEncryptionProvider(os_crypt_async::OSCryptAsync* os_crypt,
                                base::FilePath key_path)
      : os_crypt_(os_crypt), key_path_(std::move(key_path)) {}
  ~CirrioCacheEncryptionProvider() override = default;

  void GetEncryptedCacheEncryptionKey(
      GetEncryptedCacheEncryptionKeyCallback callback) override {
    os_crypt_->GetInstance(base::BindOnce(
        &CirrioCacheEncryptionProvider::OnEncryptorReady,
        weak_factory_.GetWeakPtr(), std::move(callback)));
  }

  mojo::PendingRemote<network::mojom::CacheEncryptionProvider> BindNewRemote() {
    mojo::PendingRemote<network::mojom::CacheEncryptionProvider> remote;
    receivers_.Add(this, remote.InitWithNewPipeAndPassReceiver());
    return remote;
  }

 private:
  static std::vector<uint8_t> ReadOrCreate(
      base::FilePath path, scoped_refptr<os_crypt_async::Encryptor> encryptor) {
    constexpr size_t kKeySize = 32;
    if (base::IsLink(path) || !encryptor->IsEncryptionAvailable())
      return {};
    std::string key;
    if (base::PathExists(path)) {
      auto stored = base::ReadFileToBytesWithMaxSize(path, 16 * 1024);
      if (!stored || stored->empty())
        return {};
      os_crypt_async::Encryptor::DecryptFlags flags;
      auto plain = encryptor->DecryptData(*stored, &flags);
      if (!plain || plain->size() != kKeySize)
        return {};
      if (!flags.should_reencrypt)
        return std::move(*stored);
      key = std::move(*plain);
    } else {
      std::array<uint8_t, kKeySize> bytes;
      crypto::RandBytes(bytes);
      key.assign(bytes.begin(), bytes.end());
    }
    auto wrapped = encryptor->EncryptString(key);
    if (!wrapped || !base::ImportantFileWriter::WriteFileAtomically(
                        path, std::string(wrapped->begin(), wrapped->end())))
      return {};
    return std::move(*wrapped);
  }

  void OnEncryptorReady(GetEncryptedCacheEncryptionKeyCallback callback,
                        scoped_refptr<os_crypt_async::Encryptor> encryptor) {
    // Keep an explicit copy for the worker. Function argument evaluation order
    // is unspecified, so moving `encryptor` directly into the reply callback
    // could otherwise leave the worker with a null ref-counted pointer.
    auto worker_encryptor = encryptor;
    runner_->PostTaskAndReplyWithResult(
        FROM_HERE,
        base::BindOnce(&CirrioCacheEncryptionProvider::ReadOrCreate,
                       key_path_, std::move(worker_encryptor)),
        base::BindOnce(&CirrioCacheEncryptionProvider::Finish,
                       weak_factory_.GetWeakPtr(), std::move(callback),
                       std::move(encryptor)));
  }

  void Finish(GetEncryptedCacheEncryptionKeyCallback callback,
              scoped_refptr<os_crypt_async::Encryptor> encryptor,
              std::vector<uint8_t> encrypted) {
    std::move(callback).Run(std::move(encrypted), std::move(encryptor));
  }

  raw_ptr<os_crypt_async::OSCryptAsync> os_crypt_;
  const base::FilePath key_path_;
  // A network-service restart must not race first-time key creation.
  const scoped_refptr<base::SequencedTaskRunner> runner_ =
      base::ThreadPool::CreateSequencedTaskRunner({base::MayBlock()});
  mojo::ReceiverSet<network::mojom::CacheEncryptionProvider> receivers_;
  base::WeakPtrFactory<CirrioCacheEncryptionProvider> weak_factory_{this};
};

class Browser final : public content::ContentBrowserClient {
 public:
  std::string GetUserAgent() override {
    return embedder_support::GetUserAgent();
  }
  blink::UserAgentMetadata GetUserAgentMetadata() override {
    return embedder_support::GetUserAgentMetadata();
  }
  std::string GetAcceptLangs(content::BrowserContext*) override {
    return "ru-RU,ru,en";
  }
  bool LockProfile() {
    wchar_t local[MAX_PATH] = {};
    const DWORD length = ::GetEnvironmentVariableW(
        L"LOCALAPPDATA", local, std::size(local));
    if (!length || length >= std::size(local))
      return false;
    profile_root_ = base::FilePath(std::wstring(local, length))
                        .Append(L"CirrioNative").Append(L"Preview").Append(L"Chromium");
    if (!profile_root_.IsAbsolute() || profile_root_.IsNetwork() ||
        profile_root_.ReferencesParent())
      return false;
    // Keep the no-execute ACL scope inside Cirrio's dedicated Chromium data.
    // A profile junction must not redirect that scope to an unrelated folder.
    for (const auto& dir : {profile_root_.DirName().DirName(),
                            profile_root_.DirName(), profile_root_}) {
      if (!base::CreateDirectory(dir) || base::IsLink(dir))
        return false;
    }
    const auto cache = profile_root_.Append(L"HttpCache");
    if (base::IsLink(cache) || base::IsLink(cache.Append(L"Cache_Data")) ||
        base::IsLink(profile_root_.Append(L"HttpCacheKey")) ||
        base::IsLink(profile_root_.Append(L"blob_storage")))
      return false;
    lock_.Initialize(profile_root_.Append(L"Profile.lock"),
                     base::File::FLAG_OPEN_ALWAYS | base::File::FLAG_READ |
                         base::File::FLAG_WRITE | base::File::FLAG_WIN_EXCLUSIVE_READ |
                         base::File::FLAG_WIN_EXCLUSIVE_WRITE);
    if (!lock_.IsValid())
      return false;
    // Before any browser workers start, register the embedder's user-data
    // path for FLAG_WIN_NO_EXECUTE, as required for disk-backed blobs. Private
    // contexts already live under DIR_TEMP. Never register LOCALAPPDATA.
    constexpr int kCirrioChromiumData = 0x434952;
    if (!base::PathService::Override(kCirrioChromiumData, profile_root_))
      return false;
    base::SetExtraNoExecuteAllowedPath(kCirrioChromiumData);
    return true;
  }
  bool InitializeEncryption(const base::FilePath& root) {
#if defined(CIRRIO_AUTHN_FIXTURE)
    // Separate testonly executable. Trust only the generated localhost leaf
    // inside this disposable network context, never in the Windows store.
    const auto temp = root.DirName().DirName().DirName();
    if (!temp.BaseName().value().starts_with(L"cirrio-native-"))
      return false;
    auto cert = base::ReadFileToBytesWithMaxSize(temp.Append(L"loopback.der"), 8192);
    if (!cert || cert->empty())
      return false;
    localhost_leaf_ = std::move(*cert);
    fake_.set_is_uvpaa(true);
    override_ = std::make_unique<device::WinWebAuthnApi::ScopedOverride>(&fake_);
#endif
    auto registry = base::MakeRefCounted<PrefRegistrySimple>();
    os_crypt_async::RegisterLocalPrefs(registry.get());
    PrefServiceFactory factory;
    factory.set_user_prefs(base::MakeRefCounted<InMemoryPrefStore>());
    local_state_ = factory.Create(registry);
    const auto key_file = root.Append(L"ProtectedKey");
    constexpr char pref[] = "os_crypt.encrypted_key";
    if (base::PathExists(key_file)) {
      std::string wrapped;
      if (!base::ReadFileToStringWithMaxSize(key_file, &wrapped, 16384))
        return false;
      local_state_->SetString(pref, wrapped);
      local_state_->SetBoolean("os_crypt.audit_enabled", true);
    } else {
      // Never replace a lost key for an existing profile.
      if (base::PathExists(root.Append(L"Network")) ||
          base::PathExists(root.Append(L"Local State")) ||
          !os_crypt_async::Init(local_state_.get()) ||
          !base::ImportantFileWriter::WriteFileAtomically(
              key_file, local_state_->GetString(pref)))
        return false;
    }
    if (os_crypt_async::InitWithExistingKey(local_state_.get()) !=
        os_crypt_async::InitResult::kSuccess)
      return false;
    CHECK(root == profile_root_ && lock_.IsValid());
    std::vector<std::pair<os_crypt_async::OSCryptAsync::Precedence,
                          std::unique_ptr<os_crypt_async::KeyProvider>>>
        providers;
    providers.emplace_back(
        10u, std::make_unique<os_crypt_async::DPAPIKeyProvider>(
                 local_state_.get()));
    os_crypt_ = std::make_unique<os_crypt_async::OSCryptAsync>(
        std::move(providers));
    cookie_encryption_provider_ =
        std::make_unique<CookieEncryptionProviderImpl>(os_crypt_.get());
    cache_encryption_provider_ =
        std::make_unique<CirrioCacheEncryptionProvider>(
            os_crypt_.get(), root.Append(L"HttpCacheKey"));
    return true;
  }

  std::vector<base::FilePath> GetNetworkContextsParentDirectory() override {
    if (profile_root_.empty())
      return {};
    return {profile_root_};
  }

  void ConfigureNetworkContextParams(
      content::BrowserContext* context,
      bool in_memory,
      const base::FilePath& partition,
      network::mojom::NetworkContextParams* params,
      cert_verifier::mojom::CertVerifierCreationParams* verifier) override {
    params->user_agent = GetUserAgent();
    params->accept_language = "ru-RU,ru;q=0.9,en;q=0.8";
    params->enable_zstd = true;
    if (!params->cookie_manager_params)
      params->cookie_manager_params = network::mojom::CookieManagerParams::New();
    params->cookie_manager_params->block_third_party_cookies = true;
#if defined(CIRRIO_AUTHN_FIXTURE)
    auto extra = cert_verifier::mojom::AdditionalCertificates::New();
    auto leaf = cert_verifier::mojom::CertWithConstraints::New();
    leaf->certificate = localhost_leaf_;
    leaf->permitted_dns_names.emplace_back("localhost");
    extra->trust_leafs.push_back(std::move(leaf));
    verifier->initial_additional_certificates = std::move(extra);
#endif
    if (!in_memory && !context->IsOffTheRecord() && partition.empty()) {
      CHECK(cookie_encryption_provider_ && cache_encryption_provider_);
      CHECK(context->GetPath() == profile_root_);
      params->file_paths = network::mojom::NetworkContextFilePaths::New();
      params->file_paths->data_directory = profile_root_.Append(L"Network");
      params->file_paths->cookie_database_name = base::FilePath(L"Cookies");
      params->file_paths->http_cache_directory =
          profile_root_.Append(L"HttpCache");
      params->http_cache_max_size = 256 * 1024 * 1024;
      params->enable_encrypted_cookies = true;
      params->cookie_encryption_provider =
          cookie_encryption_provider_->BindNewRemote();
      params->enable_encrypted_http_cache = true;
      params->encryption_provider = cache_encryption_provider_->BindNewRemote();
    } else {
      // In-memory/private contexts have no persistent cookie database. Do not
      // ask NetworkService for an encryption provider that does not exist.
      params->enable_encrypted_cookies = false;
    }
  }

  content::WebAuthenticationDelegate* GetWebAuthenticationDelegate() override {
    return &authentication_;
  }
  std::unique_ptr<content::AuthenticatorRequestClientDelegate>
  GetWebAuthenticationRequestDelegate(content::RenderFrameHost* frame) override {
    if (!authentication_.SupportsResidentKeys(frame) ||
        !IsSecurityLevelAcceptableForWebAuthn(frame, frame->GetLastCommittedOrigin()))
      return nullptr;
    return std::make_unique<WindowsRequest>(
        content::WebContents::FromRenderFrameHost(frame));
  }
  bool IsSecurityLevelAcceptableForWebAuthn(
      content::RenderFrameHost* rfh,
      const url::Origin& caller_origin) override {
    if (!rfh || !rfh->IsActive() || !rfh->IsInPrimaryMainFrame() ||
        rfh->IsErrorDocument() || caller_origin.opaque() ||
        caller_origin.scheme() != "https" || rfh->GetLastCommittedOrigin() != caller_origin ||
        !rfh->GetLastCommittedURL().SchemeIs("https"))
      return false;
    auto* page = content::WebContents::FromRenderFrameHost(rfh);
    if (!authentication_.IsFocused(page) || page->GetController().GetPendingEntry())
      return false;
    auto* entry = page->GetController().GetLastCommittedEntry();
    if (!entry || entry->GetPageType() != content::PAGE_TYPE_NORMAL)
      return false;
    const auto& ssl = entry->GetSSL();
    return ssl.certificate && !net::IsCertStatusError(ssl.cert_status) &&
           ssl.content_status == content::SSLStatus::NORMAL_CONTENT;
  }

  void CreateThrottlesForNavigation(
      content::NavigationThrottleRegistry& registry) override {
    registry.AddThrottle(std::make_unique<NavigationPolicy>(registry));
  }
  std::unique_ptr<content::BrowserMainParts> CreateBrowserMainParts(
      bool) override {
    return std::make_unique<Parts>(base::BindRepeating(
        &Browser::InitializeEncryption, base::Unretained(this)), profile_root_);
  }

 private:
#if defined(CIRRIO_AUTHN_FIXTURE)
  device::FakeWinWebAuthnApi fake_;
  std::unique_ptr<device::WinWebAuthnApi::ScopedOverride> override_;
  std::vector<uint8_t> localhost_leaf_;
#endif
  WindowsAuthentication authentication_;
  base::File lock_;
  base::FilePath profile_root_;
  std::unique_ptr<PrefService> local_state_;
  std::unique_ptr<os_crypt_async::OSCryptAsync> os_crypt_;
  std::unique_ptr<CookieEncryptionProviderImpl> cookie_encryption_provider_;
  std::unique_ptr<CirrioCacheEncryptionProvider> cache_encryption_provider_;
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

class Renderer final : public content::ContentRendererClient {
 public:
  void PrepareErrorPage(content::RenderFrame*, const blink::WebURLError& error,
                        const std::string&,
                        content::mojom::AlternativeErrorPageOverrideInfoPtr,
                        std::string* html) override {
    if (!html)
      return;
    const bool tls = net::IsCertificateError(error.reason()) ||
                     net::IsClientCertificateError(error.reason()) ||
                     error.reason() == net::ERR_SSL_PROTOCOL_ERROR ||
                     error.reason() == net::ERR_SSL_VERSION_OR_CIPHER_MISMATCH;
    *html = R"(<!doctype html><meta charset=utf-8><meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'">
<style>body{color-scheme:light dark;margin:0;font:17px/1.6 Segoe UI,sans-serif;display:grid;place-items:center;min-height:100vh}main{max-width:34em;margin:2em;padding:2em;border:1px solid #8886;border-radius:26px}b{letter-spacing:.1em}h1{font-size:1.55em}</style><main><b>Cirrio</b>)";
    *html += tls ? "<title>Ошибка TLS</title><h1>Соединение заблокировано</h1><p>Не удалось проверить сертификат или установить защищённое соединение. Проверь адрес и часы Windows. Не вводи пароль.</p>"
                 : "<title>Ошибка сети</title><h1>Страница недоступна</h1><p>Проверь адрес и подключение к сети.</p>";
    *html += "<code>" + net::ErrorToString(error.reason()) + "</code></main>";
  }
};

class Main final : public content::ContentMainDelegate {
 public:
  std::optional<int> BasicStartupComplete() override {
    logging::LoggingSettings settings;
    settings.logging_dest = logging::LOG_TO_STDERR;
    logging::InitLogging(settings);
    // Refuse competing writers before the browser startup tasks create any
    // worker threads. Keep the handle through ContentMain teardown.
    auto* command = base::CommandLine::ForCurrentProcess();
    if (command->GetSwitchValueASCII("type").empty() &&
        !command->HasSwitch("private-session") && !browser_.LockProfile())
      return 1;
    return std::nullopt;
  }
  void PreSandboxStartup() override {
    base::FilePath assets;
    CHECK(base::PathService::Get(base::DIR_ASSETS, &assets));
    ui::ResourceBundle::InitSharedInstanceWithPakPath(
        assets.Append(L"cirrio_native.pak"));
  }
  content::ContentClient* CreateContentClient() override { return &resources_; }
  content::ContentRendererClient* CreateContentRendererClient() override {
    return new Renderer();
  }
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
  // Chromium persists No-Vary-Search URLs outside encrypted Cache_Data.
  // Keep the auxiliary URL index in memory only.
  if (command->GetSwitchValueASCII("type").empty())
    command->AppendSwitchASCII("enable-features",
                               "HttpCacheNoVarySearch:persistence_enabled/false");
  sandbox::SandboxInterfaceInfo info = {};
  content::InitializeSandboxInfo(&info);
  cirrio::Main app;
  content::ContentMainParams params(&app);
  params.instance = instance;
  params.sandbox_info = &info;
  return content::ContentMain(std::move(params));
}
